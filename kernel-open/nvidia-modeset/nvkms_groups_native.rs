// SPDX-License-Identifier: MIT

//! Standalone NVKMS FIFO registration and swap-group ownership.

use super::{
    check, owner_lock, require_owner, surface::ModesetFd, File, Request, Status, EBADF, EINVAL,
    EOPNOTSUPP, FRESH, RESERVING, SWAP_GROUP_GRANT,
};
use core::sync::atomic::Ordering;

unsafe extern "C" {
    fn nv_rs_nvkms_validate_register_deferred_request_fifo(
        address: u64,
        size: u32,
        device: u32,
        surface: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_unregister_deferred_request_fifo(
        address: u64,
        size: u32,
        device: u32,
        fifo: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_free_swap_group(
        address: u64,
        size: u32,
        device: u32,
        group: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_set_swap_group_clip_list(
        address: u64,
        size: u32,
        device: u32,
        group: u32,
        count: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_grant_swap_group(
        address: u64,
        size: u32,
        device: u32,
        group: u32,
        fd: i32,
    ) -> i32;
    fn nv_rs_nvkms_validate_acquire_swap_group(
        address: u64,
        size: u32,
        device: u32,
        fd: i32,
    ) -> i32;
    fn nv_rs_nvkms_validate_release_swap_group(
        address: u64,
        size: u32,
        device: u32,
        group: u32,
    ) -> i32;

    fn nv_rs_nvkms_surface_exists(file: u64, device: u32, surface: u32) -> u8;
    fn nv_rs_nvkms_fifo_register(file: u64, device: u32, surface: u32, out_fifo: *mut u32) -> i32;
    fn nv_rs_nvkms_fifo_unregister(file: u64, device: u32, fifo: u32) -> i32;
    fn nv_rs_nvkms_sg_alloc(
        file: u64,
        device: u32,
        gpu: u32,
        masks: *const u32,
        displays: u32,
        heads: u32,
        out_group: *mut u32,
    ) -> i32;
    fn nv_rs_nvkms_sg_free(file: u64, device: u32, group: u32) -> i32;
    fn nv_rs_nvkms_sg_grant(file: u64, device: u32, group: u32, grant: u64) -> i32;
    fn nv_rs_nvkms_sg_grant_rm_dev(grant: u64, out_gpu: *mut u32) -> i32;
    fn nv_rs_nvkms_sg_acquire(
        file: u64,
        device: u32,
        gpu: u32,
        grant: u64,
        out_group: *mut u32,
        out_token: *mut u64,
    ) -> i32;
    fn nv_rs_nvkms_sg_commit(grant: u64, token: u64);
    fn nv_rs_nvkms_sg_rollback(grant: u64, file: u64, device: u32, group: u32, token: u64);
    fn nv_rs_nvkms_sg_release(file: u64, device: u32, group: u32) -> i32;
}

fn register_fifo(file: &File, request: &Request) -> Status {
    request.exact(12)?;
    let [device, surface] = request.read::<[u32; 2]>()?;
    check(unsafe {
        nv_rs_nvkms_validate_register_deferred_request_fifo(
            request.address,
            request.size,
            device,
            surface,
        )
    })?;
    let fifo = {
        let _owner = owner_lock();
        file.with_state(|state| {
            state.device(device).ok_or(EINVAL)?;
            if unsafe { nv_rs_nvkms_surface_exists(file.id(), device, surface) } == 0 {
                return Err(EINVAL);
            }
            let mut fifo = 0;
            check(unsafe { nv_rs_nvkms_fifo_register(file.id(), device, surface, &mut fifo) })?;
            Ok(fifo)
        })?
    };
    let result = request.write(8, &fifo);
    if result.is_err() {
        let _owner = owner_lock();
        unsafe { nv_rs_nvkms_fifo_unregister(file.id(), device, fifo) };
    }
    result
}

fn unregister_fifo(file: &File, request: &Request) -> Status {
    request.exact(12)?;
    let [device, fifo] = request.read::<[u32; 2]>()?;
    check(unsafe {
        nv_rs_nvkms_validate_unregister_deferred_request_fifo(
            request.address,
            request.size,
            device,
            fifo,
        )
    })?;
    {
        let _owner = owner_lock();
        file.with_state(|state| {
            state.device(device).ok_or(EINVAL)?;
            check(unsafe { nv_rs_nvkms_fifo_unregister(file.id(), device, fifo) })
        })?;
    }
    request.write(8, &0_u32)
}

fn allocate(file: &File, request: &Request, abi: super::wire::Abi) -> Status {
    let [handle, masks @ ..] = if abi.since_615() {
        request.exact(12)?;
        let mut words = [0; 9];
        words[..2].copy_from_slice(&request.read::<[u32; 2]>()?);
        words
    } else {
        request.exact(40)?;
        request.read::<[u32; 9]>()?
    };
    let group = {
        let _owner = owner_lock();
        file.with_state(|state| {
            let device = state.device(handle).ok_or(EINVAL)?;
            let displays = u32::from(!device.display.is_null());
            if displays == 0 {
                super::wire::protocol::validate_alloc_swap_group(
                    request.address, request.size, abi.since_615(), &masks,
                )?;
            }
            require_owner(state, file, handle)?;
            let mut group = 0;
            check(unsafe {
                nv_rs_nvkms_sg_alloc(
                    file.id(),
                    handle,
                    device.gpu,
                    masks.as_ptr(),
                    displays,
                    device.heads,
                    &mut group,
                )
            })?;
            Ok::<_, i32>(group)
        })?
    };
    let result = request.write(request.size as usize - 4, &group);
    if result.is_err() {
        let _owner = owner_lock();
        unsafe { nv_rs_nvkms_sg_free(file.id(), handle, group) };
    }
    result
}

fn free(file: &File, request: &Request) -> Status {
    request.exact(12)?;
    let [device, group] = request.read::<[u32; 2]>()?;
    check(unsafe {
        nv_rs_nvkms_validate_free_swap_group(request.address, request.size, device, group)
    })?;
    {
        let _owner = owner_lock();
        file.with_state(|state| {
            require_owner(state, file, device)?;
            check(unsafe { nv_rs_nvkms_sg_free(file.id(), device, group) })
        })?;
    }
    request.write(8, &0_u32)
}

fn membership(request: &Request, size: u32) -> Status {
    request.exact(size)?;
    let count = request.read::<u32>()?;
    if !(1..=64).contains(&count) {
        return Err(EINVAL);
    }
    // Multi-member synchronization requires a deferred FIFO consumer.
    Err(EOPNOTSUPP)
}

fn clip_list(file: &File, request: &Request) -> Status {
    request.exact(32)?;
    let [device, group, count] = request.read::<[u32; 3]>()?;
    check(unsafe {
        nv_rs_nvkms_validate_set_swap_group_clip_list(
            request.address,
            request.size,
            device,
            group,
            count,
        )
    })?;
    let _owner = owner_lock();
    file.with_state(|state| require_owner(state, file, device))?;
    Err(EOPNOTSUPP)
}

fn grant(file: &File, request: &Request) -> Status {
    request.exact(16)?;
    let [device, group, fd] = request.read::<[u32; 3]>()?;
    let fd = fd as i32;
    check(unsafe {
        nv_rs_nvkms_validate_grant_swap_group(request.address, request.size, device, group, fd)
    })?;
    let recipient_fd = ModesetFd::get(fd)?;
    let recipient = recipient_fd.data();
    recipient
        .role
        .compare_exchange(FRESH, RESERVING, Ordering::AcqRel, Ordering::Acquire)
        .map_err(|_| EINVAL)?;

    // A failed reply restores the fresh descriptor before a grant is published.
    let result = request.write(12, &0_u32).and_then(|()| {
        let _owner = owner_lock();
        file.with_state(|state| {
            state.device(device).ok_or(EINVAL)?;
            check(unsafe { nv_rs_nvkms_sg_grant(file.id(), device, group, recipient.id()) })
        })
    });
    recipient.role.store(
        if result.is_ok() {
            SWAP_GROUP_GRANT
        } else {
            FRESH
        },
        Ordering::Release,
    );
    result
}

fn acquire(file: &File, request: &Request) -> Status {
    request.exact(12)?;
    let fd = request.read::<i32>()?;
    if fd < 0 {
        return Err(EBADF);
    }
    let grant_fd = ModesetFd::get(fd)?;
    let grant = grant_fd.data();
    if grant.role.load(Ordering::Acquire) != SWAP_GROUP_GRANT {
        return Err(EINVAL);
    }
    let mut token = 0;
    let (device, group) = {
        let _owner = owner_lock();
        let mut gpu = 0;
        check(unsafe { nv_rs_nvkms_sg_grant_rm_dev(grant.id(), &mut gpu) })?;
        file.with_state(|state| {
            let device = state
                .devices
                .iter()
                .find(|device| device.handle != 0 && device.gpu == gpu)
                .ok_or(EINVAL)?
                .handle;
            check(unsafe {
                nv_rs_nvkms_validate_acquire_swap_group(request.address, request.size, device, fd)
            })?;
            let mut group = 0;
            check(unsafe {
                nv_rs_nvkms_sg_acquire(file.id(), device, gpu, grant.id(), &mut group, &mut token)
            })?;
            Ok::<_, i32>((device, group))
        })?
    };

    // Keep the descriptor reference until the one-shot grant commits or rolls back.
    let result = request.write(4, &[device, group]);
    let _owner = owner_lock();
    unsafe {
        if result.is_ok() {
            nv_rs_nvkms_sg_commit(grant.id(), token);
        } else {
            nv_rs_nvkms_sg_rollback(grant.id(), file.id(), device, group, token);
        }
    }
    result
}

fn release(file: &File, request: &Request) -> Status {
    request.exact(12)?;
    let [device, group] = request.read::<[u32; 2]>()?;
    check(unsafe {
        nv_rs_nvkms_validate_release_swap_group(request.address, request.size, device, group)
    })?;
    {
        let _owner = owner_lock();
        file.with_state(|state| {
            state.device(device).ok_or(EINVAL)?;
            check(unsafe { nv_rs_nvkms_sg_release(file.id(), device, group) })
        })?;
    }
    request.write(8, &0_u32)
}

pub(super) fn ioctl(file: &File, request: &Request, abi: super::wire::Abi) -> Status {
    match request.command {
        44 => register_fifo(file, request),
        45 => unregister_fifo(file, request),
        46 => allocate(file, request, abi),
        47 => free(file, request),
        48 => membership(request, 2568),
        49 => membership(request, 1032),
        50 => clip_list(file, request),
        51 => grant(file, request),
        52 => acquire(file, request),
        53 => release(file, request),
        _ => Err(EINVAL),
    }
}
