// SPDX-License-Identifier: MIT

//! Standalone NVKMS permission grants and their userspace replies.

use super::*;

const FLIPPING: u32 = 1;
const MODESET: u32 = 2;
const SUB_OWNER: u32 = 3;

unsafe extern "Rust" {
    fn nv_rs_nvkms_perm_grant(
        issuer: u64,
        device: u32,
        gpu: u32,
        grant: u64,
        kind: u32,
        payload: &[u8; 128],
        delegated: bool,
    ) -> Result<(), i32>;
    fn nv_rs_nvkms_perm_grant_rm_dev(grant: u64) -> Result<u32, i32>;
    fn nv_rs_nvkms_perm_acquire(
        file: u64,
        device: u32,
        gpu: u32,
        grant: u64,
        payload: &mut [u8; 128],
    ) -> Result<(u32, u64), i32>;
    fn nv_rs_nvkms_perm_commit(grant: u64, token: u64) -> Result<(), i32>;
    fn nv_rs_nvkms_perm_rollback(file: u64, device: u32, grant: u64, token: u64);
    fn nv_rs_nvkms_perm_revoke_expl(
        issuer: u64,
        gpu: u32,
        kind: u32,
        payload: &[u8; 128],
    ) -> Result<(), i32>;
    fn nv_rs_nvkms_perm_revoke(issuer: u64, gpu: u32, mask: u32, displays: u32) -> Result<(), i32>;
    fn nv_rs_nvkms_perm_has(file: u64, gpu: u32, kind: u32) -> bool;
    fn nv_rs_nvkms_perm_has_head(
        file: u64,
        gpu: u32,
        display: u32,
        head: u32,
        dpy: u32,
        layers: u8,
    ) -> bool;
}

fn payload_bytes(words: &[u32; 32]) -> &[u8; 128] {
    // SAFETY: NVKMS payloads consist of exactly 128 initialized native bytes.
    unsafe { &*core::ptr::from_ref(words).cast() }
}

fn drm_payload(display: u32, kind: u32) -> [u32; 32] {
    let mut words = [0; 32];
    let heads = if kind == MODESET { 4 } else { 1 };
    words[..heads].fill(if display == 0 { 1 } else { display });
    words
}

pub(super) fn head_allowed(
    file: &File,
    device: Device,
    display: u32,
    head: u32,
    dpy: u32,
    layers: u8,
) -> bool {
    if display == 0 || head >= device.heads.min(4) {
        return false;
    }
    // SAFETY: The caller holds the owner and file locks.
    unsafe {
        nv_rs_nvkms_ownership_is_owner(device.gpu, file.id(), device.handle)
            || nv_rs_nvkms_perm_has_head(file.id(), device.gpu, display - 1, head, dpy, layers)
    }
}

pub(super) fn check_dpy(file: &File, device: Device, display: u32, dpy: u32) -> Status {
    if dpy != 0
        && (0..device.heads.min(4)).any(|head| head_allowed(file, device, display, head, dpy, 0))
    {
        Ok(())
    } else {
        Err(EPERM)
    }
}

// Called under the ownership mutex and the issuing file's state lock.
fn granting_device(state: &State, file: &File, handle: u32, kind: u32) -> Status<(Device, bool)> {
    let device = state.device(handle).ok_or(EINVAL)?;
    let id = file.id();
    // SAFETY: The caller holds the owner and file locks for both lookups.
    let owns = unsafe { nv_rs_nvkms_ownership_is_owner(device.gpu, id, handle) };
    let may_delegate =
        kind < SUB_OWNER && unsafe { nv_rs_nvkms_perm_has(id, device.gpu, SUB_OWNER) };
    if owns || may_delegate {
        Ok((device, !owns))
    } else {
        Err(EPERM)
    }
}

/// Only the owner or a committed SUB_OWNER may idle channels. This is
/// the same authority required to grant MODESET, including delegation.
pub(super) fn require_sub_owner(state: &State, file: &File, handle: u32) -> Status<Device> {
    granting_device(state, file, handle, MODESET)
        .map(|(device, _)| device)
        .map_err(|_| EPERM)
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
pub(super) fn check_display_permission(
    file: &File,
    device: Device,
    allow_flipping: bool,
) -> Status {
    let id = file.id();
    // SAFETY: Both ownership and grant records are protected by the owner lock.
    let allowed = unsafe {
        nv_rs_nvkms_ownership_is_owner(device.gpu, id, device.handle)
            || nv_rs_nvkms_perm_has(id, device.gpu, MODESET)
            || nv_rs_nvkms_perm_has(id, device.gpu, SUB_OWNER)
            || (allow_flipping && nv_rs_nvkms_perm_has(id, device.gpu, FLIPPING))
    };
    if allowed {
        Ok(())
    } else {
        Err(EPERM)
    }
}

/// 615 keeps the payload of the single supported display. Zero-extend
/// that prefix for the shared permission registry.
fn permission_request(request: &Request, abi: wire::Abi) -> Status<[u32; 35]> {
    if abi.since_615() {
        request.exact(32)?;
        let mut words = [0; 35];
        words[..7].copy_from_slice(&request.read::<[u32; 7]>()?);
        Ok(words)
    } else {
        request.exact(144)?;
        request.read()
    }
}

pub(super) fn grant(file: &File, request: &Request, abi: super::wire::Abi) -> Status {
    let [fd, handle, kind, payload @ ..] = permission_request(request, abi)?;
    let fd = fd as i32;
    wire::protocol::validate_grant_permissions(request.address, request.size, abi.since_615(), handle, fd, kind)?;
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
    let result = request.write(request.size as usize - 4, &0u32).and_then(|()| {
        let _owner = owner_lock();
        file.with_state(|state| {
            let (device, delegated) = granting_device(state, file, handle, kind)?;
            unsafe {
                nv_rs_nvkms_perm_grant(
                    file.id(),
                    handle,
                    device.gpu,
                    target.id(),
                    kind,
                    payload_bytes(&payload),
                    delegated,
                )?;
            }
            target.grant_gpu_id.store(device.gpu_id, Ordering::Relaxed);
            Ok(())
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

pub(super) fn acquire(file: &File, request: &Request, abi: super::wire::Abi) -> Status {
    request.exact(if abi.since_615() { 28 } else { 140 })?;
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
        let gpu = unsafe { nv_rs_nvkms_perm_grant_rm_dev(grant.id()) }?;
        let physical = grant.grant_gpu_id.load(Ordering::Relaxed);
        file.with_state(|state| {
            let handle = state
                .devices
                .iter()
                .find(|device| device.handle != 0 && device.gpu == gpu && device.gpu_id == physical)
                .ok_or(EINVAL)?
                .handle;
            wire::protocol::validate_acquire_permissions(request.address, request.size, abi.since_615(), handle, fd)?;
            let [device, kind, payload @ ..] = &mut reply;
            *device = handle;
            // SAFETY: The reply has exactly 32 payload words and the
            // owner mutex is held until the pending token has been read.
            (*kind, token) = unsafe {
                let bytes = &mut *core::ptr::from_mut(payload).cast::<[u8; 128]>();
                nv_rs_nvkms_perm_acquire(file.id(), handle, gpu, grant.id(), bytes)
            }?;
            Ok::<u32, i32>(handle)
        })?
    };

    let result = if abi.since_615() {
        request.write(4, reply.first_chunk::<6>().ok_or(EINVAL)?)
    } else {
        request.write(4, &reply)
    };
    let _owner = owner_lock();
    unsafe {
        if result.is_ok() {
            nv_rs_nvkms_perm_commit(grant.id(), token)?;
        } else {
            nv_rs_nvkms_perm_rollback(file.id(), handle, grant.id(), token);
        }
    }
    result
}

pub(super) fn revoke(file: &File, request: &Request, abi: super::wire::Abi) -> Status {
    let [handle, mask, kind, payload @ ..] = permission_request(request, abi)?;
    wire::protocol::validate_revoke_permissions(request.address, request.size, abi.since_615(), handle, mask)?;
    {
        let _owner = owner_lock();
        file.with_state(|state| {
            let gpu = state.device(handle).ok_or(EINVAL)?.gpu;
            if mask == 0 {
                unsafe {
                    nv_rs_nvkms_perm_revoke_expl(file.id(), gpu, kind, payload_bytes(&payload))
                }
            } else {
                unsafe { nv_rs_nvkms_perm_revoke(file.id(), gpu, mask, 0) }
            }
        })?;
    }
    request.write(request.size as usize - 4, &0u32)
}

pub(crate) fn kms_grant_drm_permissions(
    issuer: u64,
    gpu: u32,
    gpu_id: u32,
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
        let payload = drm_payload(display, kind);
        // The DRM file is the issuer. It has no standalone NVKMS device handle.
        let rc = unsafe {
            nv_rs_nvkms_perm_grant(
                issuer,
                1,
                gpu,
                target.id(),
                kind,
                payload_bytes(&payload),
                false,
            )
        };
        if rc.is_ok() {
            target.grant_gpu_id.store(gpu_id, Ordering::Relaxed);
        }
        target.role.store(
            if rc.is_ok() { PERMISSION_GRANT } else { FRESH },
            Ordering::Release,
        );
        rc
    })();
    result.err().unwrap_or(0)
}

pub(crate) fn kms_revoke_drm_permissions(issuer: u64, gpu: u32, display: u32, kind: u32) -> i32 {
    if issuer == 0 || !matches!(kind, 2 | SUB_OWNER) {
        return EINVAL;
    }
    let _owner = owner_lock();
    unsafe { nv_rs_nvkms_perm_revoke(issuer, gpu, 1 << kind, display) }
        .err()
        .unwrap_or(0)
}

#[no_mangle]
extern "C" fn kms_release_drm_permissions(issuer: u64) {
    let _owner = owner_lock();
    unsafe { nv_rs_nvkms_state_rel_file(issuer) };
}
