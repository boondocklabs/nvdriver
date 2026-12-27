// SPDX-License-Identifier: MIT

//! DRM open-file ownership, client capabilities, and the device info ioctls.

use core::{
    ffi::c_void,
    ptr,
    sync::atomic::{AtomicU64, Ordering},
};
use kernel::{
    alloc::{flags::GFP_KERNEL, KBox},
    bindings as b,
};

use crate::{atomic, gem::DeviceAccess, nv_rs_drm_modeset_enabled};

const ENOMEM: i32 = -(b::ENOMEM as i32);
const EINVAL: i32 = -(b::EINVAL as i32);
const ENOENT: i32 = -(b::ENOENT as i32);

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

pub(super) unsafe extern "C" fn nv_rs_drm_open(
    _dev: *mut b::drm_device,
    file: *mut b::drm_file,
) -> i32 {
    match KBox::new(0, GFP_KERNEL) {
        Ok(mut owned) => {
            *owned = NEXT_ID.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
            // Linux calls postclose once after a successful open.
            unsafe { (*file).driver_priv = KBox::into_raw(owned).cast() };
            0
        }
        Err(_) => ENOMEM,
    }
}

pub(super) unsafe extern "C" fn nv_rs_drm_postclose(
    dev: *mut b::drm_device,
    file: *mut b::drm_file,
) {
    unsafe {
        (*atomic::device(dev)).master.release(file);
        let id = (&raw mut (*file).driver_priv)
            .replace(ptr::null_mut())
            .cast::<u64>();
        if !id.is_null() {
            // The private allocation is a unique issuer key until postclose frees it.
            (crate::ops().release_issuer_permissions)(id as u64);
            drop(KBox::from_raw(id));
        }
    }
}

pub(super) unsafe extern "C" fn nv_rs_drm_master_set(
    dev: *mut b::drm_device,
    file: *mut b::drm_file,
    _from_open: bool,
) {
    // SAFETY: The DRM master callback supplies live references to both objects.
    unsafe { (*atomic::device(dev)).master.set(file) };
}

// Drop the master mutex before shutdown, which re-enters the commit path.
pub(super) unsafe extern "C" fn nv_rs_drm_master_drop(
    dev: *mut b::drm_device,
    file: *mut b::drm_file,
) {
    // SAFETY: The managed device remains live through this callback.
    if !unsafe { (*atomic::device(dev)).master.release(file) } {
        return;
    }
    if !nv_rs_drm_modeset_enabled() || crate::nv_rs_drm_fbdev_enabled() {
        return;
    }
    // SAFETY: DRM holds a live device reference for this callback. Unplug
    // shuts the heads down itself if it has already closed the access gate.
    if let Ok(_access) = unsafe { DeviceAccess::enter(dev) } {
        // SAFETY: The access guard keeps KMS live for the shutdown commit.
        unsafe { crate::drm_ext::drm_atomic_helper_shutdown(dev) };
    }
}

#[repr(C)]
struct DeviceInfo {
    gpu_id: u32,
    mig_device: u32,
    primary_index: u32,
    supports_alloc: u32,
    generic_page_kind: u32,
    page_kind_generation: u32,
    sector_layout: u32,
    supports_sync_fd: u32,
    supports_semsurf: u32,
}

pub(super) unsafe extern "C" fn nv_rs_ioctl_get_dev_info(
    dev: *mut b::drm_device,
    data: *mut c_void,
    _file: *mut b::drm_file,
) -> i32 {
    unsafe {
        let Ok(_access) = DeviceAccess::enter(dev) else {
            return -(b::ENODEV as i32);
        };
        let primary = (*dev).primary;
        if primary.is_null() {
            return ENOENT;
        }
        let device = atomic::device(dev);
        let mut value: DeviceInfo = core::mem::zeroed();
        value.gpu_id = (*device).gpu_id;
        value.primary_index = (*primary).index as u32;
        if nv_rs_drm_modeset_enabled() && !(*device).kms.is_null() {
            value.supports_alloc = 1;
            value.generic_page_kind = u32::from((*device).caps.generic_page_kind);
            value.page_kind_generation = u32::from((*device).caps.page_kind_generation);
            value.sector_layout = u32::from((*device).caps.sector_layout);
            value.supports_sync_fd = 1;
            value.supports_semsurf = 1;
        }
        data.cast::<DeviceInfo>().write(value);
        0
    }
}

#[repr(C)]
struct ClientCapability {
    capability: u64,
    value: u64,
}

pub(super) unsafe extern "C" fn nv_rs_ioctl_get_client_capability(
    _dev: *mut b::drm_device,
    data: *mut c_void,
    file: *mut b::drm_file,
) -> i32 {
    unsafe {
        let request = &mut *data.cast::<ClientCapability>();
        let value = match request.capability {
            cap if cap == u64::from(b::DRM_CLIENT_CAP_STEREO_3D) => (*file).stereo_allowed,
            cap if cap == u64::from(b::DRM_CLIENT_CAP_UNIVERSAL_PLANES) => (*file).universal_planes,
            cap if cap == u64::from(b::DRM_CLIENT_CAP_ATOMIC) => (*file).atomic,
            _ => return EINVAL,
        };
        request.value = u64::from(value);
        0
    }
}

pub(super) unsafe extern "C" fn nv_rs_ioctl_get_drm_file_unique_id(
    _dev: *mut b::drm_device,
    data: *mut c_void,
    file: *mut b::drm_file,
) -> i32 {
    unsafe {
        let id = (*file)
            .driver_priv
            .cast::<u64>()
            .as_ref()
            .copied()
            .unwrap_or(0);
        data.cast::<u64>().write(id);
    }
    0
}

unsafe fn modeset_supported(dev: *mut b::drm_device) -> i32 {
    unsafe {
        let _access = match DeviceAccess::enter(dev) {
            Ok(access) => access,
            Err(ret) => return ret,
        };
        let device = atomic::device(dev);
        if nv_rs_drm_modeset_enabled() && !(*device).kms.is_null() {
            0
        } else {
            EINVAL
        }
    }
}

pub(super) unsafe extern "C" fn nv_rs_ioctl_dmabuf_supported(
    dev: *mut b::drm_device,
    _data: *mut c_void,
    _file: *mut b::drm_file,
) -> i32 {
    unsafe { modeset_supported(dev) }
}

pub(super) unsafe extern "C" fn nv_rs_ioctl_fence_supported(
    dev: *mut b::drm_device,
    _data: *mut c_void,
    _file: *mut b::drm_file,
) -> i32 {
    unsafe { modeset_supported(dev) }
}
