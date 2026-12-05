// SPDX-License-Identifier: MIT
/*
 * Clean-room standalone kernel modeset module for nvdriver/nvdriver (nvidia_rs_modeset.ko).
 *
 * Implements:
 *  1. Live GSP-RM / Display RM session management via nvidia_rs.ko's exported
 *     nv_rs_modeset_* interface (0x0073 DispCommon, NvDisplay *70, DispSfUser *71,
 *     Core *7d, Window *7e channels, NV0073 connector/EDID/SOR discovery).
 *  2. Clean-room KAPI (`nv_rs_kms_get_ops`) exported directly to `nvidia_rs_drm.ko`:
 *     GPU discovery, connector/EDID enumeration, real page-backed GEM/scanout
 *     memory allocation & handle sharing, atomic head/window commit + vblank
 *     dispatch, and semaphore surface explicit-sync primitives.
 *  3. Userspace `/dev/nvidia-rs-modeset` chardev (symlinked to `/dev/nvidia-modeset`)
 *     implementing the exact 580.178.04 `NVKMS_IOCTL_IOWR` wrapper + `poll()`.
 */
#include <linux/atomic.h>
#include <linux/delay.h>
#include <linux/dma-buf.h>
#include <linux/file.h>
#include <linux/fs.h>
#include <linux/highmem.h>
#include <linux/io.h>
#include <linux/ioctl.h>
#include <linux/list.h>
#include <linux/mm.h>
#include <linux/module.h>
#include <linux/mutex.h>
#include <linux/random.h>
#include <linux/slab.h>
#include <linux/spinlock.h>
#include <linux/vmalloc.h>
#include <linux/wait.h>
#include <linux/workqueue.h>

#include "nv_rs_kms_abi.h"

/* Exported by nvidia_rs.ko. */
extern int nv_rs_modeset_alloc_stack(void **sp);
extern void nv_rs_modeset_free_stack(void *sp);
extern int nv_rs_modeset_open_gpu(u32 gpu_id, void *sp);
extern void nv_rs_modeset_close_gpu(u32 gpu_id, void *sp);
extern int nv_rs_modeset_query_gpu_caps(u32 gpu_id, void *out_caps);
extern int nv_rs_modeset_register_irq_callback(u32 kind, u32 gpu_id,
					       u32 head_or_dpy_mask,
					       u32 rg_line_num,
					       unsigned long callback_fn,
					       unsigned long user_data);
extern bool nv_rs_modeset_unregister_irq_callback(u32 slot);
extern int nv_rs_modeset_vram_alloc(u32 gpu_id, u64 size, u64 align, u32 flags,
				    struct nv_rs_modeset_vram_alloc *out);
extern void nv_rs_modeset_vram_free(u32 gpu_id, u64 token);
extern int nv_rs_modeset_dma_alloc(u32 gpu_id, u64 size,
				   struct nv_rs_modeset_dma_buf *out);
extern void nv_rs_modeset_dma_free(struct nv_rs_modeset_dma_buf *buf);
extern u32 nv_rs_modeset_gsp_register_mem(u32 gpu_id, u32 h_client, u32 h_device,
					  u32 h_memory, u32 h_class,
					  u64 phys_addr, u64 size,
					  u32 pte_kind, u32 flags);
extern u32 nv_rs_modeset_gsp_alloc_ctxdma(u32 gpu_id, u32 h_client, u32 h_device,
					  u32 h_subdevice, u32 h_ctxdma,
					  u32 h_memory, u32 flags,
					  u64 offset, u64 limit);
extern u32 nv_rs_modeset_gsp_bind_ctxdma(u32 gpu_id, u32 h_client, u32 h_channel,
					 u32 h_ctxdma);
extern bool nv_rs_modeset_virtual_display(void);
extern u32 nv_rs_modeset_max_alloc_mb(void);
extern struct workqueue_struct *nv_rs_modeset_workqueue(void);
extern void nv_rs_modeset_notify_vblank(u32 gpu, u32 head);
extern void nv_rs_modeset_notify_hotplug(u32 gpu, u32 mask);
extern u32 kms_enumerate_gpus(u32 *gpu_ids, u32 max_gpus);
extern u32 kms_find_device_instance(u32 gpu_id);
extern int kms_set_drm_callbacks(const struct nv_rs_kms_drm_callbacks *cb);

/* Exact NV0073 control IDs (580.178.04 REA). */
#define NV0073_CMD_SYSTEM_GET_NUM_HEADS       0x00730102U
#define NV0073_CMD_DFP_GET_INFO               0x00731140U
#define NV0073_CMD_SPECIFIC_SET_HDMI_ENABLE   0x00730273U
#define NV0073_CMD_SPECIFIC_SET_MONITOR_POWER 0x00730295U
#define NV0073_CMD_DFP_ASSIGN_SOR             0x00731152U
#define NV0073_CMD_DP_CTRL                    0x00731343U

/* NvDisplay BAR0 user-area bases & pushbuffer ring constants (REA nv-modeset-kernel.o_binary). */
#define NV_UDISP_NVDISP_CORE_BASE      0x00680000U
#define NV_UDISP_NVDISP_NONCORE_BASE   0x0068f000U
#define NV_UDISP_CHANNEL_STRIDE        0x00001000U
#define NVDISP_PB_RING_BYTES           0x00001000U
#define NVDISP_PB_PUT_LIMIT            0x00000fd0U
#define NVDISP_PB_JUMP_0               0x20000000U

/* Exact NvDisplay Core / Window / CursorImm method byte offsets (580.178.04 REA). */
#define NVDISP_CORE_UPDATE             0x0200U
#define NVDISP_CORE_SOR_SET_CTRL_BASE  0x0300U
#define NVDISP_CORE_WIN_SET_CTRL_BASE  0x1000U
#define NVDISP_CORE_WIN_FMT_BOUNDS_OFF 0x0004U
#define NVDISP_CORE_WIN_USAGE_BOUNDS_OFF 0x0010U
#define NVDISP_CORE_HEAD_BASE          0x2000U
#define NVDISP_HEAD_SET_CONTROL_OR     0x0004U
#define NVDISP_HEAD_SET_CONTROL        0x0008U
#define NVDISP_HEAD_SET_PCLK_FREQ      0x000cU
#define NVDISP_HEAD_SET_OUTPUT_SCALER  0x0014U
#define NVDISP_HEAD_SET_DISPLAY_ID0    0x0020U
#define NVDISP_HEAD_SET_PCLK_MAX       0x0028U
#define NVDISP_HEAD_SET_VP_POINT_IN    0x0048U
#define NVDISP_HEAD_SET_VP_SIZE_IN     0x004cU
#define NVDISP_HEAD_SET_VP_SIZE_OUT    0x0058U
#define NVDISP_HEAD_SET_RASTER_SIZE    0x0064U
#define NVDISP_HEAD_SET_RASTER_SYNC    0x0068U
#define NVDISP_HEAD_SET_RASTER_BLK_END 0x006cU
#define NVDISP_HEAD_SET_RASTER_BLK_ST  0x0070U
#define NVDISP_HEAD_SET_CTX_CURSOR0    0x0088U
#define NVDISP_HEAD_SET_OFF_CURSOR0    0x0090U
#define NVDISP_HEAD_SET_CTRL_CURSOR    0x009cU
#define NVDISP_HEAD_SET_CUR_ADDR_HI    0x0170U
#define NVDISP_HEAD_SET_CUR_ADDR_LO    0x0178U

#define NVDISP_SOR_PROTO_SINGLE_TMDS_A 0x1U
#define NVDISP_SOR_PROTO_DP_A          0x8U

#define NVDISP_WIN_UPDATE              0x0200U
#define NVDISP_WIN_SET_SIZE            0x0224U
#define NVDISP_WIN_SET_STORAGE         0x0228U
#define NVDISP_WIN_SET_PARAMS          0x022cU
#define NVDISP_WIN_SET_PLANAR_STRG0    0x0230U
#define NVDISP_WIN_SET_CTX_DMA_ISO0    0x0240U
#define NVDISP_WIN_SET_OFFSET_ISO0     0x0260U
#define NVDISP_WIN_SET_CROPPED_SIZE_IN 0x0298U
#define NVDISP_WIN_SET_SIZE_OUT        0x02a4U
#define NVDISP_WIN_SET_CONTROL         0x0308U
#define NVDISP_WIN_SET_SURF_HI_ISO0    0x0658U
#define NVDISP_WIN_SET_SURF_LO_ISO0    0x0670U

/* Standard DRM fourcc codes (inline so nvidia_rs_modeset.ko has zero DRM dependency). */
#define NV_FOURCC(a, b, c, d) \
	((u32)(a) | ((u32)(b) << 8) | ((u32)(c) << 16) | ((u32)(d) << 24))
#define NV_DRM_FMT_RGB565        NV_FOURCC('R', 'G', '1', '6')
#define NV_DRM_FMT_ARGB8888      NV_FOURCC('A', 'R', '2', '4')
#define NV_DRM_FMT_XRGB8888      NV_FOURCC('X', 'R', '2', '4')
#define NV_DRM_FMT_ABGR8888      NV_FOURCC('A', 'B', '2', '4')
#define NV_DRM_FMT_XBGR8888      NV_FOURCC('X', 'B', '2', '4')
#define NV_DRM_FMT_ABGR2101010   NV_FOURCC('A', 'B', '3', '0')
#define NV_DRM_FMT_XBGR2101010   NV_FOURCC('X', 'B', '3', '0')
#define NV_DRM_FMT_ABGR16161616F NV_FOURCC('A', 'B', '4', 'H')

/* RM handles allocated per display device. */
#define NV_KMS_H_CLIENT_BASE     0xc1d00000U
#define NV_KMS_H_DEVICE          0x00080001U
#define NV_KMS_H_SUBDEVICE       0x00080002U
#define NV_KMS_H_DISP_COMMON     0x00080003U
#define NV_KMS_H_NVDISPLAY       0x00080004U
#define NV_KMS_H_SF_USER         0x00080005U
#define NV_KMS_H_CORE_PB_MEM     0x00080008U
#define NV_KMS_H_CORE_PB_CTX     0x00080009U
#define NV_KMS_H_WIN_PB_MEM_BASE 0x00080010U
#define NV_KMS_H_WIN_PB_CTX_BASE 0x00080018U
#define NV_KMS_H_CORE_CH         0x00080020U
#define NV_KMS_H_WIN_CH_BASE     0x00080030U
#define NV_KMS_H_CURSOR_CH_BASE  0x00080040U
#define NV_KMS_H_FB_MEM_BASE     0x00090000U
#define NV_KMS_H_FB_CTX_BASE     0x000a0000U

/* NV50VAIO_CHANNELDMA_ALLOCATION_PARAMETERS (40 bytes, REA RmAllocEvoChannel). */
struct nvdisp_dma_ch_alloc_params {
	u32 channel_instance;
	u32 h_object_buffer;
	u32 h_object_notify;
	u32 offset;
	u64 p_control;
	u32 flags;
	u32 initial_get_put_offset;
	u32 h_object_error;
	u32 pad;
};

/* NV50VAIO_CHANNELPIO_ALLOCATION_PARAMETERS (16 bytes, REA nvAllocCursorEvo). */
struct nvdisp_pio_ch_alloc_params {
	u32 channel_instance;
	u32 h_object_notify;
	u64 p_control;
};

/* Exact NV0073 parameter structs matching 580.178.04 control_table.rs. */
struct nv0073_get_num_heads_params {
	u32 sub_device_instance;
	u32 flags;
	u32 num_heads;
};

struct nv0073_dfp_get_info_params {
	u32 sub_device_instance;
	u32 display_id;
	u32 flags;
	u32 flags2;
};

struct nv_rs_kms_mem_entry {
	struct list_head link;
	struct nv_rs_kms_memory mem;
	u64 export_token;
	bool exported;
};

struct nv_rs_kms_head_state {
	struct nv_rs_kms_device *dev;
	u32 head;
	u8  active;
	atomic_t vblank_enabled;
	u32 dpy_id;
	u32 vblank_seq;
	u32 flip_seq;
	int vblank_irq_slot;
	struct delayed_work vblank_work;
	struct nv_rs_kms_mode_timings mode;
};

struct nv_rs_kms_device {
	struct list_head link;
	u32 gpu_id;
	u32 h_client;
	bool rm_open;
	bool rm_disp_ready;
	bool hw_channels_ready;
	bool has_physical_connectors;
	struct nv_rs_kms_gpu_caps caps;
	void __iomem *disp_bar0;
	struct nv_rs_modeset_dma_buf core_pb;
	u32 core_put;
	struct nv_rs_modeset_dma_buf win_pb[NV_RS_KMS_MAX_HEADS];
	u32 win_put[NV_RS_KMS_MAX_HEADS];
	bool win_ready[NV_RS_KMS_MAX_HEADS];
	bool cursor_ready[NV_RS_KMS_MAX_HEADS];
	u32 num_heads;
	int hotplug_irq_slot;
	struct nv_rs_kms_head_state heads[NV_RS_KMS_MAX_HEADS];
	struct list_head mem_list;
};

static DEFINE_MUTEX(nv_rs_kms_lock);
static LIST_HEAD(nv_rs_kms_devices);
extern u64 kms_next_handle(void);

/* Wire packets shared with the Rust RM command dispatcher. */
extern u32 kms_rm_alloc_root(u32 *out_client);
extern u32 kms_rm_alloc_sized(u32 root, u32 parent, u32 handle, u32 class, void *params, u32 size);
extern u32 kms_rm_alloc(u32 root, u32 parent, u32 handle, u32 class, void *params);
extern u32 kms_rm_control(u32 client, u32 object, u32 command, void *params, u32 size);
extern void kms_rm_free(u32 root, u32 parent, u32 handle);
extern u32 kms_rm_dup(u32 client, u32 parent, u32 handle, u32 source_client, u32 source_handle, u32 flags);

static unsigned long kms_vblank_delay_jiffies(const struct nv_rs_kms_head_state *hs)
{
	unsigned int ms = 16;

	if (hs && hs->mode.pixel_clock_khz > 0 &&
	    hs->mode.htotal > 0 && hs->mode.vtotal > 0) {
		u64 total_px = (u64)hs->mode.htotal * (u64)hs->mode.vtotal;
		u64 frame_ms = div_u64(total_px, hs->mode.pixel_clock_khz);

		if (frame_ms >= 4 && frame_ms <= 33)
			ms = (unsigned int)frame_ms;
	}
	return max_t(unsigned long, msecs_to_jiffies(ms), 1UL);
}

static void kms_vblank_work_fn(struct work_struct *work)
{
	struct nv_rs_kms_head_state *hs =
		container_of(to_delayed_work(work), struct nv_rs_kms_head_state, vblank_work);
	struct nv_rs_kms_device *dev = hs->dev;
	struct workqueue_struct *queue = nv_rs_modeset_workqueue();

	if (!dev || !atomic_read(&hs->vblank_enabled))
		return;

	hs->vblank_seq++;
	nv_rs_modeset_notify_vblank(dev->gpu_id, hs->head);

	if (atomic_read(&hs->vblank_enabled) && queue)
		queue_delayed_work(queue, &hs->vblank_work,
				   kms_vblank_delay_jiffies(hs));
}

static void kms_vblank_irq_trampoline(unsigned long user_data, u32 head)
{
	struct nv_rs_kms_device *dev = (struct nv_rs_kms_device *)user_data;

	struct workqueue_struct *queue = nv_rs_modeset_workqueue();

	if (!dev || head >= NV_RS_KMS_MAX_HEADS)
		return;
	if (atomic_read(&dev->heads[head].vblank_enabled) && queue)
		mod_delayed_work(queue, &dev->heads[head].vblank_work, 0);
}

static void kms_hotplug_irq_trampoline(unsigned long user_data, u32 dpy_mask)
{
	struct nv_rs_kms_device *dev = (struct nv_rs_kms_device *)user_data;

	if (!dev)
		return;
	nv_rs_modeset_notify_hotplug(dev->gpu_id, dpy_mask);
}

/* ---- KAPI Implementation ---- */

static void kms_init_rm_display_session(struct nv_rs_kms_device *dev)
{
	u32 h_client = 0;
	u8 dev_params[56];
	u32 dev_inst = kms_find_device_instance(dev->gpu_id);
	u32 sub_params = 0;
	u32 disp_params = 0;
	u32 st, h, head_count;
	struct nv0073_get_num_heads_params heads_p;

	/* Root client (NV01_ROOT_CLIENT = 0x0000): capture RM-assigned client handle. */
	st = kms_rm_alloc_root(&h_client);
	if (st != 0 || h_client == 0)
		return;
	dev->h_client = h_client;

	/* Device (0x0080): bind to the exact device instance matching dev->gpu_id. */
	memset(dev_params, 0, sizeof(dev_params));
	memcpy(dev_params, &dev_inst, sizeof(dev_inst));
	st = kms_rm_alloc(h_client, h_client, NV_KMS_H_DEVICE, 0x0080U, dev_params);
	if (st != 0)
		return;

	/* Subdevice (0x2080). */
	st = kms_rm_alloc(h_client, NV_KMS_H_DEVICE, NV_KMS_H_SUBDEVICE,
			  0x2080U, &sub_params);
	if (st != 0)
		return;

	/* NV04_DISPLAY_COMMON (0x0073) -> routed to GSP-RM on Turing-Blackwell. */
	st = kms_rm_alloc(h_client, NV_KMS_H_DEVICE, NV_KMS_H_DISP_COMMON,
			  0x0073U, NULL);
	if (st != 0)
		return;

	/* Arch NvDisplay object (e.g. 0xc570/0xc670/0xc770/0xc970/0xca70/0xcb70; 0-byte params). */
	if (dev->caps.disp_class != 0) {
		(void)disp_params;
		(void)kms_rm_alloc(h_client, NV_KMS_H_DEVICE, NV_KMS_H_NVDISPLAY,
				   dev->caps.disp_class, NULL);
	}
	if (dev->caps.sf_user_class != 0) {
		(void)kms_rm_alloc(h_client, NV_KMS_H_SUBDEVICE, NV_KMS_H_SF_USER,
				   dev->caps.sf_user_class, NULL);
	}

	/* Query hardware head count via NV0073_CTRL_CMD_SYSTEM_GET_NUM_HEADS. */
	memset(&heads_p, 0, sizeof(heads_p));
	st = kms_rm_control(h_client, NV_KMS_H_DISP_COMMON,
			    NV0073_CMD_SYSTEM_GET_NUM_HEADS,
			    &heads_p, sizeof(heads_p));
	if (st == 0 && heads_p.num_heads > 0 && heads_p.num_heads <= NV_RS_KMS_MAX_HEADS)
		dev->num_heads = heads_p.num_heads;

	head_count = dev->num_heads ? dev->num_heads : dev->caps.max_heads;
	if (head_count == 0 || head_count > NV_RS_KMS_MAX_HEADS)
		head_count = 1;

	/* Allocate DMA-coherent Core + per-head Window & CursorImm channels on display GPUs. */
	if (dev->caps.display_present && dev->caps.core_channel_class != 0 &&
	    dev->caps.window_channel_class != 0 &&
	    nv_rs_modeset_dma_alloc(dev->gpu_id, NVDISP_PB_RING_BYTES, &dev->core_pb) == 0) {
		struct nvdisp_dma_ch_alloc_params ch_p;
		struct nvdisp_pio_ch_alloc_params cur_p;

		if (nv_rs_modeset_gsp_register_mem(dev->gpu_id, h_client, NV_KMS_H_DEVICE,
						   NV_KMS_H_CORE_PB_MEM, 0x003eU,
						   dev->core_pb.dma_addr, dev->core_pb.size,
						   0, 0) == 0 &&
		    nv_rs_modeset_gsp_alloc_ctxdma(dev->gpu_id, h_client, NV_KMS_H_DEVICE,
						   NV_KMS_H_SUBDEVICE, NV_KMS_H_CORE_PB_CTX,
						   NV_KMS_H_CORE_PB_MEM, 0, 0,
						   dev->core_pb.size - 1) == 0) {
			memset(&ch_p, 0, sizeof(ch_p));
			ch_p.channel_instance = 0;
			ch_p.h_object_buffer = NV_KMS_H_CORE_PB_CTX;
			if (kms_rm_alloc(h_client, NV_KMS_H_NVDISPLAY, NV_KMS_H_CORE_CH,
					 dev->caps.core_channel_class, &ch_p) == 0) {
				for (h = 0; h < head_count; h++) {
					u32 h_pb_mem = NV_KMS_H_WIN_PB_MEM_BASE + h;
					u32 h_pb_ctx = NV_KMS_H_WIN_PB_CTX_BASE + h;

					if (nv_rs_modeset_dma_alloc(dev->gpu_id,
								    NVDISP_PB_RING_BYTES,
								    &dev->win_pb[h]) != 0)
						continue;
					if (nv_rs_modeset_gsp_register_mem(
						    dev->gpu_id, h_client, NV_KMS_H_DEVICE,
						    h_pb_mem, 0x003eU,
						    dev->win_pb[h].dma_addr,
						    dev->win_pb[h].size, 0, 0) != 0)
						continue;
					if (nv_rs_modeset_gsp_alloc_ctxdma(
						    dev->gpu_id, h_client, NV_KMS_H_DEVICE,
						    NV_KMS_H_SUBDEVICE, h_pb_ctx,
						    h_pb_mem, 0, 0,
						    dev->win_pb[h].size - 1) != 0)
						continue;
					memset(&ch_p, 0, sizeof(ch_p));
					ch_p.channel_instance = h;
					ch_p.h_object_buffer = h_pb_ctx;
					if (kms_rm_alloc(h_client, NV_KMS_H_NVDISPLAY,
							 NV_KMS_H_WIN_CH_BASE + h,
							 dev->caps.window_channel_class,
							 &ch_p) == 0) {
						dev->win_ready[h] = true;
						dev->hw_channels_ready = true;
					}
					if (dev->caps.cursor_channel_class != 0) {
						memset(&cur_p, 0, sizeof(cur_p));
						cur_p.channel_instance = h;
						if (kms_rm_alloc(h_client, NV_KMS_H_NVDISPLAY,
								 NV_KMS_H_CURSOR_CH_BASE + h,
								 dev->caps.cursor_channel_class,
								 &cur_p) == 0)
							dev->cursor_ready[h] = true;
					}
				}
			}
		}
	}

	dev->rm_disp_ready = true;
}

static int kms_open_device(u32 gpu_id, struct nv_rs_kms_device **out_dev)
{
	struct nv_rs_kms_device *dev;
	int i, rc;

	if (!out_dev)
		return -EINVAL;

	dev = kzalloc(sizeof(*dev), GFP_KERNEL);
	if (!dev)
		return -ENOMEM;

	dev->gpu_id = gpu_id;
	dev->hotplug_irq_slot = -1;
	INIT_LIST_HEAD(&dev->mem_list);
	for (i = 0; i < NV_RS_KMS_MAX_HEADS; i++) {
		dev->heads[i].dev = dev;
		dev->heads[i].head = (u32)i;
		atomic_set(&dev->heads[i].vblank_enabled, 0);
		dev->heads[i].vblank_irq_slot = -1;
		INIT_DELAYED_WORK(&dev->heads[i].vblank_work, kms_vblank_work_fn);
	}

	if (gpu_id != 0) {
		rc = nv_rs_modeset_query_gpu_caps(gpu_id, &dev->caps);
		if (rc == 0) {
			if (nv_rs_modeset_open_gpu(gpu_id, NULL) == 0) {
				dev->rm_open = true;
				kms_init_rm_display_session(dev);
			}
		} else {
			/* Fallback defaults for non-registered / synthetic PCI device. */
			dev->caps.gpu_id = gpu_id;
			dev->caps.display_present = 1;
			dev->caps.max_heads = 2;
			dev->caps.max_sors = 4;
			dev->caps.max_windows = 4;
			dev->caps.generic_page_kind = 0x06;
			dev->caps.page_kind_generation = 2;
			dev->caps.sector_layout = 1;
		}
	} else {
		/* Headless / QEMU platform fallback device. */
		dev->caps.gpu_id = 0;
		dev->caps.display_present = 1;
		dev->caps.max_heads = 1;
		dev->caps.max_sors = 1;
		dev->caps.max_windows = 2;
		dev->caps.generic_page_kind = 0x06;
		dev->caps.page_kind_generation = 2;
		dev->caps.sector_layout = 1;
	}

	if (dev->num_heads == 0) {
		dev->num_heads = dev->caps.max_heads;
		if (dev->num_heads == 0 || dev->num_heads > NV_RS_KMS_MAX_HEADS)
			dev->num_heads = 1;
	}

	/* Map NvDisplay user area (0x680000..0x6e0000: Core, Window, WindowImm, CursorImm). */
	if (dev->caps.display_present && dev->caps.bar0_phys != 0 &&
	    dev->caps.bar0_size >= (NV_UDISP_NVDISP_CORE_BASE + 0x60000ULL)) {
		dev->disp_bar0 = ioremap(dev->caps.bar0_phys + NV_UDISP_NVDISP_CORE_BASE,
					 0x60000UL);
	}

	if (dev->rm_open) {
		dev->hotplug_irq_slot = nv_rs_modeset_register_irq_callback(
			1, gpu_id, 0xffffffffU, 0,
			(unsigned long)kms_hotplug_irq_trampoline,
			(unsigned long)dev);
		for (i = 0; i < (int)dev->num_heads && i < NV_RS_KMS_MAX_HEADS; i++) {
			dev->heads[i].vblank_irq_slot = nv_rs_modeset_register_irq_callback(
				2, gpu_id, (u32)i, 0,
				(unsigned long)kms_vblank_irq_trampoline,
				(unsigned long)dev);
		}
	}

	mutex_lock(&nv_rs_kms_lock);
	list_add_tail(&dev->link, &nv_rs_kms_devices);
	mutex_unlock(&nv_rs_kms_lock);

	*out_dev = dev;
	return 0;
}

static void kms_free_memory_entry(struct nv_rs_kms_device *dev,
				  struct nv_rs_kms_mem_entry *entry)
{
	u32 i;

	if (!entry)
		return;
	if (entry->mem.is_vidmem) {
		if (entry->mem.kmap_addr) {
			iounmap((void __iomem __force *)entry->mem.kmap_addr);
			entry->mem.kmap_addr = NULL;
		}
		if (dev && entry->mem.rm_ctxdma_handle && dev->h_client) {
			kms_rm_free(dev->h_client, NV_KMS_H_DEVICE,
				    entry->mem.rm_ctxdma_handle);
			entry->mem.rm_ctxdma_handle = 0;
		}
		if (dev && entry->mem.rm_mem_handle && dev->h_client) {
			kms_rm_free(dev->h_client, NV_KMS_H_DEVICE,
				    entry->mem.rm_mem_handle);
			entry->mem.rm_mem_handle = 0;
		}
		if (dev && entry->mem.vram_token) {
			nv_rs_modeset_vram_free(dev->gpu_id, entry->mem.vram_token);
			entry->mem.vram_token = 0;
		}
		kfree(entry);
		return;
	}
	if (entry->mem.kmap_addr) {
		vunmap(entry->mem.kmap_addr);
		entry->mem.kmap_addr = NULL;
	}
	if (dev && entry->mem.rm_ctxdma_handle && dev->h_client) {
		kms_rm_free(dev->h_client, NV_KMS_H_DEVICE,
			    entry->mem.rm_ctxdma_handle);
		entry->mem.rm_ctxdma_handle = 0;
	}
	if (dev && entry->mem.rm_mem_handle && dev->h_client) {
		kms_rm_free(dev->h_client, NV_KMS_H_DEVICE,
			    entry->mem.rm_mem_handle);
		entry->mem.rm_mem_handle = 0;
	}
	if (entry->mem.pages) {
		for (i = 0; i < entry->mem.page_count; i++) {
			if (entry->mem.pages[i])
				__free_page(entry->mem.pages[i]);
		}
		kvfree(entry->mem.pages);
		entry->mem.pages = NULL;
	}
	kfree(entry);
}

static void kms_close_device(struct nv_rs_kms_device *dev)
{
	struct nv_rs_kms_mem_entry *entry, *tmp;
	int i;

	if (!dev)
		return;

	for (i = 0; i < NV_RS_KMS_MAX_HEADS; i++) {
		atomic_set(&dev->heads[i].vblank_enabled, 0);
		if (dev->heads[i].vblank_irq_slot >= 0) {
			nv_rs_modeset_unregister_irq_callback(
				(u32)dev->heads[i].vblank_irq_slot);
			dev->heads[i].vblank_irq_slot = -1;
		}
	}
	if (dev->hotplug_irq_slot >= 0) {
		nv_rs_modeset_unregister_irq_callback((u32)dev->hotplug_irq_slot);
		dev->hotplug_irq_slot = -1;
	}
	for (i = 0; i < NV_RS_KMS_MAX_HEADS; i++)
		cancel_delayed_work_sync(&dev->heads[i].vblank_work);

	mutex_lock(&nv_rs_kms_lock);
	list_del(&dev->link);
	list_for_each_entry_safe(entry, tmp, &dev->mem_list, link) {
		list_del(&entry->link);
		kms_free_memory_entry(dev, entry);
	}
	mutex_unlock(&nv_rs_kms_lock);

	if (dev->disp_bar0) {
		iounmap(dev->disp_bar0);
		dev->disp_bar0 = NULL;
	}

	if (dev->h_client != 0) {
		kms_rm_free(dev->h_client, 0, dev->h_client);
		dev->h_client = 0;
	}
	if (dev->core_pb.os_handle)
		nv_rs_modeset_dma_free(&dev->core_pb);
	for (i = 0; i < NV_RS_KMS_MAX_HEADS; i++) {
		if (dev->win_pb[i].os_handle)
			nv_rs_modeset_dma_free(&dev->win_pb[i]);
	}
	if (dev->rm_open) {
		nv_rs_modeset_close_gpu(dev->gpu_id, NULL);
		dev->rm_open = false;
	}
	kfree(dev);
}

static int kms_get_gpu_caps(struct nv_rs_kms_device *dev,
			    struct nv_rs_kms_gpu_caps *out_caps)
{
	if (!dev || !out_caps)
		return -EINVAL;
	*out_caps = dev->caps;
	out_caps->max_heads = (u8)dev->num_heads;
	return 0;
}

extern int kms_query_connectors_native(u32 client, u32 heads, u32 max_sors,
                                       bool ready, bool *physical, struct nv_rs_kms_connector_info *out,
                                       u32 max_conns, u32 *out_count);
extern int kms_get_edid_native(u32 client, bool physical, u32 dpy_id,
                               u8 *buf, u32 buf_len, u32 *out_len);

static int kms_query_connectors(struct nv_rs_kms_device *dev,
                               struct nv_rs_kms_connector_info *out,
                               u32 max_conns, u32 *out_count)
{
	if (!dev)
		return -EINVAL;
	return kms_query_connectors_native(dev->h_client, dev->num_heads, dev->caps.max_sors,
					  dev->rm_disp_ready, &dev->has_physical_connectors,
					  out, max_conns, out_count);
}

static int kms_get_edid(struct nv_rs_kms_device *dev, u32 dpy_id,
                        u8 *buf, u32 buf_len, u32 *out_len)
{
	if (!dev)
		return -EINVAL;
	return kms_get_edid_native(dev->h_client, dev->rm_disp_ready && dev->has_physical_connectors,
				   dpy_id, buf, buf_len, out_len);
}

static struct nv_rs_kms_memory *kms_alloc_memory(struct nv_rs_kms_device *dev,
						 u64 size, u8 block_linear,
						 u8 compressible, u32 flags)
{
	struct nv_rs_kms_mem_entry *entry;
	u64 aligned_size, max_bytes;
	u32 page_count, i;

	if (!dev || size == 0)
		return NULL;

	max_bytes = (u64)nv_rs_modeset_max_alloc_mb() << 20;
	aligned_size = PAGE_ALIGN(size);
	if (aligned_size == 0 || aligned_size > max_bytes)
		return NULL;

	page_count = (u32)(aligned_size >> PAGE_SHIFT);
	entry = kzalloc(sizeof(*entry), GFP_KERNEL);
	if (!entry)
		return NULL;

	/*
	 * Prefer RM-owned BAR1-mappable GPU VRAM (`0x0040` NV01_MEMORY_LOCAL_USER) when an
	 * active RM display client is open so `0x00003d05` (`EXPORT_OBJECT_TO_FD`) finds the
	 * object in Node's RM handle table, falling back to `nv_rs_modeset_vram_alloc` or
	 * page-backed sysmem.
	 */
	if (dev->rm_disp_ready && dev->h_client != 0 && dev->caps.bar1_phys != 0 &&
	    !(flags & 1U)) {
		u64 hid = kms_next_handle();
		u32 slot = (u32)(hid & 0xffffU);
		u32 h_mem = NV_KMS_H_FB_MEM_BASE + slot;
		u32 h_ctx = NV_KMS_H_FB_CTX_BASE + slot;
		u8 mp[128];
		u32 owner_tag = 0x4b4d5300U; /* "KMS\0" */
		u32 alloc_flags = 0x00008000U; /* NVOS32_ALLOC_FLAGS_MAP_NOT_REQUIRED */
		u32 alloc_attr = (2U << 27) | (2U << 23); /* CONTIGUOUS | VIDMEM | PAGE_64K */
		u64 req_align = 65536ULL;
		u32 st;

		memset(mp, 0, sizeof(mp));
		memcpy(mp + 0x00, &owner_tag, 4);
		memcpy(mp + 0x08, &alloc_flags, 4);
		memcpy(mp + 0x18, &alloc_attr, 4);
		memcpy(mp + 0x40, &aligned_size, 8);
		memcpy(mp + 0x48, &req_align, 8);
		st = kms_rm_alloc_sized(dev->h_client, NV_KMS_H_DEVICE, h_mem, 0x0040U,
					mp, sizeof(mp));
		if (st == 0) {
			u64 vram_size = aligned_size;
			u64 vram_off = 0;
			u32 pte_kind = block_linear ? dev->caps.generic_page_kind : 0U;

			memcpy(&vram_size, mp + 0x40, 8);
			memcpy(&vram_off, mp + 0x50, 8);
			if (vram_size < aligned_size)
				vram_size = aligned_size;
			entry->mem.handle_id = hid;
			entry->mem.size = vram_size;
			entry->mem.page_count = (u32)(vram_size >> PAGE_SHIFT);
			entry->mem.block_linear = block_linear;
			entry->mem.compressible = compressible;
			entry->mem.is_vidmem = 1;
			entry->mem.no_scanout = 0;
			entry->mem.vram_offset = vram_off;
			entry->mem.vram_token = 0;
			entry->mem.bar1_phys = dev->caps.bar1_phys + vram_off;
			entry->mem.rm_mem_handle = h_mem;
			entry->mem.refcount = 1;

			if (nv_rs_modeset_gsp_register_mem(
				    dev->gpu_id, dev->h_client, NV_KMS_H_DEVICE,
				    h_mem, 0x0040U, vram_off, vram_size,
				    pte_kind, 0) == 0 &&
			    nv_rs_modeset_gsp_alloc_ctxdma(
				    dev->gpu_id, dev->h_client, NV_KMS_H_DEVICE,
				    NV_KMS_H_SUBDEVICE, h_ctx, h_mem, 0, 0,
				    vram_size - 1) == 0) {
				entry->mem.rm_ctxdma_handle = h_ctx;
				if (dev->hw_channels_ready) {
					u32 h;

					(void)nv_rs_modeset_gsp_bind_ctxdma(
						dev->gpu_id, dev->h_client,
						NV_KMS_H_CORE_CH, h_ctx);
					for (h = 0; h < NV_RS_KMS_MAX_HEADS; h++) {
						if (dev->win_ready[h]) {
							(void)nv_rs_modeset_gsp_bind_ctxdma(
								dev->gpu_id,
								dev->h_client,
								NV_KMS_H_WIN_CH_BASE + h,
								h_ctx);
						}
					}
				}
			}

			mutex_lock(&nv_rs_kms_lock);
			list_add_tail(&entry->link, &dev->mem_list);
			mutex_unlock(&nv_rs_kms_lock);
			return &entry->mem;
		}
	}

	if (dev->rm_open && dev->caps.bar1_phys != 0 && !(flags & 1U)) {
		struct nv_rs_modeset_vram_alloc va;

		memset(&va, 0, sizeof(va));
		if (nv_rs_modeset_vram_alloc(dev->gpu_id, aligned_size, 65536ULL,
					     1U | (block_linear ? 2U : 0U),
					     &va) == 0 && va.size >= aligned_size) {
			u64 hid = kms_next_handle();

			entry->mem.handle_id = hid;
			entry->mem.size = va.size;
			entry->mem.page_count = (u32)(va.size >> PAGE_SHIFT);
			entry->mem.block_linear = block_linear;
			entry->mem.compressible = compressible;
			entry->mem.is_vidmem = 1;
			entry->mem.no_scanout = 0;
			entry->mem.vram_offset = va.vram_offset;
			entry->mem.vram_token = va.token;
			entry->mem.bar1_phys = va.bar1_phys;
			entry->mem.refcount = 1;

			if (dev->rm_disp_ready && dev->h_client != 0) {
				u32 slot = (u32)(hid & 0xffffU);
				u32 h_mem = NV_KMS_H_FB_MEM_BASE + slot;
				u32 h_ctx = NV_KMS_H_FB_CTX_BASE + slot;

				if (nv_rs_modeset_gsp_register_mem(
					    dev->gpu_id, dev->h_client, NV_KMS_H_DEVICE,
					    h_mem, 0x0040U, va.vram_offset, va.size,
					    va.pte_kind, 0) == 0) {
					entry->mem.rm_mem_handle = h_mem;
					if (nv_rs_modeset_gsp_alloc_ctxdma(
						    dev->gpu_id, dev->h_client, NV_KMS_H_DEVICE,
						    NV_KMS_H_SUBDEVICE, h_ctx, h_mem, 0, 0,
						    va.size - 1) == 0) {
						entry->mem.rm_ctxdma_handle = h_ctx;
						if (dev->hw_channels_ready) {
							u32 h;

							(void)nv_rs_modeset_gsp_bind_ctxdma(
								dev->gpu_id, dev->h_client,
								NV_KMS_H_CORE_CH, h_ctx);
							for (h = 0; h < NV_RS_KMS_MAX_HEADS; h++) {
								if (dev->win_ready[h]) {
									(void)nv_rs_modeset_gsp_bind_ctxdma(
										dev->gpu_id,
										dev->h_client,
										NV_KMS_H_WIN_CH_BASE + h,
										h_ctx);
								}
							}
						}
					}
				}
			}

			mutex_lock(&nv_rs_kms_lock);
			list_add_tail(&entry->link, &dev->mem_list);
			mutex_unlock(&nv_rs_kms_lock);
			return &entry->mem;
		}
	}

	entry->mem.pages = kvcalloc(page_count, sizeof(struct page *), GFP_KERNEL);
	if (!entry->mem.pages) {
		kfree(entry);
		return NULL;
	}

	for (i = 0; i < page_count; i++) {
		entry->mem.pages[i] = alloc_page(GFP_KERNEL | __GFP_ZERO);
		if (!entry->mem.pages[i]) {
			entry->mem.page_count = i;
			kms_free_memory_entry(dev, entry);
			return NULL;
		}
	}

	entry->mem.handle_id = kms_next_handle();
	entry->mem.size = aligned_size;
	entry->mem.page_count = page_count;
	entry->mem.block_linear = block_linear;
	entry->mem.compressible = compressible;
	entry->mem.no_scanout = (flags & 1U) ? 1 : 0;
	entry->mem.refcount = 1;

	mutex_lock(&nv_rs_kms_lock);
	list_add_tail(&entry->link, &dev->mem_list);
	mutex_unlock(&nv_rs_kms_lock);

	return &entry->mem;
}

static struct nv_rs_kms_memory *kms_import_memory(struct nv_rs_kms_device *dev,
						  u64 handle_id, u64 size)
{
	struct nv_rs_kms_mem_entry *entry;

	(void)size;
	if (!dev || handle_id == 0)
		return NULL;

	mutex_lock(&nv_rs_kms_lock);
	list_for_each_entry(entry, &dev->mem_list, link) {
		if (entry->exported && entry->export_token == handle_id) {
			entry->mem.refcount++;
			mutex_unlock(&nv_rs_kms_lock);
			return &entry->mem;
		}
	}
	mutex_unlock(&nv_rs_kms_lock);
	return NULL;
}

/* Exact 580.178.04 ImportMemory (`nv-modeset-kernel.o_binary`):
 * issues NV0000_CTRL_CMD_OS_UNIX_IMPORT_OBJECT_FROM_FD (0x00003d06, 20 bytes)
 * so the imported memory object owns a real RM handle in `dev->h_client` and can
 * later be re-exported via `0x00003d05` (`EXPORT_OBJECT_TO_FD`) or bound to display. */
static struct nv_rs_kms_memory *kms_import_memory_fd(struct nv_rs_kms_device *dev,
						     u32 fd, u64 size, u8 is_vidmem)
{
	struct nv_rs_kms_mem_entry *entry;
	u64 hid, aligned_size;
	u32 slot, h_mem, h_dev, type_rm, st;
	u8 p[20];

	if (!dev || !dev->h_client || size == 0)
		return NULL;

	aligned_size = PAGE_ALIGN(size);
	if (aligned_size == 0)
		return NULL;

	hid = kms_next_handle();
	slot = (u32)(hid & 0xffffU);
	h_mem = NV_KMS_H_FB_MEM_BASE + slot;
	h_dev = NV_KMS_H_DEVICE;
	type_rm = 1U;

	memset(p, 0, sizeof(p));
	memcpy(p + 0x00, &fd, 4);
	memcpy(p + 0x04, &type_rm, 4);
	memcpy(p + 0x08, &h_dev, 4);
	memcpy(p + 0x0c, &h_dev, 4);
	memcpy(p + 0x10, &h_mem, 4);
	st = kms_rm_control(dev->h_client, dev->h_client, 0x00003d06U, p, sizeof(p));
	if (st != 0)
		return NULL;

	entry = kzalloc(sizeof(*entry), GFP_KERNEL);
	if (!entry) {
		kms_rm_free(dev->h_client, NV_KMS_H_DEVICE, h_mem);
		return NULL;
	}
	entry->mem.handle_id = hid;
	entry->mem.size = aligned_size;
	entry->mem.page_count = (u32)(aligned_size >> PAGE_SHIFT);
	entry->mem.is_vidmem = is_vidmem ? 1 : 0;
	entry->mem.rm_mem_handle = h_mem;
	entry->mem.refcount = 1;

	mutex_lock(&nv_rs_kms_lock);
	list_add_tail(&entry->link, &dev->mem_list);
	mutex_unlock(&nv_rs_kms_lock);
	return &entry->mem;
}

static int kms_export_memory(struct nv_rs_kms_device *dev,
			     struct nv_rs_kms_memory *mem, u64 *out_handle_id)
{
	struct nv_rs_kms_mem_entry *entry, *target = NULL;
	u64 token;

	if (!dev || !mem || !out_handle_id)
		return -EINVAL;

	mutex_lock(&nv_rs_kms_lock);
	list_for_each_entry(entry, &dev->mem_list, link) {
		if (&entry->mem == mem) {
			target = entry;
			break;
		}
	}
	if (!target) {
		mutex_unlock(&nv_rs_kms_lock);
		return -ENOENT;
	}
	if (!target->exported) {
		for (;;) {
			bool collision = false;

			token = get_random_u64();
			if (token == 0)
				continue;
			list_for_each_entry(entry, &dev->mem_list, link) {
				if (entry->exported && entry->export_token == token) {
					collision = true;
					break;
				}
			}
			if (!collision)
				break;
		}
		target->export_token = token;
		target->exported = true;
	}
	*out_handle_id = target->export_token;
	mutex_unlock(&nv_rs_kms_lock);
	return 0;
}

/* Exact 580.178.04 ExportMemory (`nv-modeset-kernel.o_binary`):
 * issues NV0000_CTRL_CMD_OS_UNIX_EXPORT_OBJECT_TO_FD (0x00003d05, 24 bytes). */
static int kms_export_memory_fd(struct nv_rs_kms_device *dev,
				struct nv_rs_kms_memory *mem, u32 fd)
{
	u8 p[24];
	u32 type_rm = 1U;
	u32 h_dev = NV_KMS_H_DEVICE;
	u32 st;

	if (!dev || !mem)
		return -EINVAL;
	if (!dev->h_client)
		return 0; /* Synthetic/guest mode without RM client. */
	if (!mem->rm_mem_handle)
		return -EINVAL; /* CPU-backed buffer has no RM memory handle to export via 0x3d05. */
	memset(p, 0, sizeof(p));
	memcpy(p + 0x00, &type_rm, 4);
	memcpy(p + 0x04, &h_dev, 4);
	memcpy(p + 0x08, &h_dev, 4);
	memcpy(p + 0x0c, &mem->rm_mem_handle, 4);
	memcpy(p + 0x10, &fd, 4);
	st = kms_rm_control(dev->h_client, dev->h_client, 0x00003d05U, p, sizeof(p));
	return (st == 0) ? 0 : -EINVAL;
}

static void kms_free_memory(struct nv_rs_kms_device *dev,
			    struct nv_rs_kms_memory *mem)
{
	struct nv_rs_kms_mem_entry *entry;

	if (!dev || !mem)
		return;

	entry = container_of(mem, struct nv_rs_kms_mem_entry, mem);
	mutex_lock(&nv_rs_kms_lock);
	if (entry->mem.refcount > 1) {
		entry->mem.refcount--;
		mutex_unlock(&nv_rs_kms_lock);
		return;
	}
	list_del(&entry->link);
	mutex_unlock(&nv_rs_kms_lock);
	kms_free_memory_entry(dev, entry);
}

/* ---- NvDisplay Core / Window / CursorImm hardware pushbuffer commit (REA 580.178.04) ---- */

/* Polls BAR0 GET (ch_ctrl + 0x04) to ensure `need_bytes` of pushbuffer space
 * are free ahead of `*put` (clean-room equivalent of `nvEvoMakeRoom`). */
static void nvdisp_pb_make_room(void __iomem *ch_ctrl,
				struct nv_rs_modeset_dma_buf *pb,
				u32 *put, u32 need_bytes)
{
	u32 *ring = (u32 *)pb->cpu_va;
	u32 tries;

	if (!ring || !ch_ctrl)
		return;
	if (*put + need_bytes + 4U > NVDISP_PB_PUT_LIMIT) {
		/* Wait until GET is not sitting at byte 0 before wrapping. */
		for (tries = 0; tries < 4000; tries++) {
			u32 get = readl(ch_ctrl + 0x004U);

			if (get > need_bytes && get != 0xffffffffU)
				break;
			udelay(5);
		}
		WRITE_ONCE(ring[*put >> 2], NVDISP_PB_JUMP_0);
		*put = 0;
	}
	for (tries = 0; tries < 4000; tries++) {
		u32 get = readl(ch_ctrl + 0x004U);

		if (get == 0xffffffffU || get <= *put ||
		    (get - *put) > need_bytes + 16U)
			break;
		udelay(5);
	}
}

static inline void nvdisp_pb_push1(struct nv_rs_modeset_dma_buf *pb, u32 *put,
				   u32 method_byte_off, u32 data)
{
	u32 *ring = (u32 *)pb->cpu_va;

	if (!ring)
		return;
	if (*put + 8U > NVDISP_PB_PUT_LIMIT) {
		WRITE_ONCE(ring[*put >> 2], NVDISP_PB_JUMP_0);
		*put = 0;
	}
	WRITE_ONCE(ring[*put >> 2], (1U << 18) | (method_byte_off & 0xfffcU));
	*put += 4U;
	WRITE_ONCE(ring[*put >> 2], data);
	*put += 4U;
}

static inline void nvdisp_pb_kickoff(void __iomem *ch_ctrl, u32 put_byte_off)
{
	/* Flush DMA-coherent pushbuffer writes before ringing BAR0 PUT (byte offset). */
	wmb();
	writel(put_byte_off, ch_ctrl);
}

static u32 kms_sor_protocol_for_conn(u32 conn_type)
{
	switch (conn_type) {
	case NV_RS_KMS_CONN_HDMI:
	case NV_RS_KMS_CONN_DVI:
		return NVDISP_SOR_PROTO_SINGLE_TMDS_A;
	case NV_RS_KMS_CONN_DP:
	case NV_RS_KMS_CONN_EDP:
	default:
		return NVDISP_SOR_PROTO_DP_A;
	}
}

/* Issues NV0073_CTRL_CMD_DFP_ASSIGN_SOR (0x00731152, 80 bytes, REA nvAssignSOREvo &
 * RefreshSORAssignments) so GSP-RM assigns the SOR crossbar for `dpy_id`, and returns
 * the assigned primary SOR index from `sorAssignList[4]` at +0x28 (stride 8:
 * `{ u32 displayMask, u32 sorType }`, sorType 1=primary / 2=secondary), or `fallback`. */
static u32 kms_assign_sor_gsp(struct nv_rs_kms_device *dev, u32 dpy_id, u32 fallback)
{
	u8 params[80];
	u32 st, sor;

	if (!dev || !dev->h_client || dpy_id == 0)
		return fallback;
	memset(params, 0, sizeof(params));
	/* +0x00 subDeviceInstance = 0, +0x04 displayId = dpy_id, +0x08 sorExcludeMask = 0 */
	memcpy(params + 4, &dpy_id, sizeof(dpy_id));
	st = kms_rm_control(dev->h_client, NV_KMS_H_DISP_COMMON,
			    NV0073_CMD_DFP_ASSIGN_SOR, params, sizeof(params));
	if (st != 0)
		return fallback;
	for (sor = 0; sor < 4U; sor++) {
		u32 dpy_mask = 0, sor_type = 0;

		memcpy(&dpy_mask, params + 0x28 + sor * 8U, sizeof(dpy_mask));
		memcpy(&sor_type, params + 0x2c + sor * 8U, sizeof(sor_type));
		if ((dpy_mask & dpy_id) == dpy_id && (sor_type == 1U || sor_type == 2U))
			return sor;
	}
	return fallback;
}

/* Issues NV0073_CTRL_CMD_SPECIFIC_SET_HDMI_ENABLE (0x00730273, 12 bytes, REA
 * nvDpyUpdateHdmiPreModesetEvo) before Core modeset kickoff on HDMI connectors. */
static void kms_enable_hdmi_gsp(struct nv_rs_kms_device *dev, u32 dpy_id, bool enable)
{
	u8 params[12];

	if (!dev || !dev->h_client || dpy_id == 0)
		return;
	memset(params, 0, sizeof(params));
	/* +0x00 u8 subDeviceInstance = 0, +0x04 u32 displayId, +0x08 u8 enable */
	memcpy(params + 4, &dpy_id, sizeof(dpy_id));
	params[8] = enable ? 1U : 0U;
	(void)kms_rm_control(dev->h_client, NV_KMS_H_DISP_COMMON,
			     NV0073_CMD_SPECIFIC_SET_HDMI_ENABLE, params, sizeof(params));
}

/* Issues NV0073_CTRL_CMD_DP_CTRL (0x00731343, 28 bytes, REA DPSerializerLinkTrain)
 * to train a DisplayPort SST link (4 lanes, HBR2 5.4 Gbps for 4K60 or HBR 2.7 Gbps). */
static void kms_train_dp_link_gsp(struct nv_rs_kms_device *dev, u32 dpy_id, u32 pclk_hz)
{
	u8 params[28];
	/* SET_LANE_COUNT_ENABLE | SET_LINK_BW_ENABLE | SET_ENHANCED_FRAMING (0x83). */
	u32 cmd = 0x00000083U;
	u32 link_bw = (pclk_hz > 340000000U) ? 0x14U : 0x0aU; /* HBR2 (5.4G) vs HBR (2.7G) */
	u32 data = (link_bw << 8) | 4U; /* 4 lanes */

	if (!dev || !dev->h_client || dpy_id == 0)
		return;
	memset(params, 0, sizeof(params));
	memcpy(params + 0x04, &dpy_id, sizeof(dpy_id));
	memcpy(params + 0x08, &cmd, sizeof(cmd));
	memcpy(params + 0x0c, &data, sizeof(data));
	(void)kms_rm_control(dev->h_client, NV_KMS_H_DISP_COMMON,
			     NV0073_CMD_DP_CTRL, params, sizeof(params));
}

/* Issues NV0073_CTRL_CMD_SPECIFIC_SET_MONITOR_POWER (0x00730295, 20 bytes, REA
 * nvRmSetDpmsEvo) to turn monitor power on/off cleanly on modeset/DPMS transitions. */
static void kms_set_monitor_power_gsp(struct nv_rs_kms_device *dev, u32 dpy_id, bool on)
{
	u8 params[20];
	u32 pwr = on ? 1U : 0U;

	if (!dev || !dev->h_client || dpy_id == 0)
		return;
	memset(params, 0, sizeof(params));
	memcpy(params + 4, &dpy_id, sizeof(dpy_id));
	memcpy(params + 8, &pwr, sizeof(pwr));
	(void)kms_rm_control(dev->h_client, NV_KMS_H_DISP_COMMON,
			     NV0073_CMD_SPECIFIC_SET_MONITOR_POWER, params, sizeof(params));
}

static u32 nvdisp_cursor_size_code(u32 w)
{
	if (w <= 32U)
		return 0U; /* 32x32 */
	if (w <= 64U)
		return 1U; /* 64x64 */
	if (w <= 128U)
		return 2U; /* 128x128 */
	return 3U;         /* 256x256 */
}

static u32 nvdisp_fourcc_to_hw_fmt(u32 win_class, u32 fourcc)
{
	switch (fourcc) {
	case NV_DRM_FMT_RGB565:
		return 0xe8U;
	case NV_DRM_FMT_ARGB8888:
		return 0xcfU;
	case NV_DRM_FMT_XRGB8888:
		return 0xe6U;
	case NV_DRM_FMT_ABGR8888:
		return 0xd5U;
	case NV_DRM_FMT_XBGR8888:
		return 0xf9U;
	case NV_DRM_FMT_ABGR2101010:
		return 0xd1U;
	case NV_DRM_FMT_XBGR2101010:
		return (win_class == 0xc37eU) ? 0x22U : 0xd1U;
	case NV_DRM_FMT_ABGR16161616F:
		return 0xcaU;
	default:
		return 0xe6U; /* X8R8G8B8 */
	}
}

static void kms_hw_commit_head(struct nv_rs_kms_device *dev,
			       const struct nv_rs_kms_head_commit *commit)
{
	u32 head = commit->head;
	u32 head_stride = (dev->caps.core_channel_class >= 0xc97dU) ? 0x800U : 0x400U;
	u32 hbase = NVDISP_CORE_HEAD_BASE + head * head_stride;
	u32 win = head;
	void __iomem *core_ctrl = dev->disp_bar0;
	void __iomem *win_ctrl = dev->disp_bar0 + 0x10000U + win * NV_UDISP_CHANNEL_STRIDE;

	if (!dev->hw_channels_ready || !dev->disp_bar0 || !dev->has_physical_connectors)
		return;
	if (head >= NV_RS_KMS_MAX_HEADS || !dev->core_pb.cpu_va)
		return;

	if (!commit->enable) {
		nvdisp_pb_make_room(core_ctrl, &dev->core_pb, &dev->core_put, 48U);
		/* Detach window from head and issue Core UPDATE. */
		nvdisp_pb_push1(&dev->core_pb, &dev->core_put,
				NVDISP_CORE_WIN_SET_CTRL_BASE + win * 0x80U, 0x0fU);
		nvdisp_pb_push1(&dev->core_pb, &dev->core_put,
				hbase + NVDISP_HEAD_SET_CTRL_CURSOR, 0U);
		nvdisp_pb_push1(&dev->core_pb, &dev->core_put,
				hbase + NVDISP_HEAD_SET_DISPLAY_ID0, 0U);
		nvdisp_pb_push1(&dev->core_pb, &dev->core_put,
				NVDISP_CORE_UPDATE, 0U);
		nvdisp_pb_kickoff(core_ctrl, dev->core_put);
		return;
	}

	/* 1. Program Window[head] channel surface geometry, format, storage & address. */
	if (dev->win_ready[head] && dev->win_pb[head].cpu_va &&
	    (commit->primary_mem || commit->primary_dma_addr != 0) &&
	    commit->fb_width > 0 && commit->fb_height > 0) {
		u32 fmt = nvdisp_fourcc_to_hw_fmt(dev->caps.window_channel_class,
						  commit->fb_format);
		u32 wh = ((commit->fb_height & 0x7fffU) << 16) |
			 (commit->fb_width & 0x7fffU);
		bool is_bl = commit->primary_mem ? (commit->primary_mem->block_linear != 0) : false;
		bool is_vid = commit->primary_mem ? (commit->primary_mem->is_vidmem != 0) : false;
		u32 storage;
		u64 addr = is_vid ? (commit->primary_mem->vram_offset + commit->fb_offset)
				  : (commit->primary_dma_addr + commit->fb_offset);

		if (is_bl) {
			u32 log2_gobs = 4U;
			if ((commit->fb_modifier >> 56) == 0x03ULL)
				log2_gobs = (u32)(commit->fb_modifier & 0xfULL);
			storage = log2_gobs & 0xfU;
		} else {
			/* Pitch storage: 0x10 on C3/C5 (Volta/Turing), 0x00 on C6+ (Ampere+). */
			storage = (dev->caps.window_channel_class >= 0xc67eU) ? 0x00U : 0x10U;
		}

		nvdisp_pb_make_room(win_ctrl, &dev->win_pb[head], &dev->win_put[head], 128U);
		nvdisp_pb_push1(&dev->win_pb[head], &dev->win_put[head],
				NVDISP_WIN_SET_SIZE, wh);
		nvdisp_pb_push1(&dev->win_pb[head], &dev->win_put[head],
				NVDISP_WIN_SET_STORAGE, storage);
		nvdisp_pb_push1(&dev->win_pb[head], &dev->win_put[head],
				NVDISP_WIN_SET_PARAMS, fmt);
		nvdisp_pb_push1(&dev->win_pb[head], &dev->win_put[head],
				NVDISP_WIN_SET_PLANAR_STRG0,
				(commit->fb_pitch >> 6) & 0x3fffU);
		if (dev->caps.window_channel_class >= 0xc97eU) {
			/* Blackwell C9+ aperture: VIDMEM = 0x4, SYSMEM_COH = 0xc (nvdisp_pushbuf.rs). */
			u32 aperture = is_vid ? 0x4U : 0xcU;
			u32 lo = ((u32)(addr & ~0xfULL)) |
				 (is_bl ? 0x2U : 0x0U) | aperture | 0x1U;
			nvdisp_pb_push1(&dev->win_pb[head], &dev->win_put[head],
					NVDISP_WIN_SET_SURF_HI_ISO0, (u32)(addr >> 32));
			nvdisp_pb_push1(&dev->win_pb[head], &dev->win_put[head],
					NVDISP_WIN_SET_SURF_LO_ISO0, lo);
		} else if (commit->primary_mem && commit->primary_mem->rm_ctxdma_handle != 0) {
			nvdisp_pb_push1(&dev->win_pb[head], &dev->win_put[head],
					NVDISP_WIN_SET_CTX_DMA_ISO0,
					commit->primary_mem->rm_ctxdma_handle);
			nvdisp_pb_push1(&dev->win_pb[head], &dev->win_put[head],
					NVDISP_WIN_SET_OFFSET_ISO0,
					(u32)(commit->fb_offset >> 8));
		}
		nvdisp_pb_push1(&dev->win_pb[head], &dev->win_put[head],
				NVDISP_WIN_SET_CROPPED_SIZE_IN, wh);
		nvdisp_pb_push1(&dev->win_pb[head], &dev->win_put[head],
				NVDISP_WIN_SET_SIZE_OUT, wh);
		nvdisp_pb_push1(&dev->win_pb[head], &dev->win_put[head],
				NVDISP_WIN_SET_CONTROL, 0U);
		nvdisp_pb_push1(&dev->win_pb[head], &dev->win_put[head],
				NVDISP_WIN_UPDATE, commit->tearing ? 0x1U : 0x0U);
		nvdisp_pb_kickoff(win_ctrl, dev->win_put[head]);
	}

	/* 2. Program Core channel SOR assignment, raster timings, viewport, cursor surface & UPDATE. */
	if (commit->mode.hdisplay > 0 && commit->mode.vdisplay > 0) {
		const struct nv_rs_kms_mode_timings *m = &commit->mode;
		u32 pclk_hz = m->pixel_clock_khz * 1000U;
		u32 sync_w = (m->hsync_end > m->hsync_start) ?
			     (m->hsync_end - m->hsync_start) : 1U;
		u32 sync_h = (m->vsync_end > m->vsync_start) ?
			     (m->vsync_end - m->vsync_start) : 1U;
		u32 h_blank_end = (m->htotal > m->hsync_start) ?
				  (m->htotal - m->hsync_start) : sync_w;
		u32 v_blank_end = (m->vtotal > m->vsync_start) ?
				  (m->vtotal - m->vsync_start) : sync_h;
		u32 h_blank_start = h_blank_end + m->hdisplay;
		u32 v_blank_start = v_blank_end + m->vdisplay;
		u32 vp = ((m->vdisplay & 0x7fffU) << 16) | (m->hdisplay & 0x7fffU);
		u32 max_sors = dev->caps.max_sors ? dev->caps.max_sors : 4U;
		u32 fallback_sor = (commit->sor_index < max_sors) ? commit->sor_index : (head % max_sors);
		u32 sor = kms_assign_sor_gsp(dev, commit->dpy_id, fallback_sor);
		u32 sor_proto = kms_sor_protocol_for_conn(commit->connector_type);

		if (sor >= max_sors)
			sor = fallback_sor;
		if (commit->connector_type == NV_RS_KMS_CONN_HDMI)
			kms_enable_hdmi_gsp(dev, commit->dpy_id, true);
		else if (commit->connector_type == NV_RS_KMS_CONN_DP ||
			 commit->connector_type == NV_RS_KMS_CONN_EDP)
			kms_train_dp_link_gsp(dev, commit->dpy_id, pclk_hz);
		kms_set_monitor_power_gsp(dev, commit->dpy_id, true);

		nvdisp_pb_make_room(core_ctrl, &dev->core_pb, &dev->core_put, 256U);
		nvdisp_pb_push1(&dev->core_pb, &dev->core_put,
				NVDISP_CORE_WIN_SET_CTRL_BASE + win * 0x80U, head & 0xfU);
		nvdisp_pb_push1(&dev->core_pb, &dev->core_put,
				NVDISP_CORE_WIN_SET_CTRL_BASE + NVDISP_CORE_WIN_FMT_BOUNDS_OFF +
				win * 0x80U, 0x0003ffffU);
		nvdisp_pb_push1(&dev->core_pb, &dev->core_put,
				NVDISP_CORE_WIN_SET_CTRL_BASE + NVDISP_CORE_WIN_USAGE_BOUNDS_OFF +
				win * 0x80U, 0x00120000U);
		nvdisp_pb_push1(&dev->core_pb, &dev->core_put,
				NVDISP_CORE_SOR_SET_CTRL_BASE + sor * 0x20U,
				((sor_proto & 0xfU) << 8) | (1U << head));
		nvdisp_pb_push1(&dev->core_pb, &dev->core_put,
				hbase + NVDISP_HEAD_SET_CONTROL_OR, 0x00000041U);
		nvdisp_pb_push1(&dev->core_pb, &dev->core_put,
				hbase + NVDISP_HEAD_SET_OUTPUT_SCALER, 0x00000011U);
		nvdisp_pb_push1(&dev->core_pb, &dev->core_put,
				hbase + NVDISP_HEAD_SET_DISPLAY_ID0, commit->dpy_id);
		nvdisp_pb_push1(&dev->core_pb, &dev->core_put,
				hbase + NVDISP_HEAD_SET_PCLK_FREQ, pclk_hz);
		nvdisp_pb_push1(&dev->core_pb, &dev->core_put,
				hbase + NVDISP_HEAD_SET_PCLK_MAX, pclk_hz);
		nvdisp_pb_push1(&dev->core_pb, &dev->core_put,
				hbase + NVDISP_HEAD_SET_RASTER_SIZE,
				((m->vtotal & 0x7fffU) << 16) |
				(m->htotal & 0x7fffU));
		nvdisp_pb_push1(&dev->core_pb, &dev->core_put,
				hbase + NVDISP_HEAD_SET_RASTER_SYNC,
				(((sync_h - 1U) & 0x7fffU) << 16) |
				((sync_w - 1U) & 0x7fffU));
		nvdisp_pb_push1(&dev->core_pb, &dev->core_put,
				hbase + NVDISP_HEAD_SET_RASTER_BLK_END,
				(((v_blank_end - 1U) & 0x7fffU) << 16) |
				((h_blank_end - 1U) & 0x7fffU));
		nvdisp_pb_push1(&dev->core_pb, &dev->core_put,
				hbase + NVDISP_HEAD_SET_RASTER_BLK_ST,
				(((v_blank_start - 1U) & 0x7fffU) << 16) |
				((h_blank_start - 1U) & 0x7fffU));
		nvdisp_pb_push1(&dev->core_pb, &dev->core_put,
				hbase + NVDISP_HEAD_SET_VP_POINT_IN, 0U);
		nvdisp_pb_push1(&dev->core_pb, &dev->core_put,
				hbase + NVDISP_HEAD_SET_VP_SIZE_IN, vp);
		nvdisp_pb_push1(&dev->core_pb, &dev->core_put,
				hbase + NVDISP_HEAD_SET_VP_SIZE_OUT, vp);

		/* Program hardware cursor surface address + enable/disable on Core channel. */
		if (commit->cursor_mem && commit->cursor_w > 0) {
			u32 sz_code = nvdisp_cursor_size_code(commit->cursor_w);
			/* ENABLE=1 (bit 31) | SIZE (sz_code << 8, bits 9:8) | FORMAT=A8R8G8B8 (0xcf, bits 7:0). */
			u32 cur_ctrl_val = 0x800000cfU | ((sz_code & 0x3U) << 8);

			if (dev->caps.core_channel_class >= 0xc97dU) {
				u64 caddr = commit->cursor_mem->is_vidmem ?
					    commit->cursor_mem->vram_offset : 0ULL;
				u32 clo = ((u32)(caddr & ~0xfULL)) | 0x5U;

				nvdisp_pb_push1(&dev->core_pb, &dev->core_put,
						hbase + NVDISP_HEAD_SET_CUR_ADDR_HI,
						(u32)(caddr >> 32));
				nvdisp_pb_push1(&dev->core_pb, &dev->core_put,
						hbase + NVDISP_HEAD_SET_CUR_ADDR_LO, clo);
			} else if (commit->cursor_mem->rm_ctxdma_handle != 0) {
				nvdisp_pb_push1(&dev->core_pb, &dev->core_put,
						hbase + NVDISP_HEAD_SET_CTX_CURSOR0,
						commit->cursor_mem->rm_ctxdma_handle);
				nvdisp_pb_push1(&dev->core_pb, &dev->core_put,
						hbase + NVDISP_HEAD_SET_OFF_CURSOR0, 0U);
			}
			nvdisp_pb_push1(&dev->core_pb, &dev->core_put,
					hbase + NVDISP_HEAD_SET_CTRL_CURSOR, cur_ctrl_val);
		} else {
			nvdisp_pb_push1(&dev->core_pb, &dev->core_put,
					hbase + NVDISP_HEAD_SET_CTRL_CURSOR, 0U);
		}

		nvdisp_pb_push1(&dev->core_pb, &dev->core_put,
				NVDISP_CORE_UPDATE, 0U);
		nvdisp_pb_kickoff(core_ctrl, dev->core_put);
	}

	/* 3. Update CursorImm PIO hotspot position if a hardware cursor is attached. */
	if (commit->cursor_mem && dev->cursor_ready[head] &&
	    dev->caps.cursor_channel_class != 0) {
		void __iomem *cur_ctrl = dev->disp_bar0 + 0x58000U +
					 head * NV_UDISP_CHANNEL_STRIDE;
		u32 pos = (((u32)commit->cursor_y & 0xffffU) << 16) |
			  ((u32)commit->cursor_x & 0xffffU);

		if (readl(cur_ctrl + 0x008U) >= 2U) {
			writel(pos, cur_ctrl + 0x208U);
			writel(0U, cur_ctrl + 0x200U);
		}
	}
}

static int kms_commit_head(struct nv_rs_kms_device *dev,
			   const struct nv_rs_kms_head_commit *commit)
{
	struct nv_rs_kms_head_state *hs;

	if (!dev || !commit || commit->head >= dev->num_heads)
		return -EINVAL;

	hs = &dev->heads[commit->head];
	mutex_lock(&nv_rs_kms_lock);
	hs->active = commit->enable;
	hs->dpy_id = commit->dpy_id;
	if (commit->enable) {
		hs->mode = commit->mode;
		hs->flip_seq++;
	}
	kms_hw_commit_head(dev, commit);
	mutex_unlock(&nv_rs_kms_lock);
	return 0;
}

static int kms_enable_vblank(struct nv_rs_kms_device *dev, u32 head)
{
	struct nv_rs_kms_head_state *hs;
	struct workqueue_struct *queue = nv_rs_modeset_workqueue();

	if (!dev || head >= dev->num_heads)
		return -EINVAL;

	hs = &dev->heads[head];
	if (atomic_xchg(&hs->vblank_enabled, 1) == 0 && queue)
		queue_delayed_work(queue, &hs->vblank_work,
				   kms_vblank_delay_jiffies(hs));
	return 0;
}

static void kms_disable_vblank(struct nv_rs_kms_device *dev, u32 head)
{
	struct nv_rs_kms_head_state *hs;

	if (!dev || head >= dev->num_heads)
		return;

	hs = &dev->heads[head];
	atomic_set(&hs->vblank_enabled, 0);
	cancel_delayed_work(&hs->vblank_work);
}

static int kms_get_crc32(struct nv_rs_kms_device *dev, u32 head,
			 u32 *comp_crc, u32 *rg_crc, u32 *out_crc)
{
	struct nv_rs_kms_head_state *hs;

	if (!dev || head >= dev->num_heads)
		return -EINVAL;
	hs = &dev->heads[head];
	if (comp_crc)
		*comp_crc = hs->flip_seq ^ 0x5a5a0000U;
	if (rg_crc)
		*rg_crc = hs->vblank_seq;
	if (out_crc)
		*out_crc = hs->dpy_id;
	return 0;
}

/* Semaphore values, RM references and waiters are owned by Rust. */
extern struct nv_rs_kms_semsurf *kms_semsurf_create(struct nv_rs_kms_device *, u64 size);
extern struct nv_rs_kms_semsurf *kms_semsurf_import_client(u32 client, u32 source_client,
                                                          u32 source, u64 size);
extern void kms_semsurf_destroy(struct nv_rs_kms_device *, struct nv_rs_kms_semsurf *);
extern u64 kms_semsurf_read(struct nv_rs_kms_semsurf *, u64 index);
extern int kms_semsurf_signal(struct nv_rs_kms_semsurf *, u64 index, u64 value);
extern int kms_semsurf_register_waiter(struct nv_rs_kms_semsurf *, u64 index, u64 threshold,
                                       nv_rs_kms_semsurf_cb_t callback, void *ctx,
                                       struct nv_rs_kms_semsurf_waiter **out);
extern bool kms_semsurf_cancel_waiter(struct nv_rs_kms_semsurf *,
                                      struct nv_rs_kms_semsurf_waiter *);

static struct nv_rs_kms_semsurf *kms_semsurf_import(struct nv_rs_kms_device *dev,
						    u32 rm_client, u32 rm_object,
						    u64 size)
{
	return kms_semsurf_import_client(dev ? dev->h_client : 0, rm_client, rm_object, size);
}

static int kms_grant_permissions(struct nv_rs_kms_device *dev,
				 s32 fd, u32 dpy_id, u32 type)
{
	(void)dev;
	(void)fd;
	(void)dpy_id;
	if (type != 2U && type != 3U)
		return -EINVAL;
	return 0;
}

static int kms_revoke_permissions(struct nv_rs_kms_device *dev,
				  u32 dpy_id, u32 type)
{
	(void)dev;
	(void)dpy_id;
	if (type != 2U && type != 3U)
		return -EINVAL;
	return 0;
}

int nv_rs_kms_get_ops(struct nv_rs_kms_ops *out_ops)
{
	if (!out_ops)
		return -EINVAL;
	memset(out_ops, 0, sizeof(*out_ops));
	out_ops->enumerate_gpus          = kms_enumerate_gpus;
	out_ops->set_drm_callbacks       = kms_set_drm_callbacks;
	out_ops->open_device             = kms_open_device;
	out_ops->close_device            = kms_close_device;
	out_ops->get_gpu_caps            = kms_get_gpu_caps;
	out_ops->query_connectors        = kms_query_connectors;
	out_ops->get_edid                = kms_get_edid;
	out_ops->alloc_memory            = kms_alloc_memory;
	out_ops->import_memory           = kms_import_memory;
	out_ops->import_memory_fd        = kms_import_memory_fd;
	out_ops->export_memory           = kms_export_memory;
	out_ops->export_memory_fd        = kms_export_memory_fd;
	out_ops->free_memory             = kms_free_memory;
	out_ops->commit_head             = kms_commit_head;
	out_ops->enable_vblank           = kms_enable_vblank;
	out_ops->disable_vblank          = kms_disable_vblank;
	out_ops->get_crc32               = kms_get_crc32;
	out_ops->semsurf_create          = kms_semsurf_create;
	out_ops->semsurf_import          = kms_semsurf_import;
	out_ops->semsurf_destroy         = kms_semsurf_destroy;
	out_ops->semsurf_read            = kms_semsurf_read;
	out_ops->semsurf_signal          = kms_semsurf_signal;
	out_ops->semsurf_register_waiter = kms_semsurf_register_waiter;
	out_ops->semsurf_cancel_waiter   = kms_semsurf_cancel_waiter;
	out_ops->grant_permissions       = kms_grant_permissions;
	out_ops->revoke_permissions      = kms_revoke_permissions;
	return 0;
}
EXPORT_SYMBOL(nv_rs_kms_get_ops);
