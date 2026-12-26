// SPDX-License-Identifier: MIT

//! Remaining standalone NVKMS control validation and device commands.

use super::{check, queries, File, Request, Status, EINVAL, EOPNOTSUPP};

unsafe extern "C" {
    fn nv_rs_nvkms_validate_set_framelock_attribute(
        address: u64,
        size: u32,
        framelock_handle: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_get_framelock_attribute(
        address: u64,
        size: u32,
        framelock_handle: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_get_framelock_attr_valid_values(
        address: u64,
        size: u32,
        framelock_handle: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_get_3dvision_dongle_param_bytes(
        address: u64,
        size: u32,
        device_handle: u32,
        disp_handle: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_set_3dvision_aegis_params(
        address: u64,
        size: u32,
        device_handle: u32,
        disp_handle: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_set_layer_position(
        address: u64,
        size: u32,
        device_handle: u32,
        disp_handle: u32,
        head: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_switch_mux(
        address: u64,
        size: u32,
        device_handle: u32,
        disp_handle: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_get_mux_state(
        address: u64,
        size: u32,
        device_handle: u32,
        disp_handle: u32,
    ) -> i32;

}

fn require_device(file: &File, device: u32) -> Status {
    file.with_state(|state| state.device(device).ok_or(EINVAL).map(|_| ()))
}

fn require_display(file: &File, handle: u32, display: u32) -> Status {
    file.with_state(|state| queries::display_slot(state, handle, display).map(|_| ()))
}

fn require_head(file: &File, handle: u32, display: u32, head: u32) -> Status {
    file.with_state(|state| queries::display_head(state, handle, display, head).map(|_| ()))
}

fn read_words<const N: usize>(request: &Request) -> Status<[u32; N]> {
    request.read()
}

pub(super) fn ioctl(file: &File, request: &Request) -> Status {
    let address = request.address;
    let size = request.size;

    // Validate the wire prefix before consulting per-file state or looking up a descriptor.
    macro_rules! validate {
        ($bytes:literal, [$($word:ident),+], $validator:ident($($arg:expr),+), $requirement:expr) => {{
            request.exact($bytes)?;
            let [$($word),+] = read_words(request)?;
            check(unsafe { $validator(address, size, $($arg),+) })?;
            $requirement
        }};
    }
    match request.command {
        29 => validate!(
            24,
            [framelock_handle],
            nv_rs_nvkms_validate_set_framelock_attribute(framelock_handle),
            Err(EINVAL)
        ),
        30 => validate!(
            16,
            [framelock_handle],
            nv_rs_nvkms_validate_get_framelock_attribute(framelock_handle),
            Err(EINVAL)
        ),
        31 => validate!(
            32,
            [framelock_handle],
            nv_rs_nvkms_validate_get_framelock_attr_valid_values(framelock_handle),
            Err(EINVAL)
        ),
        35 => validate!(
            32,
            [device_handle, disp_handle, _dpy],
            nv_rs_nvkms_validate_get_3dvision_dongle_param_bytes(device_handle, disp_handle),
            require_display(file, device_handle, disp_handle)
        ),
        36 => validate!(
            24,
            [device_handle, disp_handle, _dpy],
            nv_rs_nvkms_validate_set_3dvision_aegis_params(device_handle, disp_handle),
            require_display(file, device_handle, disp_handle)
        ),
        37 => validate!(
            1196,
            [device_handle, disp_handle, head, _position],
            nv_rs_nvkms_validate_set_layer_position(device_handle, disp_handle, head),
            require_head(file, device_handle, disp_handle, head)
        ),
        54 => validate!(
            24,
            [device_handle, disp_handle, _dpy, _target],
            nv_rs_nvkms_validate_switch_mux(device_handle, disp_handle),
            require_display(file, device_handle, disp_handle)
        ),
        55 => validate!(
            16,
            [device_handle, disp_handle, _dpy],
            nv_rs_nvkms_validate_get_mux_state(device_handle, disp_handle),
            require_display(file, device_handle, disp_handle)
        ),
        56 | 64 => {
            request.exact(12)?;
            let [device, _arg] = read_words(request)?;
            require_device(file, device)?;
            // NVDisplay has no VRR semaphore surface to export. Signalling
            // that absent surface succeeds without touching the reply.
            return if request.command == 56 { Err(EINVAL) } else { Ok(()) };
        }
        57 | 58 => {
            request.exact(20)?;
            let [device, display, head] = read_words(request)?;
            require_head(file, device, display, head)
        }
        60..=63 => {
            let bytes = match request.command { 60 => 328, 61 => 32, _ => 16 };
            request.exact(bytes)?;
            let [device, display] = read_words(request)?;
            require_display(file, device, display)
        }
        _ => Err(EINVAL),
    }?;
    // No backend is registered for the control operations above.
    Err(EOPNOTSUPP)
}
