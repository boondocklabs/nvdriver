// SPDX-License-Identifier: MIT

//! NVIDIA DRM private ioctl dispatch, including the userspace ABI sizes.

use core::{ffi::c_void, ptr};
use kernel::bindings as b;

use crate::{atomic, file, gem};

const READ_WRITE: u32 = b::_IOC_READ | b::_IOC_WRITE;
const WRITE: u32 = b::_IOC_WRITE;
const NONE: u32 = b::_IOC_NONE;
const RENDER: u32 = b::drm_ioctl_flags_DRM_RENDER_ALLOW;
const MASTER: u32 = b::drm_ioctl_flags_DRM_MASTER;

#[repr(transparent)]
pub(super) struct Ioctls(pub(super) [b::drm_ioctl_desc; 25]);

// Linux only reads the ioctl descriptors.
unsafe impl Sync for Ioctls {}

const EMPTY: b::drm_ioctl_desc = b::drm_ioctl_desc {
    cmd: 0,
    flags: 0,
    func: None,
    name: ptr::null(),
};

macro_rules! ioctl {
    ($index:expr, $direction:expr, $size:expr, $flags:expr, $name:literal, $handler:path) => {
        b::drm_ioctl_desc {
            cmd: ($direction << b::_IOC_DIRSHIFT)
                | ($size << b::_IOC_SIZESHIFT)
                | ((b'd' as u32) << b::_IOC_TYPESHIFT)
                | ((b::DRM_COMMAND_BASE + $index) << b::_IOC_NRSHIFT),
            flags: $flags,
            func: Some($handler),
            name: $name.as_ptr().cast(),
        }
    };
}

#[allow(improper_ctypes)]
unsafe extern "C" {
    fn nv_rs_ioctl_prime_fence_ctx_create(
        dev: *mut b::drm_device,
        data: *mut c_void,
        file: *mut b::drm_file,
    ) -> i32;
    fn nv_rs_ioctl_gem_prime_fence_attach(
        dev: *mut b::drm_device,
        data: *mut c_void,
        file: *mut b::drm_file,
    ) -> i32;
    fn nv_rs_ioctl_semsurf_fence_ctx_create(
        dev: *mut b::drm_device,
        data: *mut c_void,
        file: *mut b::drm_file,
    ) -> i32;
    fn nv_rs_ioctl_semsurf_fence_create(
        dev: *mut b::drm_device,
        data: *mut c_void,
        file: *mut b::drm_file,
    ) -> i32;
    fn nv_rs_ioctl_semsurf_fence_wait(
        dev: *mut b::drm_device,
        data: *mut c_void,
        file: *mut b::drm_file,
    ) -> i32;
    fn nv_rs_ioctl_semsurf_fence_attach(
        dev: *mut b::drm_device,
        data: *mut c_void,
        file: *mut b::drm_file,
    ) -> i32;
}

#[no_mangle]
pub(super) static nv_rs_drm_ioctls: Ioctls = Ioctls([
    ioctl!(
        0x00,
        READ_WRITE,
        8,
        RENDER,
        c"NVIDIA_GET_CRTC_CRC32",
        atomic::nv_rs_ioctl_get_crtc_crc32
    ),
    ioctl!(
        0x01,
        READ_WRITE,
        32,
        RENDER,
        c"NVIDIA_GEM_IMPORT_NVKMS_MEMORY",
        gem::nv_rs_ioctl_gem_import_nvkms_memory
    ),
    ioctl!(
        0x02,
        READ_WRITE,
        24,
        RENDER,
        c"NVIDIA_GEM_IMPORT_USERSPACE_MEMORY",
        gem::nv_rs_ioctl_gem_import_userspace_memory
    ),
    ioctl!(
        0x03,
        READ_WRITE,
        36,
        RENDER,
        c"NVIDIA_GET_DEV_INFO",
        file::nv_rs_ioctl_get_dev_info
    ),
    ioctl!(
        0x04,
        NONE,
        0,
        RENDER,
        c"NVIDIA_FENCE_SUPPORTED",
        file::nv_rs_ioctl_fence_supported
    ),
    ioctl!(
        0x05,
        READ_WRITE,
        48,
        RENDER,
        c"NVIDIA_PRIME_FENCE_CONTEXT_CREATE",
        nv_rs_ioctl_prime_fence_ctx_create
    ),
    ioctl!(
        0x06,
        WRITE,
        16,
        RENDER,
        c"NVIDIA_GEM_PRIME_FENCE_ATTACH",
        nv_rs_ioctl_gem_prime_fence_attach
    ),
    EMPTY,
    ioctl!(
        0x08,
        READ_WRITE,
        16,
        0,
        c"NVIDIA_GET_CLIENT_CAPABILITY",
        file::nv_rs_ioctl_get_client_capability
    ),
    ioctl!(
        0x09,
        READ_WRITE,
        24,
        RENDER,
        c"NVIDIA_GEM_EXPORT_NVKMS_MEMORY",
        gem::nv_rs_ioctl_gem_export_nvkms_memory
    ),
    ioctl!(
        0x0a,
        READ_WRITE,
        16,
        RENDER,
        c"NVIDIA_GEM_MAP_OFFSET",
        gem::nv_rs_ioctl_gem_map_offset
    ),
    ioctl!(
        0x0b,
        READ_WRITE,
        24,
        RENDER,
        c"NVIDIA_GEM_ALLOC_NVKMS_MEMORY",
        gem::nv_rs_ioctl_gem_alloc_nvkms_memory
    ),
    ioctl!(
        0x0c,
        READ_WRITE,
        28,
        RENDER,
        c"NVIDIA_GET_CRTC_CRC32_V2",
        atomic::nv_rs_ioctl_get_crtc_crc32_v2
    ),
    ioctl!(
        0x0d,
        READ_WRITE,
        24,
        RENDER,
        c"NVIDIA_GEM_EXPORT_DMABUF_MEMORY",
        gem::nv_rs_ioctl_gem_export_dmabuf_memory
    ),
    ioctl!(
        0x0e,
        READ_WRITE,
        8,
        RENDER,
        c"NVIDIA_GEM_IDENTIFY_OBJECT",
        gem::nv_rs_ioctl_gem_identify_object
    ),
    ioctl!(
        0x0f,
        NONE,
        0,
        RENDER,
        c"NVIDIA_DMABUF_SUPPORTED",
        file::nv_rs_ioctl_dmabuf_supported
    ),
    ioctl!(
        0x10,
        READ_WRITE,
        8,
        RENDER,
        c"NVIDIA_GET_DPY_ID_FOR_CONNECTOR_ID",
        atomic::nv_rs_ioctl_get_dpy_for_conn
    ),
    ioctl!(
        0x11,
        READ_WRITE,
        8,
        RENDER,
        c"NVIDIA_GET_CONNECTOR_ID_FOR_DPY_ID",
        atomic::nv_rs_ioctl_get_conn_for_dpy
    ),
    ioctl!(
        0x12,
        READ_WRITE,
        12,
        MASTER,
        c"NVIDIA_GRANT_PERMISSIONS",
        atomic::nv_rs_ioctl_grant_permissions
    ),
    ioctl!(
        0x13,
        READ_WRITE,
        8,
        MASTER,
        c"NVIDIA_REVOKE_PERMISSIONS",
        atomic::nv_rs_ioctl_revoke_permissions
    ),
    ioctl!(
        0x14,
        READ_WRITE,
        32,
        RENDER,
        c"NVIDIA_SEMSURF_FENCE_CTX_CREATE",
        nv_rs_ioctl_semsurf_fence_ctx_create
    ),
    ioctl!(
        0x15,
        READ_WRITE,
        24,
        RENDER,
        c"NVIDIA_SEMSURF_FENCE_CREATE",
        nv_rs_ioctl_semsurf_fence_create
    ),
    ioctl!(
        0x16,
        WRITE,
        24,
        RENDER,
        c"NVIDIA_SEMSURF_FENCE_WAIT",
        nv_rs_ioctl_semsurf_fence_wait
    ),
    ioctl!(
        0x17,
        WRITE,
        24,
        RENDER,
        c"NVIDIA_SEMSURF_FENCE_ATTACH",
        nv_rs_ioctl_semsurf_fence_attach
    ),
    ioctl!(
        0x18,
        READ_WRITE,
        8,
        RENDER,
        c"NVIDIA_GET_DRM_FILE_UNIQUE_ID",
        file::nv_rs_ioctl_get_drm_file_unique_id
    ),
]);
