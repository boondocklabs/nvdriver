// SPDX-License-Identifier: MIT

//! NvDisplay pushbuffer publication and RM link commands.

use core::{ffi::c_void, mem::size_of, ptr};
use kernel::bindings;

const RING_BYTES: u32 = 0x1000;
pub(super) const PUT_LIMIT: u32 = 0x0fd0;
const JUMP_TO_START: u32 = 0x20000000;
const GET_OFFSET: usize = 4;
const POLLS: usize = 4000;
const POLL_DELAY_US: kernel::ffi::c_ulong = 5;

const DISP_COMMON: u32 = 0x0008_0003;
const ASSIGN_SOR: u32 = 0x0073_1152;
const SET_HDMI: u32 = 0x0073_0273;
const TRAIN_DP: u32 = 0x0073_1343;
const MONITOR_POWER: u32 = 0x0073_0295;

use super::session::Dma;

fn ring(buffer: &Dma, put: u32) -> Option<*mut u32> {
    if buffer.cpu.is_null()
        || buffer.size < u64::from(RING_BYTES)
        || put >= RING_BYTES
        || put & 3 != 0
    {
        return None;
    }
    Some(buffer.cpu.cast())
}

pub(super) unsafe fn nvdisp_pb_make_room(
    control: *mut c_void,
    buffer: *const Dma,
    put: *mut u32,
    need: u32,
) -> bool {
    let (Some(buffer), Some(put)) = (unsafe { buffer.as_ref() }, unsafe { put.as_mut() }) else {
        return false;
    };
    let Some(ring) = ring(buffer, *put) else {
        return false;
    };
    if control.is_null() {
        return false;
    }
    let get_register = control.cast::<u8>().wrapping_add(GET_OFFSET).cast();
    let wrap = put.saturating_add(need).saturating_add(4) > PUT_LIMIT;
    for _ in 0..POLLS {
        let get = unsafe { bindings::readl(get_register) };
        if get != u32::MAX {
            if wrap {
                if get <= *put && get > need + 16 {
                    unsafe { ring.add((*put >> 2) as usize).write_volatile(JUMP_TO_START) };
                    *put = 0;
                    unsafe { nvdisp_pb_kickoff(control, 0) };
                    return true;
                }
            } else if get <= *put || get - *put > need + 16 {
                return true;
            }
        }
        unsafe { bindings::udelay(POLL_DELAY_US) };
    }
    false
}

pub(super) unsafe fn nvdisp_pb_push1(buffer: *const Dma, put: *mut u32, method: u32, value: u32) {
    let (Some(buffer), Some(put)) = (unsafe { buffer.as_ref() }, unsafe { put.as_mut() }) else {
        return;
    };
    let Some(ring) = ring(buffer, *put) else {
        return;
    };
    if put.wrapping_add(8) > PUT_LIMIT {
        unsafe { ring.add((*put >> 2) as usize).write_volatile(JUMP_TO_START) };
        *put = 0;
    }
    let slot = unsafe { ring.add((*put >> 2) as usize) };
    unsafe {
        slot.write_volatile((1 << 18) | (method & 0xfffc));
        slot.add(1).write_volatile(value);
    }
    *put = put.wrapping_add(8);
}

pub(super) unsafe fn nvdisp_pb_kickoff(control: *mut c_void, put: u32) {
    unsafe {
        bindings::wmb();
        bindings::writel(put, control);
    }
}

pub(super) fn wait_idle(control: *mut c_void, put: u32) -> bool {
    for _ in 0..200 {
        if read_get(control) == put {
            return true;
        }
        unsafe { bindings::usleep_range_state(200, 500, bindings::TASK_UNINTERRUPTIBLE) };
    }
    false
}

pub(super) fn read_get(control: *mut c_void) -> u32 {
    unsafe { bindings::readl(control.wrapping_byte_add(GET_OFFSET)) }
}

unsafe extern "C" {
    fn kms_rm_control(
        client: u32,
        object: u32,
        command: u32,
        params: *mut c_void,
        size: u32,
    ) -> u32;
}

pub(super) fn control<T>(client: u32, command: u32, params: &mut T) -> u32 {
    object_control(client, DISP_COMMON, command, params)
}

pub(super) fn object_control<T>(client: u32, object: u32, command: u32, params: &mut T) -> u32 {
    unsafe {
        kms_rm_control(
            client,
            object,
            command,
            ptr::from_mut(params).cast(),
            size_of::<T>() as u32,
        )
    }
}

pub(super) fn kms_assign_sor_native(client: u32, display: u32, fallback: u32) -> u32 {
    if client == 0 || display == 0 {
        return fallback;
    }
    let mut packet = [0u32; 20];
    packet[1] = display;
    if control(client, ASSIGN_SOR, &mut packet) != 0 {
        return fallback;
    }
    // Four display-mask and SOR-type pairs begin at byte 0x28.
    for (index, pair) in packet[10..18].chunks_exact(2).enumerate() {
        if pair[0] & display == display && matches!(pair[1], 1 | 2) {
            return index as u32;
        }
    }
    fallback
}

pub(super) fn kms_enable_hdmi_native(client: u32, display: u32, enable: bool) {
    if client == 0 || display == 0 {
        return;
    }
    #[repr(C)]
    struct Hdmi {
        subdevice: u8,
        pad: [u8; 3],
        display: u32,
        enabled: u8,
        tail: [u8; 3],
    }
    let status = control(
        client,
        SET_HDMI,
        &mut Hdmi {
            subdevice: 0,
            pad: [0; 3],
            display,
            enabled: u8::from(enable),
            tail: [0; 3],
        },
    );
    if status != 0 {
        crate::trace::failure(crate::trace::Failure::HdmiEnable, i64::from(status), 0);
        // SAFETY: the log site name is a static NUL-terminated string.
        if unsafe { kernel::bindings::__printk_ratelimit(c"nvidia_rs_modeset".as_ptr().cast()) } != 0 {
            kernel::pr_warn!("HDMI update for {:#x} failed with {:#x}\n", display, status);
        }
    }
}

pub(super) const HDMI_FRL: u32 = 0xc;

pub(super) fn kms_query_protocol(client: u32, display: u32, connector: u32, tmds_hz: u64) -> u32 {
    if connector == super::HDMI && tmds_hz > 600_000_000 {
        return HDMI_FRL;
    }
    let fallback = kms_sor_protocol_for_conn(connector);
    if client == 0 || display == 0 {
        return fallback;
    }
    #[cfg(nv_rs_modeset_unified)]
    use crate::modeset_connectors_native::connector::OutputResource;
    #[cfg(not(nv_rs_modeset_unified))]
    use super::backend::connector::OutputResource;
    let output = OutputResource::query(display, |command, params| control(client, command, params));
    if output.kind == 2 && matches!(output.protocol, 1 | 2 | 5 | 8 | 9) {
        output.protocol
    } else {
        fallback
    }
}

pub(super) fn kms_train_hdmi_frl(client: u32, display: u32, tmds_hz: u64) -> bool {
    if client == 0 || display == 0 {
        return false;
    }
    let rate = match tmds_hz {
        0..=880_000_000 => 3,
        880_000_001..=1_180_000_000 => 4,
        1_180_000_001..=1_480_000_000 => 5,
        _ => 6,
    };
    control(client, 0x0073_029a, &mut [0, display, rate, 0]) == 0
}

fn kms_set_sor_flush(client: u32, sor: u32, head: u32, enable: bool) -> bool {
    // The exit request sets bImmediate in the byte following bEnable.
    let enable_immediate = if enable { 1u32 } else { 1 << 8 };
    let mut params = [0, sor, enable_immediate, 1u32 << head, 0];
    unsafe {
        kms_rm_control(
            client,
            0x0008_0004,
            0x5070_0457,
            params.as_mut_ptr().cast(),
            20,
        ) == 0
    }
}

fn aux_read(client: u32, display: u32, address: u32, bytes: &mut [u8]) -> bool {
    let mut done = 0;
    while done < bytes.len() {
        let chunk = (bytes.len() - done).min(16);
        let mut got = 0;
        for _ in 0..5 {
            let mut params = [0u32; 12];
            params[1] = display;
            params[3] = 9;
            params[4] = address + done as u32;
            params[9] = chunk as u32 - 1;
            let status = control(client, 0x0073_1341, &mut params);
            if status == 0 && params[10] & 15 == 0 && params[9] != 0 {
                got = chunk.min(params[9] as usize);
                for (i, byte) in bytes.iter_mut().skip(done).take(got).enumerate() {
                    *byte = (params[5 + i / 4] >> (8 * (i % 4))) as u8;
                }
                break;
            }
            if !matches!(status, 0 | 3 | 0x65 | 0x66) {
                return false;
            }
            unsafe { bindings::msleep(params[11].clamp(1, 50)) };
        }
        if got == 0 {
            return false;
        }
        done += got;
    }
    true
}

pub(super) fn probe_sink(client: u32, display: u32) -> Option<super::dp::Sink> {
    super::dp::probe(
        |addr, bytes| aux_read(client, display, addr, bytes),
        || {
            let mut info = [0, display, 0, 0];
            (control(client, 0x0073_1140, &mut info) == 0).then_some(((info[2] >> 26) & 15) as u8)
        },
    )
}

pub(super) fn dp_caps(client: u32, sor: u32, gmc_abi: bool) -> (u32, [u32; 16], u8) {
    let mut caps = [0u32; 16];
    caps[1] = sor;
    let caps_status = if gmc_abi {
        control(client, 0x0073_1369, &mut caps)
    } else if let Some(r580_caps) = caps.first_chunk_mut::<15>() {
        control(client, 0x0073_1369, r580_caps)
    } else {
        unreachable!()
    };
    let max_bw = if caps_status == 0 {
        match caps[2] & 7 {
            1 => 0x06,
            2 => 0x0a,
            3 => 0x14,
            _ => 0x1e,
        }
    } else {
        0x1e
    };
    (caps_status, caps, max_bw)
}

pub(super) fn kms_train_dp_native(
    sink: super::dp::Sink,
    client: u32,
    display: u32,
    sor: u32,
    head: u32,
    pclk_hz: u32,
    deep_color: bool,
    gmc_abi: bool,
    handover: Option<(&super::Display, bool)>,
) -> Option<bool> {
    if client == 0 || display == 0 {
        return None;
    }
    let (caps_status, caps, max_bw) = dp_caps(client, sor, gmc_abi);
    let (data, depth) = sink.plan(pclk_hz, deep_color, max_bw)?;
    // A freshly detached firmware SST stream has no running SOR to flush.
    // Keep the normal RM path on UHBR devices or if any owner is still live.
    let idle_sst = handover.is_some_and(|(d, busy)| {
        let uhbr = caps_status != 0 || (caps[3] & 4 != 0 && caps[4] != 0);
        sink.enhanced
            && super::route::can_switch_sst(uhbr, busy, d.caps.max_sors.into(), |off| {
                d.core_read(off)
            })
    });
    let entered = !idle_sst && kms_set_sor_flush(client, sor, head, true);
    let downspread = caps_status != 0 || caps[7] & 0xff00 != 0;
    let repeaters = if caps_status == 0 && caps[6] & 0xff0000 != 0 {
        sink.repeaters
    } else {
        None
    };
    let trained = super::dp::train(
        data,
        downspread,
        repeaters,
        |cmd, request| {
            let mut params = [0, display, cmd, request, 0, 0, 0];
            if control(client, TRAIN_DP, &mut params) == 0 {
                Ok(())
            } else {
                Err(params[5])
            }
        },
        |ms| unsafe { bindings::msleep(ms) },
    );
    let exited = !entered || kms_set_sor_flush(client, sor, head, false);
    (trained && exited).then_some(depth)
}

pub(super) fn nvdisp_fourcc_is_10bpc(format: u32) -> bool {
    matches!(&format.to_le_bytes(), b"AB30" | b"XB30" | b"AB4H" | b"XB4H")
}

// RM can reject ON before the Core update. Only explicit non-DP DPMS
// requests send this command, never head enable or detach.
pub(super) fn kms_set_monitor_power_native(client: u32, display: u32, on: bool) -> Result<(), i32> {
    if client == 0 || display == 0 {
        return Err(-(bindings::ENODEV as i32));
    }
    let status = control(
        client,
        MONITOR_POWER,
        &mut [0u32, display, u32::from(on), 0, 0],
    );
    if status == 0 { Ok(()) } else { Err(-(bindings::EIO as i32)) }
}

pub(super) fn nvdisp_cursor_size_code(width: u32) -> u32 {
    match width {
        0..=32 => 0,
        33..=64 => 1,
        65..=128 => 2,
        _ => 3,
    }
}

pub(super) fn nvdisp_fourcc_to_hw_fmt(window_class: u32, format: u32) -> u32 {
    match &format.to_le_bytes() {
        b"RG16" => 0xe8,
        b"AR24" => 0xcf,
        b"AB24" => 0xd5,
        b"XB24" => 0xf9,
        b"XB30" if window_class == 0xc37e => 0x22,
        b"AB30" | b"XB30" => 0xd1,
        b"AB4H" | b"XB4H" => 0xca,
        // XRGB8888 is also the fallback format.
        _ => 0xe6,
    }
}

pub(super) fn kms_sor_protocol_for_conn(connector_type: u32) -> u32 {
    // HDMI and DVI use single-link TMDS; the fallback is DP.
    if matches!(connector_type, 2 | 4) {
        1
    } else {
        8
    }
}
