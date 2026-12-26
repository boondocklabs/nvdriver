// SPDX-License-Identifier: MIT

//! Standalone NVKMS permission grants and their userspace replies.

use super::*;

const FLIPPING: u32 = 1;
const MODESET: u32 = 2;
const SUB_OWNER: u32 = 3;

unsafe extern "C" {
    fn nv_rs_nvkms_validate_grant_permissions(
        address: u64,
        size: u32,
        device: u32,
        fd: i32,
        kind: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_acquire_permissions(
        address: u64,
        size: u32,
        device: u32,
        fd: i32,
    ) -> i32;
    fn nv_rs_nvkms_validate_revoke_permissions(
        address: u64,
        size: u32,
        device: u32,
        mask: u32,
    ) -> i32;
    fn nv_rs_nvkms_perm_grant(
        issuer: u64,
        device: u32,
        gpu: u32,
        grant: u64,
        kind: u32,
        payload: *const u8,
    ) -> i32;
    fn nv_rs_nvkms_perm_grant_rm_dev(grant: u64, gpu: *mut u32) -> i32;
    fn nv_rs_nvkms_perm_acquire(
        file: u64,
        device: u32,
        gpu: u32,
        grant: u64,
        kind: *mut u32,
        payload: *mut u8,
        token: *mut u64,
    ) -> i32;
    fn nv_rs_nvkms_perm_commit(grant: u64, token: u64);
    fn nv_rs_nvkms_perm_rollback(file: u64, device: u32, grant: u64, token: u64);
    fn nv_rs_nvkms_perm_revoke_expl(issuer: u64, gpu: u32, kind: u32, payload: *const u8) -> i32;
    fn nv_rs_nvkms_perm_revoke(issuer: u64, gpu: u32, mask: u32, displays: u32) -> i32;
    fn nv_rs_nvkms_perm_has(file: u64, gpu: u32, kind: u32) -> u8;
}

// Called under the ownership mutex and the issuing file's state lock.
fn granting_device(state: &State, file: &File, handle: u32, kind: u32) -> Status<Device> {
    let device = state.device(handle).ok_or(EINVAL)?;
    let id = file.id();
    let owns = unsafe { nv_rs_nvkms_ownership_is_owner(device.gpu, id, handle) } != 0;
    let may_delegate =
        kind < SUB_OWNER && unsafe { nv_rs_nvkms_perm_has(id, device.gpu, SUB_OWNER) } != 0;
    if owns || may_delegate {
        Ok(device)
    } else {
        Err(EPERM)
    }
}

pub(super) fn require_modeset(file: &File, handle: u32) -> Status {
    require_display_permission(file, handle, false)
}

pub(super) fn require_flip(file: &File, handle: u32) -> Status {
    require_display_permission(file, handle, true)
}

fn require_display_permission(file: &File, handle: u32, allow_flipping: bool) -> Status {
    let _owner = owner_lock();
    file.with_state(|state| {
        let device = state.device(handle).ok_or(EINVAL)?;
        check_display_permission(file, device, allow_flipping)
    })
}

// Caller holds the ownership and file locks through the hardware operation.
pub(super) fn check_display_permission(file: &File, device: Device, allow_flipping: bool) -> Status {
    let id = file.id();
    let allowed = unsafe {
        nv_rs_nvkms_ownership_is_owner(device.gpu, id, device.handle) != 0
            || nv_rs_nvkms_perm_has(id, device.gpu, MODESET) != 0
            || nv_rs_nvkms_perm_has(id, device.gpu, SUB_OWNER) != 0
            || (allow_flipping && nv_rs_nvkms_perm_has(id, device.gpu, FLIPPING) != 0)
    };
    if allowed {
        Ok(())
    } else {
        Err(EPERM)
    }
}

pub(super) fn grant(file: &File, request: &Request) -> Status {
    request.exact(144)?;
    let [fd, handle, kind, payload @ ..] = request.read::<[u32; 35]>()?;
    let fd = fd as i32;
    check(unsafe {
        nv_rs_nvkms_validate_grant_permissions(request.address, request.size, handle, fd, kind)
    })?;
    let recipient = surface::ModesetFd::get(fd)?;
    let target = recipient.data();
    {
        let _owner = owner_lock();
        file.with_state(|state| granting_device(state, file, handle, kind))?;
        target
            .role
            .compare_exchange(FRESH, RESERVING, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| EINVAL)?;
    }

    // Copy the reply before publishing the grant. Recheck the issuer after the
    // copy because ownership, delegated rights or the device may have changed.
    let result = request.write(140, &0u32).and_then(|()| {
        let _owner = owner_lock();
        file.with_state(|state| {
            let device = granting_device(state, file, handle, kind)?;
            check(unsafe {
                nv_rs_nvkms_perm_grant(
                    file.id(),
                    handle,
                    device.gpu,
                    target.id(),
                    kind,
                    payload.as_ptr().cast(),
                )
            })
        })
    });
    let role = if result.is_ok() {
        PERMISSION_GRANT
    } else {
        FRESH
    };
    target.role.store(role, Ordering::Release);
    result
}

pub(super) fn acquire(file: &File, request: &Request) -> Status {
    request.exact(140)?;
    let fd = request.read::<i32>()?;
    let grant = surface::ModesetFd::get(fd)?;
    let grant = grant.data();
    if grant.role.load(Ordering::Acquire) != PERMISSION_GRANT {
        return Err(EINVAL);
    }
    let mut token = 0;
    let mut reply = [0u32; 34];
    let handle = {
        let _owner = owner_lock();
        let mut gpu = 0;
        check(unsafe { nv_rs_nvkms_perm_grant_rm_dev(grant.id(), &mut gpu) })?;
        file.with_state(|state| {
            let handle = state
                .devices
                .iter()
                .find(|device| device.handle != 0 && device.gpu == gpu)
                .ok_or(EINVAL)?
                .handle;
            check(unsafe {
                nv_rs_nvkms_validate_acquire_permissions(request.address, request.size, handle, fd)
            })?;
            let [device, kind, payload @ ..] = &mut reply;
            *device = handle;
            check(unsafe {
                nv_rs_nvkms_perm_acquire(
                    file.id(),
                    handle,
                    gpu,
                    grant.id(),
                    kind,
                    payload.as_mut_ptr().cast(),
                    &mut token,
                )
            })?;
            Ok::<u32, i32>(handle)
        })?
    };

    let result = request.write(4, &reply);
    let _owner = owner_lock();
    unsafe {
        if result.is_ok() {
            nv_rs_nvkms_perm_commit(grant.id(), token);
        } else {
            nv_rs_nvkms_perm_rollback(file.id(), handle, grant.id(), token);
        }
    }
    result
}

pub(super) fn revoke(file: &File, request: &Request) -> Status {
    request.exact(144)?;
    let [handle, mask, kind, payload @ ..] = request.read::<[u32; 35]>()?;
    check(unsafe {
        nv_rs_nvkms_validate_revoke_permissions(request.address, request.size, handle, mask)
    })?;
    {
        let _owner = owner_lock();
        file.with_state(|state| {
            let gpu = state.device(handle).ok_or(EINVAL)?.gpu;
            let rc = if mask == 0 {
                unsafe {
                    nv_rs_nvkms_perm_revoke_expl(file.id(), gpu, kind, payload.as_ptr().cast())
                }
            } else {
                unsafe { nv_rs_nvkms_perm_revoke(file.id(), gpu, mask, 0) }
            };
            check(rc)
        })?;
    }
    request.write(140, &0u32)
}

#[no_mangle]
extern "C" fn kms_grant_drm_permissions(
    issuer: u64,
    gpu: u32,
    fd: i32,
    display: u32,
    kind: u32,
) -> i32 {
    if issuer == 0 || fd < 0 || !matches!(kind, 2 | SUB_OWNER) {
        return EINVAL;
    }
    let result = (|| {
        let recipient = surface::ModesetFd::get(fd)?;
        let target = recipient.data();
        let _owner = owner_lock();
        target
            .role
            .compare_exchange(FRESH, RESERVING, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| EINVAL)?;
        let mut payload = [0u32; 32];
        payload[0] = if display == 0 { 1 } else { display };
        // The DRM file is the issuer. It has no standalone NVKMS device handle.
        let rc = unsafe {
            nv_rs_nvkms_perm_grant(issuer, 1, gpu, target.id(), kind, payload.as_ptr().cast())
        };
        target.role.store(
            if rc == 0 { PERMISSION_GRANT } else { FRESH },
            Ordering::Release,
        );
        check(rc)
    })();
    result.err().unwrap_or(0)
}

#[no_mangle]
extern "C" fn kms_revoke_drm_permissions(issuer: u64, gpu: u32, display: u32, kind: u32) -> i32 {
    if issuer == 0 || !matches!(kind, 2 | SUB_OWNER) {
        return EINVAL;
    }
    let _owner = owner_lock();
    unsafe { nv_rs_nvkms_perm_revoke(issuer, gpu, 1 << kind, display) }
}

#[no_mangle]
extern "C" fn kms_release_drm_permissions(issuer: u64) {
    let _owner = owner_lock();
    unsafe { nv_rs_nvkms_state_rel_file(issuer) };
}
