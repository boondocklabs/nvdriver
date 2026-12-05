// SPDX-License-Identifier: MIT

//! NVKMS control validation for the standalone, headless NVKMS device.

use super::{bindings, check, surface, File, Request, Status, EBADF, EINVAL, EOPNOTSUPP};

unsafe extern "C" {
    fn nv_rs_nvkms_validate_query_connector_static_data(
        address: u64,
        size: u32,
        device_handle: u32,
        disp_handle: u32,
        connector_handle: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_query_connector_dynamic_data(
        address: u64,
        size: u32,
        device_handle: u32,
        disp_handle: u32,
        connector_handle: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_query_dpy_static_data(
        address: u64,
        size: u32,
        device_handle: u32,
        disp_handle: u32,
        dpy_id: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_query_dpy_dynamic_data(
        address: u64,
        size: u32,
        device_handle: u32,
        disp_handle: u32,
        dpy_id: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_mode_index(
        address: u64,
        size: u32,
        device_handle: u32,
        disp_handle: u32,
        dpy_id: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_mode(
        address: u64,
        size: u32,
        device_handle: u32,
        disp_handle: u32,
        dpy_id: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_set_mode(
        address: u64,
        size: u32,
        device_handle: u32,
        requested_disps_bitmask: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_set_cursor_image(
        address: u64,
        size: u32,
        device_handle: u32,
        disp_handle: u32,
        head: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_move_cursor(
        address: u64,
        size: u32,
        device_handle: u32,
        disp_handle: u32,
        head: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_set_lut(
        address: u64,
        size: u32,
        device_handle: u32,
        disp_handle: u32,
        head: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_check_lut_notifier(
        address: u64,
        size: u32,
        device_handle: u32,
        disp_handle: u32,
        head: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_idle_base_channel(
        address: u64,
        size: u32,
        device_handle: u32,
        disp_handle: u32,
        head_mask: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_flip(
        address: u64,
        size: u32,
        device_handle: u32,
        disp_handle: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_declare_dynamic_dpy_interest(
        address: u64,
        size: u32,
        device_handle: u32,
        disp_handle: u32,
        dpy_id: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_set_dpy_attribute(
        address: u64,
        size: u32,
        device_handle: u32,
        disp_handle: u32,
        dpy_id: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_get_dpy_attribute(
        address: u64,
        size: u32,
        device_handle: u32,
        disp_handle: u32,
        dpy_id: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_get_dpy_attribute_valid_values(
        address: u64,
        size: u32,
        device_handle: u32,
        disp_handle: u32,
        dpy_id: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_set_disp_attribute(
        address: u64,
        size: u32,
        device_handle: u32,
        disp_handle: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_get_disp_attribute(
        address: u64,
        size: u32,
        device_handle: u32,
        disp_handle: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_get_disp_attribute_valid_values(
        address: u64,
        size: u32,
        device_handle: u32,
        disp_handle: u32,
    ) -> i32;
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
    fn nv_rs_nvkms_validate_clear_unicast_event(address: u64, size: u32, event_fd: i32) -> i32;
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
    fn nv_rs_nvkms_validate_grant_permissions(
        address: u64,
        size: u32,
        device_handle: u32,
        fd: i32,
        perm_type: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_acquire_permissions(
        address: u64,
        size: u32,
        device_handle: u32,
        fd: i32,
    ) -> i32;
    fn nv_rs_nvkms_validate_revoke_permissions(
        address: u64,
        size: u32,
        device_handle: u32,
        perm_type: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_query_dpy_crc32(
        address: u64,
        size: u32,
        device_handle: u32,
        disp_handle: u32,
        dpy_id: u32,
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
    fn nv_rs_nvkms_validate_notify_vblank(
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
}

fn require_device(file: &File, device: u32) -> Status {
    file.with_state(|state| state.device(device).ok_or(EINVAL).map(|_| ()))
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
    // Standalone NVKMS advertises no display heads or framelock boards.
    macro_rules! validate {
        ($bytes:literal, [$($word:ident),+], $validator:ident($($arg:expr),+), $requirement:expr) => {{
            request.exact($bytes)?;
            let [$($word),+] = read_words(request)?;
            check(unsafe { $validator(address, size, $($arg),+) })?;
            $requirement
        }};
    }
    match request.command {
        3 => validate!(
            44,
            [device_handle, disp_handle, connector_handle],
            nv_rs_nvkms_validate_query_connector_static_data(
                device_handle,
                disp_handle,
                connector_handle
            ),
            Err(EINVAL)
        ),
        4 => validate!(
            20,
            [device_handle, disp_handle, connector_handle],
            nv_rs_nvkms_validate_query_connector_dynamic_data(
                device_handle,
                disp_handle,
                connector_handle
            ),
            Err(EINVAL)
        ),
        5 => validate!(
            92,
            [device_handle, disp_handle, dpy_id],
            nv_rs_nvkms_validate_query_dpy_static_data(device_handle, disp_handle, dpy_id),
            Err(EINVAL)
        ),
        6 => validate!(
            37160,
            [device_handle, disp_handle, dpy_id],
            nv_rs_nvkms_validate_query_dpy_dynamic_data(device_handle, disp_handle, dpy_id),
            Err(EINVAL)
        ),
        7 => validate!(
            720,
            [device_handle, disp_handle, dpy_id],
            nv_rs_nvkms_validate_mode_index(device_handle, disp_handle, dpy_id),
            Err(EINVAL)
        ),
        8 => validate!(
            640,
            [device_handle, disp_handle, dpy_id],
            nv_rs_nvkms_validate_mode(device_handle, disp_handle, dpy_id),
            Err(EINVAL)
        ),
        9 => validate!(
            171936,
            [device_handle, requested_disps_bitmask],
            nv_rs_nvkms_validate_set_mode(device_handle, requested_disps_bitmask),
            require_device(file, device_handle)
        ),
        10 => validate!(
            52,
            [device_handle, disp_handle, head],
            nv_rs_nvkms_validate_set_cursor_image(device_handle, disp_handle, head),
            Err(EINVAL)
        ),
        11 => validate!(
            20,
            [device_handle, disp_handle, head],
            nv_rs_nvkms_validate_move_cursor(device_handle, disp_handle, head),
            Err(EINVAL)
        ),
        12 => validate!(
            72,
            [device_handle, disp_handle, head],
            nv_rs_nvkms_validate_set_lut(device_handle, disp_handle, head),
            Err(EINVAL)
        ),
        13 => validate!(
            20,
            [device_handle, disp_handle, head],
            nv_rs_nvkms_validate_check_lut_notifier(device_handle, disp_handle, head),
            Err(EINVAL)
        ),
        14 => validate!(
            36,
            [device_handle, disp_handle, head_mask],
            nv_rs_nvkms_validate_idle_base_channel(device_handle, disp_handle, head_mask),
            Err(EINVAL)
        ),
        15 => validate!(
            3112,
            [device_handle, disp_handle],
            nv_rs_nvkms_validate_flip(device_handle, disp_handle),
            require_device(file, device_handle)
        ),
        16 => validate!(
            20,
            [device_handle, disp_handle, dpy_id, _interest],
            nv_rs_nvkms_validate_declare_dynamic_dpy_interest(device_handle, disp_handle, dpy_id),
            Err(EINVAL)
        ),
        22 => validate!(
            32,
            [device_handle, disp_handle, dpy_id],
            nv_rs_nvkms_validate_set_dpy_attribute(device_handle, disp_handle, dpy_id),
            Err(EINVAL)
        ),
        23 => validate!(
            24,
            [device_handle, disp_handle, dpy_id],
            nv_rs_nvkms_validate_get_dpy_attribute(device_handle, disp_handle, dpy_id),
            Err(EINVAL)
        ),
        24 => validate!(
            40,
            [device_handle, disp_handle, dpy_id],
            nv_rs_nvkms_validate_get_dpy_attribute_valid_values(device_handle, disp_handle, dpy_id),
            Err(EINVAL)
        ),
        25 => validate!(
            32,
            [device_handle, disp_handle],
            nv_rs_nvkms_validate_set_disp_attribute(device_handle, disp_handle),
            Err(EINVAL)
        ),
        26 => validate!(
            24,
            [device_handle, disp_handle],
            nv_rs_nvkms_validate_get_disp_attribute(device_handle, disp_handle),
            Err(EINVAL)
        ),
        27 => validate!(
            40,
            [device_handle, disp_handle],
            nv_rs_nvkms_validate_get_disp_attribute_valid_values(device_handle, disp_handle),
            Err(EINVAL)
        ),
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
        34 => validate!(
            8,
            [event_fd],
            nv_rs_nvkms_validate_clear_unicast_event(event_fd as i32),
            surface::ModesetFd::get(event_fd as i32).map(|_| ())
        ),
        35 => validate!(
            32,
            [device_handle, disp_handle],
            nv_rs_nvkms_validate_get_3dvision_dongle_param_bytes(device_handle, disp_handle),
            Err(EINVAL)
        ),
        36 => validate!(
            24,
            [device_handle, disp_handle],
            nv_rs_nvkms_validate_set_3dvision_aegis_params(device_handle, disp_handle),
            Err(EINVAL)
        ),
        37 => validate!(
            1196,
            [device_handle, disp_handle, head],
            nv_rs_nvkms_validate_set_layer_position(device_handle, disp_handle, head),
            Err(EINVAL)
        ),
        40 => validate!(
            144,
            [fd, device_handle, perm_type],
            nv_rs_nvkms_validate_grant_permissions(device_handle, fd as i32, perm_type),
            require_device(file, device_handle).and_then(|()| require_fd(fd as i32))
        ),
        41 => validate!(
            140,
            [fd, device_handle],
            nv_rs_nvkms_validate_acquire_permissions(device_handle, fd as i32),
            require_device(file, device_handle).and_then(|()| require_fd(fd as i32))
        ),
        42 => validate!(
            144,
            [device_handle, perm_type],
            nv_rs_nvkms_validate_revoke_permissions(device_handle, perm_type),
            require_device(file, device_handle)
        ),
        43 => validate!(
            36,
            [device_handle, disp_handle, dpy_id],
            nv_rs_nvkms_validate_query_dpy_crc32(device_handle, disp_handle, dpy_id),
            Err(EINVAL)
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
            [device_handle, disp_handle],
            nv_rs_nvkms_validate_switch_mux(device_handle, disp_handle),
            Err(EINVAL)
        ),
        55 => validate!(
            16,
            [device_handle, disp_handle],
            nv_rs_nvkms_validate_get_mux_state(device_handle, disp_handle),
            Err(EINVAL)
        ),
        56 => validate!(
            12,
            [device_handle, disp_handle, head],
            nv_rs_nvkms_validate_enable_vblank_sync_object(device_handle, disp_handle, head),
            Err(EINVAL)
        ),
        57 => validate!(
            20,
            [device_handle, disp_handle, head],
            nv_rs_nvkms_validate_disable_vblank_sync_object(device_handle, disp_handle, head),
            Err(EINVAL)
        ),
        58 => validate!(
            20,
            [device_handle, disp_handle, head],
            nv_rs_nvkms_validate_notify_vblank(device_handle, disp_handle, head),
            Err(EINVAL)
        ),
        59 => validate!(
            20,
            [device_handle, disp_handle, head],
            nv_rs_nvkms_validate_set_fliplock_group(device_handle, disp_handle, head),
            Err(EINVAL)
        ),
        60 => validate!(
            328,
            [device_handle, disp_handle, head],
            nv_rs_nvkms_validate_enable_vblank_sem_control(device_handle, disp_handle, head),
            Err(EINVAL)
        ),
        61 => validate!(
            32,
            [device_handle, disp_handle, head],
            nv_rs_nvkms_validate_disable_vblank_sem_control(device_handle, disp_handle, head),
            Err(EINVAL)
        ),
        62 => validate!(
            16,
            [device_handle, disp_handle],
            nv_rs_nvkms_validate_accel_vblank_sem_controls(device_handle, disp_handle),
            Err(EINVAL)
        ),
        63 => validate!(
            16,
            [device_handle],
            nv_rs_nvkms_validate_580_cmd_63(device_handle),
            require_device(file, device_handle)
        ),
        64 => validate!(
            12,
            [device_handle],
            nv_rs_nvkms_validate_580_cmd_64(device_handle),
            require_device(file, device_handle)
        ),
        _ => Err(EINVAL),
    }?;
    // No backend is registered for the control operations above.
    Err(EOPNOTSUPP)
}
