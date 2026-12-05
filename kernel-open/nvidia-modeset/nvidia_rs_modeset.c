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

#include "nv_rs_kms_abi.h"

/* Exported by nvidia_rs.ko. */
extern int nv_rs_modeset_alloc_stack(void **sp);
extern void nv_rs_modeset_free_stack(void *sp);
extern int nv_rs_modeset_open_gpu(u32 gpu_id, void *sp);
extern void nv_rs_modeset_close_gpu(u32 gpu_id, void *sp);
extern int nv_rs_modeset_query_gpu_caps(u32 gpu_id, void *out_caps);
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
extern bool nv_rs_modeset_virtual_display(void);
extern u32 nv_rs_modeset_max_alloc_mb(void);
extern u32 kms_enumerate_gpus(u32 *gpu_ids, u32 max_gpus);
extern u32 kms_find_device_instance(u32 gpu_id);
extern int kms_set_drm_callbacks(const struct nv_rs_kms_drm_callbacks *cb);

/* RM handles used by the KMS framebuffer allocator. */
#define NV_KMS_H_DEVICE          0x00080001U
#define NV_KMS_H_SUBDEVICE       0x00080002U
#define NV_KMS_H_FB_MEM_BASE     0x00090000U
#define NV_KMS_H_FB_CTX_BASE     0x000a0000U

struct nv_rs_kms_mem_entry {
	struct list_head link;
	struct nv_rs_kms_memory mem;
	u64 export_token;
	bool exported;
};

struct nv_rs_kms_vblank;
extern struct nv_rs_kms_vblank *kms_vblank_alloc(u32 gpu);
extern void kms_vblank_register_irqs(struct nv_rs_kms_vblank *, u32 gpu, u32 heads);
extern void kms_vblank_destroy(struct nv_rs_kms_vblank *);
extern int kms_vblank_enable_native(struct nv_rs_kms_vblank *, u32 head);
extern void kms_vblank_disable_native(struct nv_rs_kms_vblank *, u32 head);
extern void kms_vblank_record_flip(struct nv_rs_kms_vblank *, u32 head, u32 display,
                                   bool enable, u32 clock_khz, u32 htotal, u32 vtotal);
extern int kms_vblank_get_crc_native(struct nv_rs_kms_vblank *, u32 head,
                                     u32 *compositor, u32 *raster, u32 *output);

/* Matches the Rust display session while C still owns the memory list. */
struct nv_rs_kms_display {
	u32 gpu_id;
	u32 h_client;
	bool rm_open;
	bool rm_disp_ready;
	bool hw_channels_ready;
	bool has_physical_connectors;
	struct nv_rs_kms_gpu_caps caps;
	void __iomem *bar;
	struct nv_rs_modeset_dma_buf core_pb;
	u32 core_put;
	struct nv_rs_modeset_dma_buf win_pb[NV_RS_KMS_MAX_HEADS];
	u32 win_put[NV_RS_KMS_MAX_HEADS];
	bool win_ready[NV_RS_KMS_MAX_HEADS];
	bool cursor_ready[NV_RS_KMS_MAX_HEADS];
	u32 num_heads;
};

#if BITS_PER_LONG == 64
static_assert(sizeof(struct nv_rs_kms_gpu_caps) == 88);
static_assert(sizeof(struct nv_rs_kms_display) == 312);
static_assert(offsetof(struct nv_rs_kms_display, caps) == 16);
static_assert(offsetof(struct nv_rs_kms_display, core_put) == 144);
static_assert(offsetof(struct nv_rs_kms_display, win_put) == 280);
static_assert(offsetof(struct nv_rs_kms_display, num_heads) == 304);
#endif

extern void kms_display_open(struct nv_rs_kms_display *display, u32 gpu);
extern void kms_display_close(struct nv_rs_kms_display *display);
extern void kms_display_bind_ctxdma(const struct nv_rs_kms_display *display, u32 context);
extern void kms_display_set_physical(struct nv_rs_kms_display *display, bool physical);
extern bool kms_display_has_physical(const struct nv_rs_kms_display *display);
extern void kms_hw_commit_head_native(struct nv_rs_kms_display *display,
                                       const struct nv_rs_kms_head_commit *commit);

struct nv_rs_kms_device {
	struct list_head link;
	struct nv_rs_kms_display display;
	struct nv_rs_kms_vblank *vblank;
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

/* ---- KAPI Implementation ---- */

static int kms_open_device(u32 gpu_id, struct nv_rs_kms_device **out_dev)
{
	struct nv_rs_kms_device *dev;

	if (!out_dev)
		return -EINVAL;

	dev = kzalloc(sizeof(*dev), GFP_KERNEL);
	if (!dev)
		return -ENOMEM;

	dev->vblank = kms_vblank_alloc(gpu_id);
	if (!dev->vblank) {
		kfree(dev);
		return -ENOMEM;
	}
	INIT_LIST_HEAD(&dev->mem_list);

	kms_display_open(&dev->display, gpu_id);
	if (dev->display.rm_open)
		kms_vblank_register_irqs(dev->vblank, gpu_id, dev->display.num_heads);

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
		if (dev && entry->mem.rm_ctxdma_handle && dev->display.h_client) {
			kms_rm_free(dev->display.h_client, NV_KMS_H_DEVICE,
				    entry->mem.rm_ctxdma_handle);
			entry->mem.rm_ctxdma_handle = 0;
		}
		if (dev && entry->mem.rm_mem_handle && dev->display.h_client) {
			kms_rm_free(dev->display.h_client, NV_KMS_H_DEVICE,
				    entry->mem.rm_mem_handle);
			entry->mem.rm_mem_handle = 0;
		}
		if (dev && entry->mem.vram_token) {
			nv_rs_modeset_vram_free(dev->display.gpu_id, entry->mem.vram_token);
			entry->mem.vram_token = 0;
		}
		kfree(entry);
		return;
	}
	if (entry->mem.kmap_addr) {
		vunmap(entry->mem.kmap_addr);
		entry->mem.kmap_addr = NULL;
	}
	if (dev && entry->mem.rm_ctxdma_handle && dev->display.h_client) {
		kms_rm_free(dev->display.h_client, NV_KMS_H_DEVICE,
			    entry->mem.rm_ctxdma_handle);
		entry->mem.rm_ctxdma_handle = 0;
	}
	if (dev && entry->mem.rm_mem_handle && dev->display.h_client) {
		kms_rm_free(dev->display.h_client, NV_KMS_H_DEVICE,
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

	kms_vblank_destroy(dev->vblank);

	mutex_lock(&nv_rs_kms_lock);
	list_del(&dev->link);
	list_for_each_entry_safe(entry, tmp, &dev->mem_list, link) {
		list_del(&entry->link);
		kms_free_memory_entry(dev, entry);
	}
	mutex_unlock(&nv_rs_kms_lock);

	kms_display_close(&dev->display);
	kfree(dev);
}

static int kms_get_gpu_caps(struct nv_rs_kms_device *dev,
			    struct nv_rs_kms_gpu_caps *out_caps)
{
	if (!dev || !out_caps)
		return -EINVAL;
	*out_caps = dev->display.caps;
	out_caps->max_heads = (u8)dev->display.num_heads;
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
	bool physical;
	int rc;

	if (!dev)
		return -EINVAL;
	rc = kms_query_connectors_native(dev->display.h_client, dev->display.num_heads,
					 dev->display.caps.max_sors, dev->display.rm_disp_ready,
					 &physical, out, max_conns, out_count);
	if (!rc)
		kms_display_set_physical(&dev->display, physical);
	return rc;
}

static int kms_get_edid(struct nv_rs_kms_device *dev, u32 dpy_id,
                        u8 *buf, u32 buf_len, u32 *out_len)
{
	if (!dev)
		return -EINVAL;
	return kms_get_edid_native(dev->display.h_client, dev->display.rm_disp_ready && kms_display_has_physical(&dev->display),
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
	if (dev->display.rm_disp_ready && dev->display.h_client != 0 && dev->display.caps.bar1_phys != 0 &&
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
		st = kms_rm_alloc_sized(dev->display.h_client, NV_KMS_H_DEVICE, h_mem, 0x0040U,
					mp, sizeof(mp));
		if (st == 0) {
			u64 vram_size = aligned_size;
			u64 vram_off = 0;
			u32 pte_kind = block_linear ? dev->display.caps.generic_page_kind : 0U;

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
			entry->mem.bar1_phys = dev->display.caps.bar1_phys + vram_off;
			entry->mem.rm_mem_handle = h_mem;
			entry->mem.refcount = 1;

			if (nv_rs_modeset_gsp_register_mem(
				    dev->display.gpu_id, dev->display.h_client, NV_KMS_H_DEVICE,
				    h_mem, 0x0040U, vram_off, vram_size,
				    pte_kind, 0) == 0 &&
			    nv_rs_modeset_gsp_alloc_ctxdma(
				    dev->display.gpu_id, dev->display.h_client, NV_KMS_H_DEVICE,
				    NV_KMS_H_SUBDEVICE, h_ctx, h_mem, 0, 0,
				    vram_size - 1) == 0) {
				entry->mem.rm_ctxdma_handle = h_ctx;
				kms_display_bind_ctxdma(&dev->display, h_ctx);
			}

			mutex_lock(&nv_rs_kms_lock);
			list_add_tail(&entry->link, &dev->mem_list);
			mutex_unlock(&nv_rs_kms_lock);
			return &entry->mem;
		}
	}

	if (dev->display.rm_open && dev->display.caps.bar1_phys != 0 && !(flags & 1U)) {
		struct nv_rs_modeset_vram_alloc va;

		memset(&va, 0, sizeof(va));
		if (nv_rs_modeset_vram_alloc(dev->display.gpu_id, aligned_size, 65536ULL,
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

			if (dev->display.rm_disp_ready && dev->display.h_client != 0) {
				u32 slot = (u32)(hid & 0xffffU);
				u32 h_mem = NV_KMS_H_FB_MEM_BASE + slot;
				u32 h_ctx = NV_KMS_H_FB_CTX_BASE + slot;

				if (nv_rs_modeset_gsp_register_mem(
					    dev->display.gpu_id, dev->display.h_client, NV_KMS_H_DEVICE,
					    h_mem, 0x0040U, va.vram_offset, va.size,
					    va.pte_kind, 0) == 0) {
					entry->mem.rm_mem_handle = h_mem;
					if (nv_rs_modeset_gsp_alloc_ctxdma(
						    dev->display.gpu_id, dev->display.h_client, NV_KMS_H_DEVICE,
						    NV_KMS_H_SUBDEVICE, h_ctx, h_mem, 0, 0,
						    va.size - 1) == 0) {
						entry->mem.rm_ctxdma_handle = h_ctx;
						kms_display_bind_ctxdma(&dev->display, h_ctx);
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
 * so the imported memory object owns a real RM handle in `dev->display.h_client` and can
 * later be re-exported via `0x00003d05` (`EXPORT_OBJECT_TO_FD`) or bound to display. */
static struct nv_rs_kms_memory *kms_import_memory_fd(struct nv_rs_kms_device *dev,
						     u32 fd, u64 size, u8 is_vidmem)
{
	struct nv_rs_kms_mem_entry *entry;
	u64 hid, aligned_size;
	u32 slot, h_mem, h_dev, type_rm, st;
	u8 p[20];

	if (!dev || !dev->display.h_client || size == 0)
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
	st = kms_rm_control(dev->display.h_client, dev->display.h_client, 0x00003d06U, p, sizeof(p));
	if (st != 0)
		return NULL;

	entry = kzalloc(sizeof(*entry), GFP_KERNEL);
	if (!entry) {
		kms_rm_free(dev->display.h_client, NV_KMS_H_DEVICE, h_mem);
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
	if (!dev->display.h_client)
		return 0; /* Synthetic/guest mode without RM client. */
	if (!mem->rm_mem_handle)
		return -EINVAL; /* CPU-backed buffer has no RM memory handle to export via 0x3d05. */
	memset(p, 0, sizeof(p));
	memcpy(p + 0x00, &type_rm, 4);
	memcpy(p + 0x04, &h_dev, 4);
	memcpy(p + 0x08, &h_dev, 4);
	memcpy(p + 0x0c, &mem->rm_mem_handle, 4);
	memcpy(p + 0x10, &fd, 4);
	st = kms_rm_control(dev->display.h_client, dev->display.h_client, 0x00003d05U, p, sizeof(p));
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
static int kms_commit_head(struct nv_rs_kms_device *dev,
			   const struct nv_rs_kms_head_commit *commit)
{
	if (!dev || !commit || commit->head >= dev->display.num_heads)
		return -EINVAL;

	mutex_lock(&nv_rs_kms_lock);
	kms_vblank_record_flip(dev->vblank, commit->head, commit->dpy_id, commit->enable,
			       commit->mode.pixel_clock_khz, commit->mode.htotal, commit->mode.vtotal);
	kms_hw_commit_head_native(&dev->display, commit);
	mutex_unlock(&nv_rs_kms_lock);
	return 0;
}

static int kms_enable_vblank(struct nv_rs_kms_device *dev, u32 head)
{
	if (!dev || head >= dev->display.num_heads)
		return -EINVAL;
	return kms_vblank_enable_native(dev->vblank, head);
}

static void kms_disable_vblank(struct nv_rs_kms_device *dev, u32 head)
{
	if (dev && head < dev->display.num_heads)
		kms_vblank_disable_native(dev->vblank, head);
}

static int kms_get_crc32(struct nv_rs_kms_device *dev, u32 head,
			 u32 *comp_crc, u32 *rg_crc, u32 *out_crc)
{
	if (!dev || head >= dev->display.num_heads)
		return -EINVAL;
	return kms_vblank_get_crc_native(dev->vblank, head, comp_crc, rg_crc, out_crc);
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
	return kms_semsurf_import_client(dev ? dev->display.h_client : 0, rm_client, rm_object, size);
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
