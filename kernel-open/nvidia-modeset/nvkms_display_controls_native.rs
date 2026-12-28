// SPDX-License-Identifier: MIT

//! Standalone NVKMS cursor, flip, and display status controls.

use super::{
    check, owner_lock, permissions, queries, require_owner, File, Request, Status,
    EINVAL, ENOMEM, EOPNOTSUPP,
};
use crate::modeset_hw_commit_native::HeadControl;
use core::mem::size_of;
use kernel::{
    alloc::{flags::GFP_KERNEL, KVVec},
    transmute::FromBytes,
    uaccess::{UserPtr, UserSlice},
};

type Validator = unsafe extern "C" fn(u64, u32, u32, u32, u32) -> i32;

unsafe extern "Rust" {
    fn nv_rs_nvkms_validate_idle_base_channel(address: u64, size: u32, handle: u32) -> Status;
}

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
    fn nv_rs_nvkms_validate_query_dpy_crc32(
        address: u64,
        size: u32,
        handle: u32,
        display: u32,
        head: u32,
    ) -> i32;
    fn nv_rs_nvkms_surface_exists(file: u64, device: u32, surface: u32) -> u8;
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
    control(file, [handle, display, head], HeadControl::CursorOff, [surface, 0], false)?;
    request.write(48, &0u32)
}

fn control(
    file: &File,
    [handle, display, head]: [u32; 3],
    op: HeadControl,
    surfaces: [u32; 2],
    enabled: bool,
) -> Status<u8> {
    let _owner = owner_lock();
    file.with_state(|state| {
        let device = queries::display_head(state, handle, display, head)?;
        if head >= 4 {
            return Err(EINVAL);
        }
        let lut = matches!(op, HeadControl::LutOff);
        if lut {
            // Refuse unrelated clients before waiting on the commit lock.
            if !permissions::head_allowed(file, device, display, head, u32::MAX, 1) {
                return Err(super::EPERM);
            }
        } else if !matches!(op, HeadControl::LutNotifier) {
            require_owner(state, file, handle)?;
        }
        // SAFETY: The file lock excludes release_device and pins the display.
        let output = unsafe { device.display.as_ref() }.ok_or(-(kernel::bindings::ENODEV as i32))?;
        output.control_head(head, op, |dpy| {
            // A concurrent DRM commit may have rebound this head.
            if lut && !permissions::head_allowed(file, device, display, head, dpy, 1) {
                return Err(super::EPERM);
            }
            for surface in surfaces {
                // SAFETY: The owner lock also serializes surface retirement.
                if surface != 0 && unsafe { nv_rs_nvkms_surface_exists(file.id(), handle, surface) } == 0 {
                    return Err(EINVAL);
                }
            }
            // Active surfaces still require a DMA context binding.
            if enabled || surfaces != [0, 0] {
                return Err(-(kernel::bindings::ENODEV as i32));
            }
            Ok(())
        })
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
    control(file, [handle, display, head], HeadControl::Move(x, y), [0, 0], false)?;
    request.write(16, &0_u32)
}

fn set_lut(file: &File, request: &Request) -> Status {
    request.exact(72)?;
    let words = request.read::<[u32; 17]>()?;
    let args = [words[0], words[1], words[2]];
    validate(request, nv_rs_nvkms_validate_set_lut, args)?;
    // Input/output handles at byte 12/40 and enable bytes at 24/52.
    let enabled = words[6].to_ne_bytes()[0] != 0 || words[13].to_ne_bytes()[0] != 0;
    control(file, args, HeadControl::LutOff, [words[3], words[10]], enabled)?;
    request.write(68, &0u32)
}

fn check_lut(file: &File, request: &Request) -> Status {
    request.exact(20)?;
    let args = request.read::<[u32; 3]>()?;
    validate(request, nv_rs_nvkms_validate_check_lut_notifier, args)?;
    let done = control(file, args, HeadControl::LutNotifier, [0, 0], false)?;
    request.write(16, &done)
}

// NvKmsIdleBaseChannelParams carries four subdevice masks, one per
// hardware head. Only subdevice zero exists on a standalone display.
fn idle_base_channel(file: &File, request: &Request) -> Status {
    request.exact(36)?;
    let [handle, selected @ ..] = request.read::<[u32; 5]>()?;
    // SAFETY: Both modules pass the same typed Rust scalars by value.
    unsafe { nv_rs_nvkms_validate_idle_base_channel(request.address, request.size, handle) }?;
    let pin = {
        let _owner = owner_lock();
        file.with_state(|state| {
            let slot = permissions::require_sub_owner(state, file, handle)?;
            if slot.display.is_null() {
                return Ok(None);
            }
            // SAFETY: Keep the file lock from permission check through the
            // independent device retain, excluding concurrent FREE_DEVICE.
            unsafe { queries::RetainedDevice::retain(slot.display) }
                .map(Some)
                .ok_or(super::EPERM)
        })?
    };
    #[cfg(nv_rs_modeset_unified)]
    let busy = pin.map_or([0; 4], |device| wait_base_channels(&device, selected));
    #[cfg(not(nv_rs_modeset_unified))]
    let busy = {
        let _ = selected;
        if pin.is_some() {
            return Err(EOPNOTSUPP);
        }
        [0u32; 4]
    };
    // User faults cannot keep the pinned device alive across hot unplug.
    request.write(20, &busy)
}

#[cfg(nv_rs_modeset_unified)]
fn wait_base_channels(device: &queries::RetainedDevice, selected: [u32; 4]) -> [u32; 4] {
    use kernel::bindings;
    // SAFETY: The ioctl runs in process context. No owner, file or KMS
    // guard is held across a sleep. Each pass resamples all chosen heads.
    unsafe {
        let deadline = bindings::ktime_get().saturating_add(2_000_000_000);
        loop {
            let busy = device.busy_base_channels(selected);
            if busy == [0; 4] || bindings::ktime_get() > deadline {
                return busy;
            }
            bindings::usleep_range_state(100, 200, bindings::TASK_UNINTERRUPTIBLE);
        }
    }
}

#[repr(C)]
struct FlipRequest {
    device: u32,
    _pad: u32,
    heads: u64,
    count: u32,
    commit: u8,
    _tail: [u8; 3],
}

// SAFETY: All fields consist of integer values and every bit pattern is valid.
unsafe impl FromBytes for FlipRequest {}
const _: () = assert!(size_of::<FlipRequest>() == 24);

fn validate_flip_heads(snapshot: &[u8], heads: u32, abi: super::wire::Abi) -> Status {
    let mut used = 0u32;
    for record in snapshot.chunks_exact(abi.flip_head_size() as usize) {
        let [a, b, c, d, e, f, g, h, ..] = *record else {
            return Err(EINVAL);
        };
        let first = u32::from_ne_bytes([a, b, c, d]);
        let head = if abi == super::wire::Abi::R620 {
            first
        } else if first == 0 {
            u32::from_ne_bytes([e, f, g, h])
        } else {
            return Err(EINVAL); // only subdevice zero is exposed
        };
        if head >= heads || head >= 4 || used & (1 << head) != 0 {
            return Err(EINVAL);
        }
        used |= 1 << head;
    }
    Ok(())
}

fn flip(file: &File, request: &Request, abi: super::wire::Abi) -> Status {
    request.exact(abi.flip_size())?;
    let data = request.read::<FlipRequest>()?;
    let stride = super::wire::protocol::validate_flip(
        request.address, request.size, abi, data.device, data.heads, data.count,
    )?;
    permissions::require_flip(file, data.device)?;
    // FlipPrepUser caps the count at 32. Snapshot the full array before
    // acquiring the display reference, so user faults cannot delay removal.
    let bytes = data.count as usize * stride as usize;
    let mut snapshot = KVVec::with_capacity(bytes, GFP_KERNEL).map_err(|_| ENOMEM)?;
    snapshot.resize(bytes, 0u8, GFP_KERNEL).map_err(|_| ENOMEM)?;
    UserSlice::new(UserPtr::from_addr(data.heads as usize), bytes)
        .reader()
        .read_slice(&mut snapshot[..])
        .map_err(|err| err.to_errno())?;
    let missing = -(kernel::bindings::ENODEV as i32);
    file.with_state(|state| {
        let device = state.device(data.device).ok_or(missing)?;
        // SAFETY: The file mutex pins the standalone display for this call.
        let display = unsafe { device.display.as_ref() }.ok_or(missing)?;
        validate_flip_heads(&snapshot, device.heads, abi)?;
        // Only DRM atomic commits program the per-head surfaces.
        if !display.flip_ready() || data.commit != 0 {
            return Err(missing);
        }
        Ok(())
    })
}

fn dynamic_interest(request: &Request) -> Status {
    super::wire::protocol::validate_declare_dynamic_dpy_interest(request.address, request.size)?;
    request.write(16, &0_u32)
}

fn query_crc(file: &File, request: &Request) -> Status {
    request.exact(36)?;
    let args @ [handle, display, head] = request.read::<[u32; 3]>()?;
    validate(request, nv_rs_nvkms_validate_query_dpy_crc32, args)?;
    // Check authority and pin the device while FREE_DEVICE is excluded.
    // Never hold the owner or file lock while waiting for display hardware.
    let pin = {
        let _owner = owner_lock();
        file.with_state(|state| {
            let device = queries::display_head(state, handle, display, head)?;
            permissions::require_sub_owner(state, file, handle)?;
            // SAFETY: The file mutex protects the standalone display pointer.
            Ok::<_, i32>(if device.display.is_null() {
                None
            } else {
                unsafe { queries::RetainedDevice::retain(device.display) }
            })
        })?
    };
    let mut reply = [0_u8; 24];
    #[cfg(nv_rs_modeset_unified)]
    if let Some(frame) = pin.and_then(|device| device.frame_crc(head).ok()) {
        for (slot, value) in [frame.compositor, frame.raster, frame.output].into_iter().enumerate() {
            let offset = slot * 8;
            reply[offset..offset + 4].copy_from_slice(&value.to_ne_bytes());
            reply[offset + 4] = 1;
        }
    }
    #[cfg(not(nv_rs_modeset_unified))]
    drop(pin);
    request.write(12, &reply)
}

pub(super) fn ioctl(file: &File, request: &Request, abi: super::wire::Abi) -> Status {
    match request.command {
        10 => set_cursor_image(file, request),
        11 => move_cursor(file, request),
        12 => set_lut(file, request),
        13 => check_lut(file, request),
        14 => idle_base_channel(file, request),
        15 => flip(file, request, abi),
        16 => dynamic_interest(request),
        43 => query_crc(file, request),
        _ => Err(EINVAL),
    }
}
