// SPDX-License-Identifier: MIT

//! Remaining standalone NVKMS control validation and device commands.

use super::{bindings, check, owner_lock, queries, File, Request, Status, EBADF, EINVAL, EOPNOTSUPP};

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
    fn nv_rs_nvkms_validate_register_deferred_request_fifo(
        address: u64,
        size: u32,
        device_handle: u32,
        surface_handle: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_unregister_deferred_request_fifo(
        address: u64,
        size: u32,
        device_handle: u32,
        fifo_handle: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_join_swap_group(
        address: u64,
        size: u32,
        device_handle: u32,
        swap_group_handle: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_leave_swap_group(
        address: u64,
        size: u32,
        device_handle: u32,
        swap_group_handle: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_set_swap_group_clip_list(
        address: u64,
        size: u32,
        device_handle: u32,
        swap_group_handle: u32,
        n_clip_rects: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_grant_swap_group(
        address: u64,
        size: u32,
        device_handle: u32,
        swap_group_handle: u32,
        fd: i32,
    ) -> i32;
    fn nv_rs_nvkms_validate_acquire_swap_group(
        address: u64,
        size: u32,
        device_handle: u32,
        fd: i32,
    ) -> i32;
    fn nv_rs_nvkms_validate_release_swap_group(
        address: u64,
        size: u32,
        device_handle: u32,
        swap_group_handle: u32,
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
    fn nv_rs_nvkms_validate_enable_vblank_sync_object(
        address: u64,
        size: u32,
        device_handle: u32,
        disp_handle: u32,
        head: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_disable_vblank_sync_object(
        address: u64,
        size: u32,
        device_handle: u32,
        disp_handle: u32,
        head: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_set_fliplock_group(
        address: u64,
        size: u32,
        device_handle: u32,
        disp_handle: u32,
        head: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_enable_vblank_sem_control(
        address: u64,
        size: u32,
        device_handle: u32,
        disp_handle: u32,
        head: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_disable_vblank_sem_control(
        address: u64,
        size: u32,
        device_handle: u32,
        disp_handle: u32,
        head: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_accel_vblank_sem_controls(
        address: u64,
        size: u32,
        device_handle: u32,
        disp_handle: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_580_cmd_63(address: u64, size: u32, device_handle: u32) -> i32;
    fn nv_rs_nvkms_validate_580_cmd_64(address: u64, size: u32, device_handle: u32) -> i32;
    fn nv_rs_nvkms_cmd64_mark(gpu: u32, index: u32) -> i32;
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

fn mark_device_slot(file: &File, request: &Request) -> Status {
    request.exact(12)?;
    let [handle, index] = request.read::<[u32; 2]>()?;
    check(unsafe { nv_rs_nvkms_validate_580_cmd_64(request.address, request.size, handle) })?;
    {
        let _owner = owner_lock();
        file.with_state(|state| {
            let device = state.device(handle).ok_or(EINVAL)?;
            check(unsafe { nv_rs_nvkms_cmd64_mark(device.gpu, index) })
        })?;
    }
    request.write(8, &0_u32)
}

fn require_group(file: &File, device: u32, group: u32) -> Status {
    file.with_state(|state| {
        if state.device(device).is_some()
            && state
                .groups
                .iter()
                .any(|entry| entry.device == device && entry.handle == group)
        {
            Ok(())
        } else {
            Err(EINVAL)
        }
    })
}

fn require_fd(fd: i32) -> Status {
    // These commands accept any live file descriptor before checking backend support.
    let file = unsafe { bindings::fget(fd as u32) };
    if file.is_null() {
        return Err(EBADF);
    }
    unsafe { bindings::fput(file) };
    Ok(())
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
        44 => validate!(
            12,
            [device_handle, surface_handle],
            nv_rs_nvkms_validate_register_deferred_request_fifo(device_handle, surface_handle),
            require_device(file, device_handle)
        ),
        45 => validate!(
            12,
            [device_handle, fifo_handle],
            nv_rs_nvkms_validate_unregister_deferred_request_fifo(device_handle, fifo_handle),
            require_device(file, device_handle)
        ),
        48 => validate!(
            2568,
            [device_handle, swap_group_handle],
            nv_rs_nvkms_validate_join_swap_group(device_handle, swap_group_handle),
            require_group(file, device_handle, swap_group_handle)
        ),
        49 => validate!(
            1032,
            [device_handle, swap_group_handle],
            nv_rs_nvkms_validate_leave_swap_group(device_handle, swap_group_handle),
            require_group(file, device_handle, swap_group_handle)
        ),
        50 => validate!(
            32,
            [device_handle, swap_group_handle, n_clip_rects],
            nv_rs_nvkms_validate_set_swap_group_clip_list(
                device_handle,
                swap_group_handle,
                n_clip_rects
            ),
            require_group(file, device_handle, swap_group_handle)
        ),
        51 => validate!(
            16,
            [device_handle, swap_group_handle, fd],
            nv_rs_nvkms_validate_grant_swap_group(device_handle, swap_group_handle, fd as i32),
            require_group(file, device_handle, swap_group_handle)
                .and_then(|()| require_fd(fd as i32))
        ),
        52 => validate!(
            12,
            [device_handle, fd],
            nv_rs_nvkms_validate_acquire_swap_group(device_handle, fd as i32),
            require_device(file, device_handle).and_then(|()| require_fd(fd as i32))
        ),
        53 => validate!(
            12,
            [device_handle, swap_group_handle],
            nv_rs_nvkms_validate_release_swap_group(device_handle, swap_group_handle),
            require_device(file, device_handle)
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
        56 => validate!(
            12,
            [device_handle, disp_handle, head],
            nv_rs_nvkms_validate_enable_vblank_sync_object(device_handle, disp_handle, head),
            require_head(file, device_handle, disp_handle, head)
        ),
        57 => validate!(
            20,
            [device_handle, disp_handle, head, _sync],
            nv_rs_nvkms_validate_disable_vblank_sync_object(device_handle, disp_handle, head),
            require_head(file, device_handle, disp_handle, head)
        ),
        59 => validate!(
            20,
            [device_handle, disp_handle, head, _group],
            nv_rs_nvkms_validate_set_fliplock_group(device_handle, disp_handle, head),
            require_head(file, device_handle, disp_handle, head)
        ),
        60 => validate!(
            328,
            [device_handle, disp_handle, head],
            nv_rs_nvkms_validate_enable_vblank_sem_control(device_handle, disp_handle, head),
            require_display(file, device_handle, disp_handle)
        ),
        61 => validate!(
            32,
            [device_handle, disp_handle, head, _sem],
            nv_rs_nvkms_validate_disable_vblank_sem_control(device_handle, disp_handle, head),
            require_display(file, device_handle, disp_handle)
        ),
        62 => validate!(
            16,
            [device_handle, disp_handle, _count],
            nv_rs_nvkms_validate_accel_vblank_sem_controls(device_handle, disp_handle),
            require_display(file, device_handle, disp_handle)
        ),
        63 => validate!(
            16,
            [device_handle, _first, _second],
            nv_rs_nvkms_validate_580_cmd_63(device_handle),
            require_device(file, device_handle)
        ),
        64 => return mark_device_slot(file, request),
        _ => Err(EINVAL),
    }?;
    // No backend is registered for the control operations above.
    Err(EOPNOTSUPP)
}
