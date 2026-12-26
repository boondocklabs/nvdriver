/* SPDX-License-Identifier: MIT */

/* Reference layout for the userspace ABI verifier. */

#define DRM_NVIDIA_GET_CRTC_CRC32                   0x00
#define DRM_NVIDIA_GEM_IMPORT_NVKMS_MEMORY          0x01
#define DRM_NVIDIA_GEM_IMPORT_USERSPACE_MEMORY      0x02
#define DRM_NVIDIA_GET_DEV_INFO                     0x03
#define DRM_NVIDIA_FENCE_SUPPORTED                  0x04
#define DRM_NVIDIA_PRIME_FENCE_CONTEXT_CREATE       0x05
#define DRM_NVIDIA_GEM_PRIME_FENCE_ATTACH           0x06
#define DRM_NVIDIA_GET_CLIENT_CAPABILITY            0x08
#define DRM_NVIDIA_GEM_EXPORT_NVKMS_MEMORY          0x09
#define DRM_NVIDIA_GEM_MAP_OFFSET                   0x0a
#define DRM_NVIDIA_GEM_ALLOC_NVKMS_MEMORY           0x0b
#define DRM_NVIDIA_GET_CRTC_CRC32_V2                0x0c
#define DRM_NVIDIA_GEM_EXPORT_DMABUF_MEMORY         0x0d
#define DRM_NVIDIA_GEM_IDENTIFY_OBJECT              0x0e
#define DRM_NVIDIA_DMABUF_SUPPORTED                 0x0f
#define DRM_NVIDIA_GET_DPY_ID_FOR_CONNECTOR_ID      0x10
#define DRM_NVIDIA_GET_CONNECTOR_ID_FOR_DPY_ID      0x11
#define DRM_NVIDIA_GRANT_PERMISSIONS                0x12
#define DRM_NVIDIA_REVOKE_PERMISSIONS               0x13
#define DRM_NVIDIA_SEMSURF_FENCE_CTX_CREATE         0x14
#define DRM_NVIDIA_SEMSURF_FENCE_CREATE             0x15
#define DRM_NVIDIA_SEMSURF_FENCE_WAIT               0x16
#define DRM_NVIDIA_SEMSURF_FENCE_ATTACH             0x17
#define DRM_NVIDIA_GET_DRM_FILE_UNIQUE_ID           0x18

#define NV_GEM_ALLOC_NO_SCANOUT                     (1U << 0)

struct drm_nvidia_gem_import_nvkms_memory_params {
	u64 mem_size;
	u64 nvkms_params_ptr;
	u64 nvkms_params_size;
	u32 handle;
	u32 __pad;
};

struct drm_nvidia_gem_import_userspace_memory_params {
	u64 size;
	u64 address;
	u32 handle;
};

struct drm_nvidia_get_dev_info_params {
	u32 gpu_id;
	u32 mig_device;
	u32 primary_index;
	u32 supports_alloc;
	u32 generic_page_kind;
	u32 page_kind_generation;
	u32 sector_layout;
	u32 supports_sync_fd;
	u32 supports_semsurf;
};

struct drm_nvidia_prime_fence_context_create_params {
	u32 handle;
	u32 index;
	u64 size;
	u64 import_mem_nvkms_params_ptr;
	u64 import_mem_nvkms_params_size;
	u64 event_nvkms_params_ptr;
	u64 event_nvkms_params_size;
};

struct drm_nvidia_gem_prime_fence_attach_params {
	u32 handle;
	u32 fence_context_handle;
	u32 sem_thresh;
	u32 __pad;
};

struct drm_nvidia_get_client_capability_params {
	u64 capability;
	u64 value;
};

struct drm_nvidia_crtc_crc32 {
	u32 value;
	u8  supported;
	u8  __pad0;
	u16 __pad1;
};

struct drm_nvidia_crtc_crc32_v2_out {
	struct drm_nvidia_crtc_crc32 compositorCrc32;
	struct drm_nvidia_crtc_crc32 rasterGeneratorCrc32;
	struct drm_nvidia_crtc_crc32 outputCrc32;
};

struct drm_nvidia_get_crtc_crc32_v2_params {
	u32 crtc_id;
	struct drm_nvidia_crtc_crc32_v2_out crc32;
};

struct drm_nvidia_get_crtc_crc32_params {
	u32 crtc_id;
	u32 crc32;
};

struct drm_nvidia_gem_export_nvkms_memory_params {
	u32 handle;
	u32 __pad;
	u64 nvkms_params_ptr;
	u64 nvkms_params_size;
};

struct drm_nvidia_gem_map_offset_params {
	u32 handle;
	u32 __pad;
	u64 offset;
};

struct drm_nvidia_gem_alloc_nvkms_memory_params {
	u32 handle;
	u8  block_linear;
	u8  compressible;
	u16 __pad0;
	u64 memory_size;
	u32 flags;
	u32 __pad1;
};

struct drm_nvidia_gem_export_dmabuf_memory_params {
	u32 handle;
	u32 __pad;
	u64 nvkms_params_ptr;
	u64 nvkms_params_size;
};

enum drm_nvidia_gem_object_type {
	NV_GEM_OBJECT_NVKMS      = 0,
	NV_GEM_OBJECT_DMABUF     = 1,
	NV_GEM_OBJECT_USERMEMORY = 2,
	NV_GEM_OBJECT_UNKNOWN    = 0x7fffffff,
};

struct drm_nvidia_gem_identify_object_params {
	u32 handle;
	u32 object_type;
};

struct drm_nvidia_get_dpy_id_for_connector_id_params {
	u32 connectorId;
	u32 dpyId;
};

struct drm_nvidia_get_connector_id_for_dpy_id_params {
	u32 dpyId;
	u32 connectorId;
};

struct drm_nvidia_grant_permissions_params {
	s32 fd;
	u32 dpyId;
	u32 type;
};

struct drm_nvidia_revoke_permissions_params {
	u32 dpyId;
	u32 type;
};

struct drm_nvidia_semsurf_fence_ctx_create_params {
	u64 index;
	u64 nvkms_params_ptr;
	u64 nvkms_params_size;
	u32 handle;
	u32 __pad;
};

struct drm_nvidia_semsurf_fence_create_params {
	u32 fence_context_handle;
	u32 timeout_value_ms;
	u64 wait_value;
	s32 fd;
	u32 __pad;
};

struct drm_nvidia_semsurf_fence_wait_params {
	u32 fence_context_handle;
	s32 fd;
	u64 pre_wait_value;
	u64 post_wait_value;
};

struct drm_nvidia_semsurf_fence_attach_params {
	u32 handle;
	u32 fence_context_handle;
	u32 timeout_value_ms;
	u32 shared;
	u64 wait_value;
};

struct drm_nvidia_get_drm_file_unique_id_params {
	u64 id;
};

#define DRM_IOCTL_NVIDIA_GET_CRTC_CRC32 \
	DRM_IOWR(DRM_COMMAND_BASE + DRM_NVIDIA_GET_CRTC_CRC32, \
		 struct drm_nvidia_get_crtc_crc32_params)
#define DRM_IOCTL_NVIDIA_GEM_IMPORT_NVKMS_MEMORY \
	DRM_IOWR(DRM_COMMAND_BASE + DRM_NVIDIA_GEM_IMPORT_NVKMS_MEMORY, \
		 struct drm_nvidia_gem_import_nvkms_memory_params)
#define DRM_IOCTL_NVIDIA_GEM_IMPORT_USERSPACE_MEMORY \
	DRM_IOWR(DRM_COMMAND_BASE + DRM_NVIDIA_GEM_IMPORT_USERSPACE_MEMORY, \
		 struct drm_nvidia_gem_import_userspace_memory_params)
#define DRM_IOCTL_NVIDIA_GET_DEV_INFO \
	DRM_IOWR(DRM_COMMAND_BASE + DRM_NVIDIA_GET_DEV_INFO, \
		 struct drm_nvidia_get_dev_info_params)
#define DRM_IOCTL_NVIDIA_FENCE_SUPPORTED \
	DRM_IO(DRM_COMMAND_BASE + DRM_NVIDIA_FENCE_SUPPORTED)
#define DRM_IOCTL_NVIDIA_PRIME_FENCE_CONTEXT_CREATE \
	DRM_IOWR(DRM_COMMAND_BASE + DRM_NVIDIA_PRIME_FENCE_CONTEXT_CREATE, \
		 struct drm_nvidia_prime_fence_context_create_params)
#define DRM_IOCTL_NVIDIA_GEM_PRIME_FENCE_ATTACH \
	DRM_IOW(DRM_COMMAND_BASE + DRM_NVIDIA_GEM_PRIME_FENCE_ATTACH, \
		struct drm_nvidia_gem_prime_fence_attach_params)
#define DRM_IOCTL_NVIDIA_GET_CLIENT_CAPABILITY \
	DRM_IOWR(DRM_COMMAND_BASE + DRM_NVIDIA_GET_CLIENT_CAPABILITY, \
		 struct drm_nvidia_get_client_capability_params)
#define DRM_IOCTL_NVIDIA_GEM_EXPORT_NVKMS_MEMORY \
	DRM_IOWR(DRM_COMMAND_BASE + DRM_NVIDIA_GEM_EXPORT_NVKMS_MEMORY, \
		 struct drm_nvidia_gem_export_nvkms_memory_params)
#define DRM_IOCTL_NVIDIA_GEM_MAP_OFFSET \
	DRM_IOWR(DRM_COMMAND_BASE + DRM_NVIDIA_GEM_MAP_OFFSET, \
		 struct drm_nvidia_gem_map_offset_params)
#define DRM_IOCTL_NVIDIA_GEM_ALLOC_NVKMS_MEMORY \
	DRM_IOWR(DRM_COMMAND_BASE + DRM_NVIDIA_GEM_ALLOC_NVKMS_MEMORY, \
		 struct drm_nvidia_gem_alloc_nvkms_memory_params)
#define DRM_IOCTL_NVIDIA_GET_CRTC_CRC32_V2 \
	DRM_IOWR(DRM_COMMAND_BASE + DRM_NVIDIA_GET_CRTC_CRC32_V2, \
		 struct drm_nvidia_get_crtc_crc32_v2_params)
#define DRM_IOCTL_NVIDIA_GEM_EXPORT_DMABUF_MEMORY \
	DRM_IOWR(DRM_COMMAND_BASE + DRM_NVIDIA_GEM_EXPORT_DMABUF_MEMORY, \
		 struct drm_nvidia_gem_export_dmabuf_memory_params)
#define DRM_IOCTL_NVIDIA_GEM_IDENTIFY_OBJECT \
	DRM_IOWR(DRM_COMMAND_BASE + DRM_NVIDIA_GEM_IDENTIFY_OBJECT, \
		 struct drm_nvidia_gem_identify_object_params)
#define DRM_IOCTL_NVIDIA_DMABUF_SUPPORTED \
	DRM_IO(DRM_COMMAND_BASE + DRM_NVIDIA_DMABUF_SUPPORTED)
#define DRM_IOCTL_NVIDIA_GET_DPY_ID_FOR_CONNECTOR_ID \
	DRM_IOWR(DRM_COMMAND_BASE + DRM_NVIDIA_GET_DPY_ID_FOR_CONNECTOR_ID, \
		 struct drm_nvidia_get_dpy_id_for_connector_id_params)
#define DRM_IOCTL_NVIDIA_GET_CONNECTOR_ID_FOR_DPY_ID \
	DRM_IOWR(DRM_COMMAND_BASE + DRM_NVIDIA_GET_CONNECTOR_ID_FOR_DPY_ID, \
		 struct drm_nvidia_get_connector_id_for_dpy_id_params)
#define DRM_IOCTL_NVIDIA_GRANT_PERMISSIONS \
	DRM_IOWR(DRM_COMMAND_BASE + DRM_NVIDIA_GRANT_PERMISSIONS, \
		 struct drm_nvidia_grant_permissions_params)
#define DRM_IOCTL_NVIDIA_REVOKE_PERMISSIONS \
	DRM_IOWR(DRM_COMMAND_BASE + DRM_NVIDIA_REVOKE_PERMISSIONS, \
		 struct drm_nvidia_revoke_permissions_params)
#define DRM_IOCTL_NVIDIA_SEMSURF_FENCE_CTX_CREATE \
	DRM_IOWR(DRM_COMMAND_BASE + DRM_NVIDIA_SEMSURF_FENCE_CTX_CREATE, \
		 struct drm_nvidia_semsurf_fence_ctx_create_params)
#define DRM_IOCTL_NVIDIA_SEMSURF_FENCE_CREATE \
	DRM_IOWR(DRM_COMMAND_BASE + DRM_NVIDIA_SEMSURF_FENCE_CREATE, \
		 struct drm_nvidia_semsurf_fence_create_params)
#define DRM_IOCTL_NVIDIA_SEMSURF_FENCE_WAIT \
	DRM_IOW(DRM_COMMAND_BASE + DRM_NVIDIA_SEMSURF_FENCE_WAIT, \
		struct drm_nvidia_semsurf_fence_wait_params)
#define DRM_IOCTL_NVIDIA_SEMSURF_FENCE_ATTACH \
	DRM_IOW(DRM_COMMAND_BASE + DRM_NVIDIA_SEMSURF_FENCE_ATTACH, \
		struct drm_nvidia_semsurf_fence_attach_params)
#define DRM_IOCTL_NVIDIA_GET_DRM_FILE_UNIQUE_ID \
	DRM_IOWR(DRM_COMMAND_BASE + DRM_NVIDIA_GET_DRM_FILE_UNIQUE_ID, \
		 struct drm_nvidia_get_drm_file_unique_id_params)

/* 620 explicit synchronization userspace layouts. */
#define DRM_NVIDIA_SEMSURF_EXPORT_TO_SYNCOBJ_POINT 0x1d
#define DRM_NVIDIA_SYNCOBJ_GET_SYNCFD 0x1e
struct drm_nvidia_semsurf_export_to_syncobj_point_params {
    __u32 fence_context_handle;
    __u32 syncobj_handle;
    __u64 wait_value;
    __u64 syncobj_point;
};
struct drm_nvidia_syncobj_get_syncfd_params {
    __u32 syncobj_handle;
    __s32 fd;
    __u64 syncobj_point;
};
#define DRM_IOCTL_NVIDIA_SEMSURF_EXPORT_TO_SYNCOBJ_POINT \
    DRM_IOW(DRM_COMMAND_BASE + DRM_NVIDIA_SEMSURF_EXPORT_TO_SYNCOBJ_POINT, \
            struct drm_nvidia_semsurf_export_to_syncobj_point_params)
#define DRM_IOCTL_NVIDIA_SYNCOBJ_GET_SYNCFD \
    DRM_IOWR(DRM_COMMAND_BASE + DRM_NVIDIA_SYNCOBJ_GET_SYNCFD, \
             struct drm_nvidia_syncobj_get_syncfd_params)
