// SPDX-License-Identifier: MIT
//! The native 64-bit Linux DRM and sync-file UAPI used by the desktop smoke test.
//! NVIDIA request layouts match the 580.178.04 DRM and NVKMS ABI.

#![allow(non_camel_case_types)]

pub const DRM_CLIENT_CAP_UNIVERSAL_PLANES: u32 = 2;
pub const DRM_CLIENT_CAP_ATOMIC: u32 = 3;
pub const EINVAL: u32 = 22;
pub const ETIMEDOUT: u32 = 110;
pub const POLLIN: u32 = 1;
pub const PROT_READ: u32 = 1;
pub const PROT_WRITE: u32 = 2;
pub const MAP_SHARED: u32 = 1;
pub const MAP_PRIVATE: u32 = 2;
pub const MAP_ANONYMOUS: u32 = 32;
pub const NV_DRM_FORMAT_XRGB8888: u32 = 875713112;
pub type __u16 = core::ffi::c_ushort;
pub type __s32 = core::ffi::c_int;
pub type __u32 = core::ffi::c_uint;
pub type __u64 = core::ffi::c_ulonglong;
pub type __kernel_ulong_t = core::ffi::c_ulong;
pub type __kernel_size_t = __kernel_ulong_t;
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct drm_version {
    pub version_major: core::ffi::c_int,
    pub version_minor: core::ffi::c_int,
    pub version_patchlevel: core::ffi::c_int,
    pub name_len: __kernel_size_t,
    pub name: *mut core::ffi::c_char,
    pub date_len: __kernel_size_t,
    pub date: *mut core::ffi::c_char,
    pub desc_len: __kernel_size_t,
    pub desc: *mut core::ffi::c_char,
}
pub const DRM_VBLANK_RELATIVE: drm_vblank_seq_type = 1;
pub type drm_vblank_seq_type = core::ffi::c_uint;
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct drm_wait_vblank_request {
    pub type_: drm_vblank_seq_type,
    pub sequence: core::ffi::c_uint,
    pub signal: core::ffi::c_ulong,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct drm_wait_vblank_reply {
    pub type_: drm_vblank_seq_type,
    pub sequence: core::ffi::c_uint,
    pub tval_sec: core::ffi::c_long,
    pub tval_usec: core::ffi::c_long,
}
#[repr(C)]
#[derive(Copy, Clone)]
pub union drm_wait_vblank {
    pub request: drm_wait_vblank_request,
    pub reply: drm_wait_vblank_reply,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct drm_gem_close {
    pub handle: __u32,
    pub pad: __u32,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct drm_set_client_cap {
    pub capability: __u64,
    pub value: __u64,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct drm_prime_handle {
    pub handle: __u32,
    pub flags: __u32,
    pub fd: __s32,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct drm_mode_modeinfo {
    pub clock: __u32,
    pub hdisplay: __u16,
    pub hsync_start: __u16,
    pub hsync_end: __u16,
    pub htotal: __u16,
    pub hskew: __u16,
    pub vdisplay: __u16,
    pub vsync_start: __u16,
    pub vsync_end: __u16,
    pub vtotal: __u16,
    pub vscan: __u16,
    pub vrefresh: __u32,
    pub flags: __u32,
    pub type_: __u32,
    pub name: [core::ffi::c_char; 32],
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct drm_mode_card_res {
    pub fb_id_ptr: __u64,
    pub crtc_id_ptr: __u64,
    pub connector_id_ptr: __u64,
    pub encoder_id_ptr: __u64,
    pub count_fbs: __u32,
    pub count_crtcs: __u32,
    pub count_connectors: __u32,
    pub count_encoders: __u32,
    pub min_width: __u32,
    pub max_width: __u32,
    pub min_height: __u32,
    pub max_height: __u32,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct drm_mode_crtc {
    pub set_connectors_ptr: __u64,
    pub count_connectors: __u32,
    pub crtc_id: __u32,
    pub fb_id: __u32,
    pub x: __u32,
    pub y: __u32,
    pub gamma_size: __u32,
    pub mode_valid: __u32,
    pub mode: drm_mode_modeinfo,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct drm_mode_get_connector {
    pub encoders_ptr: __u64,
    pub modes_ptr: __u64,
    pub props_ptr: __u64,
    pub prop_values_ptr: __u64,
    pub count_modes: __u32,
    pub count_props: __u32,
    pub count_encoders: __u32,
    pub encoder_id: __u32,
    pub connector_id: __u32,
    pub connector_type: __u32,
    pub connector_type_id: __u32,
    pub connection: __u32,
    pub mm_width: __u32,
    pub mm_height: __u32,
    pub subpixel: __u32,
    pub pad: __u32,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct drm_mode_get_property {
    pub values_ptr: __u64,
    pub enum_blob_ptr: __u64,
    pub prop_id: __u32,
    pub flags: __u32,
    pub name: [core::ffi::c_char; 32],
    pub count_values: __u32,
    pub count_enum_blobs: __u32,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct drm_mode_get_blob {
    pub blob_id: __u32,
    pub length: __u32,
    pub data: __u64,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct drm_mode_fb_cmd2 {
    pub fb_id: __u32,
    pub width: __u32,
    pub height: __u32,
    pub pixel_format: __u32,
    pub flags: __u32,
    pub handles: [__u32; 4],
    pub pitches: [__u32; 4],
    pub offsets: [__u32; 4],
    pub modifier: [__u64; 4],
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct drm_mode_create_dumb {
    pub height: __u32,
    pub width: __u32,
    pub bpp: __u32,
    pub flags: __u32,
    pub handle: __u32,
    pub pitch: __u32,
    pub size: __u64,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct drm_mode_map_dumb {
    pub handle: __u32,
    pub pad: __u32,
    pub offset: __u64,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct drm_mode_destroy_dumb {
    pub handle: __u32,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct sync_file_info {
    pub name: [core::ffi::c_char; 32],
    pub status: __s32,
    pub flags: __u32,
    pub num_fences: __u32,
    pub pad: __u32,
    pub sync_fence_info: __u64,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct pollfd {
    pub fd: core::ffi::c_int,
    pub events: core::ffi::c_short,
    pub revents: core::ffi::c_short,
}
pub const _SC_PAGESIZE: core::ffi::c_int = 30;
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct drm_nvidia_gem_import_nvkms_memory_params {
    pub mem_size: u64,
    pub nvkms_params_ptr: u64,
    pub nvkms_params_size: u64,
    pub handle: u32,
    pub __pad: u32,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct drm_nvidia_gem_import_userspace_memory_params {
    pub size: u64,
    pub address: u64,
    pub handle: u32,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct drm_nvidia_get_dev_info_params {
    pub gpu_id: u32,
    pub mig_device: u32,
    pub primary_index: u32,
    pub supports_alloc: u32,
    pub generic_page_kind: u32,
    pub page_kind_generation: u32,
    pub sector_layout: u32,
    pub supports_sync_fd: u32,
    pub supports_semsurf: u32,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct drm_nvidia_get_client_capability_params {
    pub capability: u64,
    pub value: u64,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct drm_nvidia_crtc_crc32 {
    pub value: u32,
    pub supported: u8,
    pub __pad0: u8,
    pub __pad1: u16,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct drm_nvidia_crtc_crc32_v2_out {
    pub compositor_crc32: drm_nvidia_crtc_crc32,
    pub raster_generator_crc32: drm_nvidia_crtc_crc32,
    pub output_crc32: drm_nvidia_crtc_crc32,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct drm_nvidia_get_crtc_crc32_v2_params {
    pub crtc_id: u32,
    pub crc32: drm_nvidia_crtc_crc32_v2_out,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct drm_nvidia_get_crtc_crc32_params {
    pub crtc_id: u32,
    pub crc32: u32,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct drm_nvidia_gem_export_nvkms_memory_params {
    pub handle: u32,
    pub __pad: u32,
    pub nvkms_params_ptr: u64,
    pub nvkms_params_size: u64,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct drm_nvidia_gem_map_offset_params {
    pub handle: u32,
    pub __pad: u32,
    pub offset: u64,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct drm_nvidia_gem_alloc_nvkms_memory_params {
    pub handle: u32,
    pub block_linear: u8,
    pub compressible: u8,
    pub __pad0: u16,
    pub memory_size: u64,
    pub flags: u32,
    pub __pad1: u32,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct drm_nvidia_gem_identify_object_params {
    pub handle: u32,
    pub object_type: u32,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct drm_nvidia_get_dpy_id_for_connector_id_params {
    pub connector_id: u32,
    pub dpy_id: u32,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct drm_nvidia_get_connector_id_for_dpy_id_params {
    pub dpy_id: u32,
    pub connector_id: u32,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct drm_nvidia_semsurf_fence_ctx_create_params {
    pub index: u64,
    pub nvkms_params_ptr: u64,
    pub nvkms_params_size: u64,
    pub handle: u32,
    pub __pad: u32,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct drm_nvidia_semsurf_fence_create_params {
    pub fence_context_handle: u32,
    pub timeout_value_ms: u32,
    pub wait_value: u64,
    pub fd: i32,
    pub __pad: u32,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct drm_nvidia_semsurf_fence_wait_params {
    pub fence_context_handle: u32,
    pub fd: i32,
    pub pre_wait_value: u64,
    pub post_wait_value: u64,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct drm_nvidia_semsurf_fence_attach_params {
    pub handle: u32,
    pub fence_context_handle: u32,
    pub timeout_value_ms: u32,
    pub shared: u32,
    pub wait_value: u64,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct drm_nvidia_get_drm_file_unique_id_params {
    pub id: u64,
}
#[repr(C)]
#[derive(Debug, Default, Copy, Clone)]
pub struct nv_rs_nvkms_ioctl_params {
    pub cmd: u32,
    pub size: u32,
    pub address: u64,
}

pub const DRM_IOCTL_GEM_CLOSE: core::ffi::c_ulong = 0x40086409;
pub const DRM_IOCTL_VERSION: core::ffi::c_ulong = 0xc0406400;
pub const DRM_IOCTL_SET_CLIENT_CAP: core::ffi::c_ulong = 0x4010640d;
pub const DRM_IOCTL_NVIDIA_GET_CLIENT_CAPABILITY: core::ffi::c_ulong = 0xc0106448;
pub const DRM_IOCTL_MODE_GETPROPERTY: core::ffi::c_ulong = 0xc04064aa;
pub const DRM_IOCTL_MODE_GETPROPBLOB: core::ffi::c_ulong = 0xc01064ac;
pub const DRM_IOCTL_MODE_GETRESOURCES: core::ffi::c_ulong = 0xc04064a0;
pub const DRM_IOCTL_MODE_GETCONNECTOR: core::ffi::c_ulong = 0xc05064a7;
pub const DRM_IOCTL_MODE_CREATE_DUMB: core::ffi::c_ulong = 0xc02064b2;
pub const DRM_IOCTL_MODE_ADDFB2: core::ffi::c_ulong = 0xc06864b8;
pub const DRM_IOCTL_MODE_SETCRTC: core::ffi::c_ulong = 0xc06864a2;
pub const DRM_IOCTL_WAIT_VBLANK: core::ffi::c_ulong = 0xc018643a;
pub const DRM_IOCTL_MODE_RMFB: core::ffi::c_ulong = 0xc00464af;
pub const DRM_IOCTL_MODE_DESTROY_DUMB: core::ffi::c_ulong = 0xc00464b4;
pub const DRM_IOCTL_MODE_MAP_DUMB: core::ffi::c_ulong = 0xc01064b3;
pub const DRM_IOCTL_NVIDIA_GET_DEV_INFO: core::ffi::c_ulong = 0xc0246443;
pub const DRM_IOCTL_NVIDIA_DMABUF_SUPPORTED: core::ffi::c_ulong = 0x644f;
pub const DRM_IOCTL_NVIDIA_FENCE_SUPPORTED: core::ffi::c_ulong = 0x6444;
pub const SYNC_IOC_FILE_INFO: core::ffi::c_ulong = 0xc0383e04;
pub const DRM_IOCTL_NVIDIA_GEM_ALLOC_NVKMS_MEMORY: core::ffi::c_ulong = 0xc018644b;
pub const DRM_IOCTL_NVIDIA_GEM_MAP_OFFSET: core::ffi::c_ulong = 0xc010644a;
pub const DRM_IOCTL_NVIDIA_GEM_IDENTIFY_OBJECT: core::ffi::c_ulong = 0xc008644e;
pub const DRM_IOCTL_NVIDIA_GEM_EXPORT_NVKMS_MEMORY: core::ffi::c_ulong = 0xc0186449;
pub const DRM_IOCTL_NVIDIA_GEM_IMPORT_NVKMS_MEMORY: core::ffi::c_ulong = 0xc0206441;
pub const DRM_IOCTL_PRIME_HANDLE_TO_FD: core::ffi::c_ulong = 0xc00c642d;
pub const DRM_IOCTL_PRIME_FD_TO_HANDLE: core::ffi::c_ulong = 0xc00c642e;
pub const DRM_IOCTL_NVIDIA_SEMSURF_FENCE_CTX_CREATE: core::ffi::c_ulong = 0xc0206454;
pub const DRM_IOCTL_NVIDIA_SEMSURF_FENCE_CREATE: core::ffi::c_ulong = 0xc0186455;
pub const DRM_IOCTL_NVIDIA_SEMSURF_FENCE_ATTACH: core::ffi::c_ulong = 0x40186457;
pub const DRM_IOCTL_NVIDIA_SEMSURF_FENCE_WAIT: core::ffi::c_ulong = 0x40186456;
pub const DRM_IOCTL_NVIDIA_GEM_IMPORT_USERSPACE_MEMORY: core::ffi::c_ulong = 0xc0186442;
pub const DRM_IOCTL_NVIDIA_GET_DPY_ID_FOR_CONNECTOR_ID: core::ffi::c_ulong = 0xc0086450;
pub const DRM_IOCTL_NVIDIA_GET_CONNECTOR_ID_FOR_DPY_ID: core::ffi::c_ulong = 0xc0086451;
pub const DRM_IOCTL_NVIDIA_GET_CRTC_CRC32: core::ffi::c_ulong = 0xc0086440;
pub const DRM_IOCTL_NVIDIA_GET_CRTC_CRC32_V2: core::ffi::c_ulong = 0xc01c644c;
pub const DRM_IOCTL_NVIDIA_GRANT_PERMISSIONS: core::ffi::c_ulong = 0xc00c6452;
pub const DRM_IOCTL_NVIDIA_REVOKE_PERMISSIONS: core::ffi::c_ulong = 0xc0086453;
pub const DRM_IOCTL_NVIDIA_GET_DRM_FILE_UNIQUE_ID: core::ffi::c_ulong = 0xc0086458;
pub const NVKMS_IOCTL_IOWR: core::ffi::c_ulong = 0xc0106d00;
pub const DRM_CLOEXEC: u32 = 524288;
pub const DRM_RDWR: u32 = 2;

const _: () = {
    assert!(size_of::<drm_version>() == 64 && align_of::<drm_version>() == 8);
    assert!(
        size_of::<drm_wait_vblank_request>() == 16 && align_of::<drm_wait_vblank_request>() == 8
    );
    assert!(size_of::<drm_wait_vblank_reply>() == 24 && align_of::<drm_wait_vblank_reply>() == 8);
    assert!(size_of::<drm_wait_vblank>() == 24 && align_of::<drm_wait_vblank>() == 8);
    assert!(size_of::<drm_gem_close>() == 8 && align_of::<drm_gem_close>() == 4);
    assert!(size_of::<drm_set_client_cap>() == 16 && align_of::<drm_set_client_cap>() == 8);
    assert!(size_of::<drm_prime_handle>() == 12 && align_of::<drm_prime_handle>() == 4);
    assert!(size_of::<drm_mode_modeinfo>() == 68 && align_of::<drm_mode_modeinfo>() == 4);
    assert!(size_of::<drm_mode_card_res>() == 64 && align_of::<drm_mode_card_res>() == 8);
    assert!(size_of::<drm_mode_crtc>() == 104 && align_of::<drm_mode_crtc>() == 8);
    assert!(size_of::<drm_mode_get_connector>() == 80 && align_of::<drm_mode_get_connector>() == 8);
    assert!(size_of::<drm_mode_get_property>() == 64 && align_of::<drm_mode_get_property>() == 8);
    assert!(size_of::<drm_mode_get_blob>() == 16 && align_of::<drm_mode_get_blob>() == 8);
    assert!(size_of::<drm_mode_fb_cmd2>() == 104 && align_of::<drm_mode_fb_cmd2>() == 8);
    assert!(size_of::<drm_mode_create_dumb>() == 32 && align_of::<drm_mode_create_dumb>() == 8);
    assert!(size_of::<drm_mode_map_dumb>() == 16 && align_of::<drm_mode_map_dumb>() == 8);
    assert!(size_of::<drm_mode_destroy_dumb>() == 4 && align_of::<drm_mode_destroy_dumb>() == 4);
    assert!(size_of::<sync_file_info>() == 56 && align_of::<sync_file_info>() == 8);
    assert!(size_of::<pollfd>() == 8 && align_of::<pollfd>() == 4);
    assert!(
        size_of::<drm_nvidia_gem_import_nvkms_memory_params>() == 32
            && align_of::<drm_nvidia_gem_import_nvkms_memory_params>() == 8
    );
    assert!(
        size_of::<drm_nvidia_gem_import_userspace_memory_params>() == 24
            && align_of::<drm_nvidia_gem_import_userspace_memory_params>() == 8
    );
    assert!(
        size_of::<drm_nvidia_get_dev_info_params>() == 36
            && align_of::<drm_nvidia_get_dev_info_params>() == 4
    );
    assert!(
        size_of::<drm_nvidia_get_client_capability_params>() == 16
            && align_of::<drm_nvidia_get_client_capability_params>() == 8
    );
    assert!(size_of::<drm_nvidia_crtc_crc32>() == 8 && align_of::<drm_nvidia_crtc_crc32>() == 4);
    assert!(
        size_of::<drm_nvidia_crtc_crc32_v2_out>() == 24
            && align_of::<drm_nvidia_crtc_crc32_v2_out>() == 4
    );
    assert!(
        size_of::<drm_nvidia_get_crtc_crc32_v2_params>() == 28
            && align_of::<drm_nvidia_get_crtc_crc32_v2_params>() == 4
    );
    assert!(
        size_of::<drm_nvidia_get_crtc_crc32_params>() == 8
            && align_of::<drm_nvidia_get_crtc_crc32_params>() == 4
    );
    assert!(
        size_of::<drm_nvidia_gem_export_nvkms_memory_params>() == 24
            && align_of::<drm_nvidia_gem_export_nvkms_memory_params>() == 8
    );
    assert!(
        size_of::<drm_nvidia_gem_map_offset_params>() == 16
            && align_of::<drm_nvidia_gem_map_offset_params>() == 8
    );
    assert!(
        size_of::<drm_nvidia_gem_alloc_nvkms_memory_params>() == 24
            && align_of::<drm_nvidia_gem_alloc_nvkms_memory_params>() == 8
    );
    assert!(
        size_of::<drm_nvidia_gem_identify_object_params>() == 8
            && align_of::<drm_nvidia_gem_identify_object_params>() == 4
    );
    assert!(
        size_of::<drm_nvidia_get_dpy_id_for_connector_id_params>() == 8
            && align_of::<drm_nvidia_get_dpy_id_for_connector_id_params>() == 4
    );
    assert!(
        size_of::<drm_nvidia_get_connector_id_for_dpy_id_params>() == 8
            && align_of::<drm_nvidia_get_connector_id_for_dpy_id_params>() == 4
    );
    assert!(
        size_of::<drm_nvidia_semsurf_fence_ctx_create_params>() == 32
            && align_of::<drm_nvidia_semsurf_fence_ctx_create_params>() == 8
    );
    assert!(
        size_of::<drm_nvidia_semsurf_fence_create_params>() == 24
            && align_of::<drm_nvidia_semsurf_fence_create_params>() == 8
    );
    assert!(
        size_of::<drm_nvidia_semsurf_fence_wait_params>() == 24
            && align_of::<drm_nvidia_semsurf_fence_wait_params>() == 8
    );
    assert!(
        size_of::<drm_nvidia_semsurf_fence_attach_params>() == 24
            && align_of::<drm_nvidia_semsurf_fence_attach_params>() == 8
    );
    assert!(
        size_of::<drm_nvidia_get_drm_file_unique_id_params>() == 8
            && align_of::<drm_nvidia_get_drm_file_unique_id_params>() == 8
    );
    assert!(
        size_of::<nv_rs_nvkms_ioctl_params>() == 16 && align_of::<nv_rs_nvkms_ioctl_params>() == 8
    );
};
