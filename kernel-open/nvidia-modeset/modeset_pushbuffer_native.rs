// SPDX-License-Identifier: MIT

//! NvDisplay pushbuffer publication and RM link commands.

use core::{ffi::c_void, mem::size_of, ptr};
use kernel::bindings;

const RING_BYTES: u32 = 0x1000;
const PUT_LIMIT: u32 = 0x0fd0;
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
) {
    let (Some(buffer), Some(put)) = (unsafe { buffer.as_ref() }, unsafe { put.as_mut() }) else {
        return;
    };
    let Some(ring) = ring(buffer, *put) else {
        return;
    };
    if control.is_null() {
        return;
    }
    let get_register = control.cast::<u8>().wrapping_add(GET_OFFSET).cast();
    if put.saturating_add(need).saturating_add(4) > PUT_LIMIT {
        // Wait until the consumer has moved away from the start of the ring.
        for _ in 0..POLLS {
            let get = unsafe { bindings::readl(get_register) };
            if get > need && get != u32::MAX {
                break;
            }
            unsafe { bindings::udelay(POLL_DELAY_US) };
        }
        unsafe { ring.add((*put >> 2) as usize).write_volatile(JUMP_TO_START) };
        *put = 0;
    }
    for _ in 0..POLLS {
        let get = unsafe { bindings::readl(get_register) };
        if get == u32::MAX || get <= *put || get.wrapping_sub(*put) > need.saturating_add(16) {
            break;
        }
        unsafe { bindings::udelay(POLL_DELAY_US) };
    }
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

unsafe extern "C" {
    fn kms_rm_control(
        client: u32,
        object: u32,
        command: u32,
        params: *mut c_void,
        size: u32,
    ) -> u32;
}

fn control<T>(client: u32, command: u32, params: &mut T) -> u32 {
    unsafe {
        kms_rm_control(
            client,
            DISP_COMMON,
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
    control(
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
}

pub(super) fn kms_train_dp_native(client: u32, display: u32, pclk_hz: u32) {
    if client == 0 || display == 0 {
        return;
    }
    // Four lanes, enhanced framing, and HBR2 for clocks above HDMI 1.4 rates.
    let bandwidth = if pclk_hz > 340_000_000 { 0x14 } else { 0x0a };
    let mut params = [0u32, display, 0x83, (bandwidth << 8) | 4, 0, 0, 0];
    control(client, TRAIN_DP, &mut params);
}

pub(super) fn kms_set_monitor_power_native(client: u32, display: u32, on: bool) {
    if client == 0 || display == 0 {
        return;
    }
    control(
        client,
        MONITOR_POWER,
        &mut [0u32, display, u32::from(on), 0, 0],
    );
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
        b"AB4H" => 0xca,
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
