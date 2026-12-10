// SPDX-License-Identifier: MIT

//! Standalone NVKMS cursor, flip, and display status controls.

use super::{
    check, events::Display, owner_lock, permissions, queries, require_owner, File, Request, Status,
    EINVAL, EOPNOTSUPP,
};
use core::mem::size_of;
use kernel::transmute::FromBytes;

type Validator = unsafe extern "C" fn(u64, u32, u32, u32, u32) -> i32;

unsafe extern "C" {
    fn nv_rs_nvkms_validate_set_cursor_image(
        address: u64,
        size: u32,
        handle: u32,
        display: u32,
        head: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_move_cursor(
        address: u64,
        size: u32,
        handle: u32,
        display: u32,
        head: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_set_lut(
        address: u64,
        size: u32,
        handle: u32,
        display: u32,
        head: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_check_lut_notifier(
        address: u64,
        size: u32,
        handle: u32,
        display: u32,
        head: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_idle_base_channel(
        address: u64,
        size: u32,
        handle: u32,
        display: u32,
        mask: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_declare_dynamic_dpy_interest(
        address: u64,
        size: u32,
        handle: u32,
        display: u32,
        dpy: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_query_dpy_crc32(
        address: u64,
        size: u32,
        handle: u32,
        display: u32,
        head: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_flip_580(
        address: u64,
        size: u32,
        device: u32,
        heads: u64,
        count: u32,
    ) -> i32;
    fn nv_rs_nvkms_surface_exists(file: u64, device: u32, surface: u32) -> u8;
    fn kms_standalone_move_cursor(display: *const Display, head: u32, x: i16, y: i16) -> i32;
}

fn validate(
    request: &Request,
    validator: Validator,
    [handle, display, selector]: [u32; 3],
) -> Status {
    check(unsafe { validator(request.address, request.size, handle, display, selector) })
}

fn set_cursor_image(file: &File, request: &Request) -> Status {
    request.exact(52)?;
    let [handle, display, head, surface] = request.read::<[u32; 4]>()?;
    validate(
        request,
        nv_rs_nvkms_validate_set_cursor_image,
        [handle, display, head],
    )?;
    let _owner = owner_lock();
    file.with_state(|state| {
        queries::display_head(state, handle, display, head)?;
        if surface != 0 && unsafe { nv_rs_nvkms_surface_exists(file.id(), handle, surface) } == 0 {
            return Err(EINVAL);
        }
        // The stock surface handle needs an NVKMS-to-hardware cursor backing mapping.
        Err(EOPNOTSUPP)
    })
}

fn move_cursor(file: &File, request: &Request) -> Status {
    request.exact(20)?;
    let [handle, display, head, position] = request.read::<[u32; 4]>()?;
    validate(
        request,
        nv_rs_nvkms_validate_move_cursor,
        [handle, display, head],
    )?;
    let [x0, x1, y0, y1] = position.to_ne_bytes();
    let x = i16::from_ne_bytes([x0, x1]);
    let y = i16::from_ne_bytes([y0, y1]);
    {
        let _owner = owner_lock();
        file.with_state(|state| {
            let device = queries::display_head(state, handle, display, head)?;
            require_owner(state, file, handle)?;
            check(unsafe { kms_standalone_move_cursor(device.display, head, x, y) })
        })?;
    }
    request.write(16, &0_u32)
}

fn unsupported_lut(file: &File, request: &Request, size: u32, validator: Validator) -> Status {
    request.exact(size)?;
    let args @ [handle, display, head] = request.read::<[u32; 3]>()?;
    validate(request, validator, args)?;
    file.with_state(|state| queries::display_head(state, handle, display, head))?;
    Err(EOPNOTSUPP)
}

fn idle_base_channel(file: &File, request: &Request) -> Status {
    request.exact(36)?;
    let args @ [handle, display, _mask] = request.read::<[u32; 3]>()?;
    validate(request, nv_rs_nvkms_validate_idle_base_channel, args)?;
    file.with_state(|state| queries::display_slot(state, handle, display))?;
    Err(EOPNOTSUPP)
}

#[repr(C)]
struct FlipRequest {
    device: u32,
    _pad: u32,
    heads: u64,
    count: u32,
    _commit: u8,
    _tail: [u8; 3],
}

// SAFETY: All fields consist of integer values and every bit pattern is valid.
unsafe impl FromBytes for FlipRequest {}
const _: () = assert!(size_of::<FlipRequest>() == 24);

fn flip(file: &File, request: &Request) -> Status {
    request.exact(3112)?;
    let data = request.read::<FlipRequest>()?;
    check(unsafe {
        nv_rs_nvkms_validate_flip_580(
            request.address,
            request.size,
            data.device,
            data.heads,
            data.count,
        )
    })?;
    permissions::require_flip(file, data.device)?;
    // The per-head surface array is still unsupported.
    Err(EOPNOTSUPP)
}

fn dynamic_interest(file: &File, request: &Request) -> Status {
    request.exact(20)?;
    let [handle, display, dpy, interest] = request.read::<[u32; 4]>()?;
    validate(
        request,
        nv_rs_nvkms_validate_declare_dynamic_dpy_interest,
        [handle, display, dpy],
    )?;
    file.with_state(|state| queries::display_slot(state, handle, display))?;
    if interest != 0 {
        return Err(EOPNOTSUPP);
    }
    request.write(16, &0_u32)
}

fn query_crc(file: &File, request: &Request) -> Status {
    request.exact(36)?;
    let args @ [handle, display, head] = request.read::<[u32; 3]>()?;
    validate(request, nv_rs_nvkms_validate_query_dpy_crc32, args)?;
    let reply = file.with_state(|state| -> Result<[u8; 24], i32> {
        let device = queries::display_head(state, handle, display, head)?;
        #[cfg(nv_rs_modeset_unified)]
        if let Some(display) = unsafe { device.display.as_ref() } {
            if let Ok(frame) = display.frame_crc(head) {
                let mut reply = [0_u8; 24];
                for (slot, value) in [frame.compositor, frame.raster, frame.output]
                    .into_iter()
                    .enumerate()
                {
                    let offset = slot * 8;
                    reply[offset..offset + 4].copy_from_slice(&value.to_ne_bytes());
                    reply[offset + 4] = 1;
                }
                return Ok(reply);
            }
        }
        #[cfg(not(nv_rs_modeset_unified))]
        let _ = device;
        Ok([0_u8; 24])
    })?;
    request.write(12, &reply)
}

pub(super) fn ioctl(file: &File, request: &Request) -> Status {
    match request.command {
        10 => set_cursor_image(file, request),
        11 => move_cursor(file, request),
        12 => unsupported_lut(file, request, 72, nv_rs_nvkms_validate_set_lut),
        13 => unsupported_lut(file, request, 20, nv_rs_nvkms_validate_check_lut_notifier),
        14 => idle_base_channel(file, request),
        15 => flip(file, request),
        16 => dynamic_interest(file, request),
        43 => query_crc(file, request),
        _ => Err(EINVAL),
    }
}
