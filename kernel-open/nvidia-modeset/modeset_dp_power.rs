// SPDX-License-Identifier: MIT
//! DP/eDP DPMS, serialized by the commit and per-output AUX locks.
use super::{
    pushbuffer::{aux_read, control, kms_train_dp_native, probe_sink},
    Display, HeadState, EIO,
};
use core::sync::atomic::Ordering;
use kernel::bindings;

fn skip_poweroff(edid: &[u8]) -> bool {
    // AUO 109B/119B and HP Z1 G2 must not enter DPCD D3.
    matches!(
        edid.get(8..12),
        Some([6, 0xaf, 0x9b, 0x10 | 0x11] | [0x22, 0xf0, 0x2f, 0x19])
    )
}

fn write(client: u32, id: u32, address: u32, value: u32, timeout: u32) -> bool {
    // SAFETY: monotonic time is available from sleepable ioctl context.
    let start = unsafe { bindings::ktime_get() };
    for attempt in 1..=6000 {
        let mut msg = [0, id, 0, 8, address, value, 0, 0, 0, 0, 0, 0];
        let status = control(client, 0x0073_1341, &mut msg);
        if status == 0 && msg[10] & 15 == 0 && msg[9] != 0 {
            return true;
        }
        // SAFETY: read-only timer, with monotonic arithmetic bounded by this call.
        let elapsed = unsafe { bindings::ktime_get() }.saturating_sub(start);
        if attempt >= 40 && elapsed >= i64::from(timeout.max(2)) * 1_000_000 {
            break;
        }
        // SAFETY: AUX runs on the sleepable modeset path, never in IRQ context.
        unsafe { bindings::msleep(msg[11].clamp(1, 20)) };
    }
    false
}

fn read(client: u32, id: u32, address: u32) -> Option<u8> {
    let mut byte = [0];
    aux_read(client, id, address, &mut byte).then_some(byte[0])
}

fn main_link(client: u32, id: u32, on: bool) -> bool {
    control(client, 0x0073_1356, &mut [0, id, u32::from(on)]) == 0
}

fn power(display: &Display, id: u32, edp: bool, on: bool, shared: bool) -> Result<bool, i32> {
    let client = display.h_client;
    let mut panel = [0, id, 0];
    let data_ok = edp && control(client, 0x0073_1361, &mut panel) == 0;
    let panel_on = !edp || (data_ok && panel[2] & 1 != 0);
    let supported = read(client, id, 0).is_none_or(|rev| rev == 0 || rev >= 0x11);
    let awake = if edp {
        data_ok && panel[2] & 4 == 0
    } else {
        !supported || read(client, id, 0x600).is_some_and(|value| value & 7 == 1)
    };
    let wake = &display.dp_wake[id.trailing_zeros() as usize];
    if !on {
        #[cfg(nv_rs_modeset_unified)]
        if crate::modeset_connectors_native::with_physical_edid(client, id, 2048, skip_poweroff)
            .unwrap_or(false)
        {
            return Ok(false);
        }
        let extension = read(client, id, 0x2211).unwrap_or_default();
        wake.store(extension, Ordering::Relaxed);
        let write_d3 = supported && (!edp || (panel_on && awake));
        if write_d3 {
            if extension != 0 && !write(client, id, 0x119, 1, 2) {
                kernel::pr_warn!(
                    "nvidia_rs_modeset: DP wake timeout grant refused on {:#x}\n",
                    id
                );
            }
            if !write(client, id, 0x600, 2, 2) {
                return Err(EIO);
            }
        }
        let link_down = !shared && main_link(client, id, false);
        if !shared && !link_down && !write_d3 && (!supported || (edp && !data_ok)) {
            return Err(EIO);
        }
        if write_d3 || link_down || (edp && data_ok && (!panel_on || !awake)) {
            display.dp_down.fetch_or(id, Ordering::Release);
        }
        return Ok(false);
    }
    if !panel_on && !main_link(client, id, true) {
        return Err(EIO);
    }
    if supported
        && !write(
            client,
            id,
            0x600,
            1,
            20 * u32::from(wake.load(Ordering::Relaxed)),
        )
    {
        return Err(EIO);
    }
    Ok(!awake || !panel_on || display.dp_down.load(Ordering::Acquire) & id != 0)
}

pub(super) fn wake_before_training(display: &Display, id: u32, edp: bool) -> bool {
    if !id.is_power_of_two() {
        return false;
    }
    if display.dp_down.load(Ordering::Acquire) & id == 0 {
        return true;
    }
    if power(display, id, edp, true, false).is_err() {
        return false;
    }
    display.dp_down.fetch_and(!id, Ordering::Release);
    true
}

pub(super) fn set(
    display: &Display,
    id: u32,
    edp: bool,
    connected: bool,
    sor: u32,
    on: bool,
    heads: &[HeadState; 4],
) -> Result<(), i32> {
    if !id.is_power_of_two() {
        return Err(-22);
    }
    if !connected && !heads.iter().any(|h| h.active && h.display == id) {
        return Ok(());
    }
    let shared = heads
        .iter()
        .any(|h| h.active && h.display != id && h.sor == Some(sor));
    display.with_aux(id, || {
        if !power(display, id, edp, on, shared)? {
            return Ok(());
        }
        display.dp_down.fetch_or(id, Ordering::Release);
        let generation = display.dp.begin();
        let sink = probe_sink(display.h_client, id);
        display.dp.publish(id, generation, sink);
        for (i, head) in heads.iter().enumerate() {
            if !head.active || !head.dp_link || head.display != id {
                continue;
            }
            if head.detach_pending {
                return Err(EIO);
            }
            let hz = head.mode.pixel_clock_khz.checked_mul(1000).ok_or(EIO)?;
            let depth = kms_train_dp_native(
                display.dp.load(id),
                display.h_client,
                id,
                head.sor.unwrap_or(sor),
                i as u32,
                hz,
                head.deep_color,
                display.caps.uses_gmc_abi(),
                None,
            );
            if depth != Some(head.deep_color) {
                return Err(EIO);
            }
        }
        display.dp_down.fetch_and(!id, Ordering::Release);
        Ok(())
    })
}
