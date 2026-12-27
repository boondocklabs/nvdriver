// SPDX-License-Identifier: MIT

//! Remaining standalone NVKMS control validation and device commands.

use super::{check, owner_lock, permissions, queries, File, Request, Status, EINVAL, EOPNOTSUPP};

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
        56..=58 | 60..=64 => return display_event_control(file, request),
        _ => Err(EINVAL),
    }?;
    // No backend is registered for the control operations above.
    Err(EOPNOTSUPP)
}

// Command 59 (one-shot NOTIFY_VBLANK) is handled by events::notify.
fn display_event_control(file: &File, request: &Request) -> Status {
    match request.command {
        56 | 64 => {
            request.exact(12)?;
            let [device, _arg] = read_words(request)?;
            require_device(file, device)?;
            // NVDisplay has no VRR semaphore surface to export. Signalling
            // that absent surface succeeds without touching the reply.
            if request.command == 56 { Err(EINVAL) } else { Ok(()) }
        }
        57 | 58 => {
            request.exact(20)?;
            if request.command == 57 {
                let _: [u32; 3] = read_words(request)?;
            } else {
                let _: [u32; 4] = read_words(request)?;
            }
            // Vblank sync objects require Tegra syncpoints.
            Err(EINVAL)
        }
        60 => Err(EINVAL), // SET_FLIPLOCK_GROUP is unsupported (SD-15).
        #[cfg(nv_rs_modeset_unified)]
        61..=63 => semaphore_control(file, request),
        #[cfg(not(nv_rs_modeset_unified))]
        61 => {
            request.exact(32)?;
            let [device, display, surface, _pad, offset_lo, _offset_hi] = read_words(request)?;
            require_display(file, device, display)?;
            if surface == 0 || offset_lo & 7 != 0 {
                return Err(EINVAL);
            }
            // No physical vblank-semaphore backend has been registered.
            Err(EOPNOTSUPP)
        }
        #[cfg(not(nv_rs_modeset_unified))]
        62 => {
            request.exact(16)?;
            let _: [u32; 3] = read_words(request)?;
            // No successful ENABLE has published a control handle.
            Err(EINVAL)
        }
        #[cfg(not(nv_rs_modeset_unified))]
        63 => {
            request.exact(16)?;
            let [device, display, _head_mask] = read_words(request)?;
            let _owner = owner_lock();
            file.with_state(|state| {
                queries::display_slot(state, device, display)?;
                permissions::require_sub_owner(state, file, device).map_err(|_| EINVAL)?;
                // Accelerating an empty list of enabled controls is a no-op.
                Ok(())
            })
        }
        _ => Err(EINVAL),
    }
}

#[cfg(nv_rs_modeset_unified)]
fn semaphore_control(file: &File, request: &Request) -> Status {
    use crate::modeset_hw_commit_native::memory::SemaphoreMap;
    if request.command != 61 {
        request.exact(16)?;
        let [device, display, arg] = read_words(request)?;
        let _owner = owner_lock();
        return file.with_state(|state| {
            let slot = queries::display_slot(state, device, display)?;
            // SAFETY: The file mutex excludes standalone close.
            let (vblank, _) = unsafe { slot.as_ref() }.ok_or(EINVAL)?.semaphore_device();
            if request.command == 62 {
                if !vblank.remove_control(slot.cast(), display, arg, true) {
                    return Err(EINVAL);
                }
            } else {
                permissions::require_sub_owner(state, file, device).map_err(|_| EINVAL)?;
                vblank.accelerate(arg);
            }
            Ok(())
        });
    }

    request.exact(32)?;
    let [device, display, surface, _, lo, hi] = read_words(request)?;
    let offset = u64::from(lo) | (u64::from(hi) << 32);
    let handle = {
        let _owner = owner_lock();
        file.with_state(|state| {
            let slot = queries::display_slot(state, device, display)?;
            // SAFETY: The owner and file guards pin the backing and the
            // standalone device. A reservation owns no backing reference.
            unsafe {
                let (vblank, gpu) = slot.as_ref().ok_or(EINVAL)?.semaphore_device();
                super::surface::with_rm_file(file, device, surface, offset, |_, _| Ok(()))?;
                vblank.check_irqs(gpu)?;
                vblank.controls.reserve(slot.cast(), display)
            }
        })?
    };

    // Userfaultfd can block this copy indefinitely. Hold no driver lock,
    // device or surface reference while publishing the reserved handle.
    let reply = request.write(24, &handle);
    let _owner = owner_lock();
    file.with_state(|state| {
        // Device handles are monotonic. A concurrent close has already
        // canceled all reservations on that standalone display.
        let slot = queries::display_slot(state, device, display)?;
        // SAFETY: The file mutex excludes concurrent standalone close.
        let (vblank, gpu) = unsafe { slot.as_ref() }.ok_or(EINVAL)?.semaphore_device();
        let result = reply.and_then(|()| {
            vblank.check_irqs(gpu)?;
            // SAFETY: The owner lock excludes backing retirement. The
            // standalone display cancels this control before its last put.
            unsafe {
                super::surface::with_rm_file(file, device, surface, offset, |file, size| {
                    let mapping = SemaphoreMap::import(gpu, file, size, offset)?;
                    vblank.publish_control(slot.cast(), display, handle, mapping)
                })
            }
        });
        if result.is_err() {
            vblank.remove_control(slot.cast(), display, handle, false);
        }
        result
    })
}
