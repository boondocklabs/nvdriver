// SPDX-License-Identifier: MIT

//! GEM backing ownership, virtual mappings, and PRIME operations.

#[cfg(target_arch = "aarch64")]
#[path = "../nvidia/arm64_page_protection.rs"]
mod arm64_page_protection;

#[allow(dead_code)]
#[path = "../common/bar1.rs"]
mod bar1;
#[path = "../nvidia/page_cache.rs"]
mod page_cache;
use page_cache::PageCache;

#[path = "../nvidia/page_ref.rs"]
mod page_ref;

#[path = "drm_framebuffer_native.rs"]
pub(crate) mod framebuffer;

use core::{
    ffi::c_void,
    mem::size_of,
    pin::Pin,
    ptr,
    sync::atomic::{AtomicBool, AtomicI64, AtomicPtr, AtomicU64, AtomicUsize, AtomicU32, Ordering},
};
use kernel::{bindings as b, static_lock_class};

use super::atomic::Device;

// This prefix shares its layout with the memory object owned by NVKMS.
#[repr(C)]
pub(super) struct Memory {
    handle_id: u64,
    pub(super) size: u64,
    page_count: u32,
    block_linear: u8,
    compressible: u8,
    pub(super) is_vidmem: u8,
    no_scanout: u8,
    vram_offset: u64,
    vram_token: u64,
    bar1_phys: u64,
    rm_mem_handle: u32,
    rm_ctxdma_handle: u32,
    pages: *mut *mut b::page,
    cpu_cache: PageCache,
    pub(super) bar1_gate: AtomicU32,
    kmap_addr: AtomicPtr<c_void>,
}

#[repr(C)]
pub(super) struct Gem {
    pub(super) base: b::drm_gem_object,
    pub(super) device: *mut Device,
    next: *mut Gem,
    // Zero-initialized, protected by BAR1_FAULTS.
    fault_next: *mut Gem,
    fault_linked: bool,
    detached: bool,
    pub(super) host_pages: bool,
    pub(super) kind: u32,
    pub(super) memory: *mut Memory,
    // Immutable per-import layout. An aliased NVKMS allocation can be
    // imported by two clients with different private surface parameters.
    surface: Option<framebuffer::ImportLayout>,
    user_pages: *mut *mut b::page,
    user_pages_count: usize,
    pinned_mm: *mut b::mm_struct,
    import_sgt: *mut b::sg_table,
    fbdev_client: bool,
    fbdev_maps: AtomicUsize,
    scanout_sgt: *mut b::sg_table,
    pub(super) semsurf: *mut c_void,
    pub(super) fence_ctx_id: u64,
    pub(super) fence_sem_index: u64,
    pub(super) signals: super::sync::SignalQueue,
    fence_lifecycle: b::mutex,
    open_fence_handles: u32,
    pub(super) fence_closing: AtomicBool,
    fence_generation: AtomicU64,
}

const FORCE_SYSMEM: u32 = 1 << 31;
const NVKMS: u32 = 0;
const DMABUF: u32 = 1;
const USERMEMORY: u32 = 2;
pub(super) const FENCE_CTX: u32 = 3;
pub(super) const PRIME_FENCE_CTX: u32 = 4;

const EINVAL: i32 = -(b::EINVAL as i32);
const ENODEV: i32 = -(b::ENODEV as i32);
const ENOMEM: i32 = -(b::ENOMEM as i32);
const EOPNOTSUPP: i32 = -(b::EOPNOTSUPP as i32);

fn is_fence_context(kind: u32) -> bool {
    matches!(kind, FENCE_CTX | PRIME_FENCE_CTX)
}

pub(super) struct FenceContextLock(*mut Gem);

impl FenceContextLock {
    unsafe fn lock(gem: *mut Gem) -> Self {
        unsafe { b::mutex_lock(&raw mut (*gem).fence_lifecycle) };
        Self(gem)
    }

    pub(super) unsafe fn active(gem: *mut Gem) -> Result<Self, i32> {
        unsafe {
            let generation = (*gem).fence_generation.load(Ordering::Acquire);
            let guard = Self::lock(gem);
            if (*gem).fence_closing.load(Ordering::Acquire)
                || generation != (*gem).fence_generation.load(Ordering::Acquire)
            {
                return Err(ENODEV);
            }
            Ok(guard)
        }
    }
}

impl Drop for FenceContextLock {
    fn drop(&mut self) {
        unsafe { b::mutex_unlock(&raw mut (*self.0).fence_lifecycle) };
    }
}

unsafe extern "C" fn fence_handle_open(obj: *mut b::drm_gem_object, _: *mut b::drm_file) -> i32 {
    unsafe {
        let gem = obj.cast::<Gem>();
        if !is_fence_context((*gem).kind) {
            return 0;
        }
        let Ok(_access) = DeviceAccess::enter((*obj).dev) else { return ENODEV };
        let _guard = FenceContextLock::lock(gem);
        let Some(next) = (*gem).open_fence_handles.checked_add(1) else {
            return -(b::EMFILE as i32);
        };
        if (*gem).open_fence_handles == 0 {
            (*gem).fence_generation.fetch_add(1, Ordering::AcqRel);
            (*gem).fence_closing.store(false, Ordering::Release);
        }
        (*gem).open_fence_handles = next;
        0
    }
}

unsafe extern "C" fn fence_handle_close(obj: *mut b::drm_gem_object, _: *mut b::drm_file) {
    unsafe {
        let gem = obj.cast::<Gem>();
        if !is_fence_context((*gem).kind) {
            return;
        }
        let _guard = FenceContextLock::lock(gem);
        if (*gem).open_fence_handles == 0 {
            return;
        }
        (*gem).open_fence_handles -= 1;
        if (*gem).open_fence_handles != 0 {
            return;
        }
        (*gem).fence_closing.store(true, Ordering::Release);
        if (*gem).kind == FENCE_CTX {
            super::sync::cancel_waits(gem);
        }
        super::fence::cancel_context(gem);
        let queue = super::nv_rs_drm_fence_workqueue();
        if !queue.is_null() {
            b::__flush_workqueue(queue);
        }
        if (*gem).kind == FENCE_CTX {
            super::sync::SignalQueue::take_error(&raw mut (*gem).signals);
        }
    }
}

pub(super) fn err_ptr<T>(errno: i32) -> *mut T {
    ptr::without_provenance_mut(errno as isize as usize)
}

kernel::sync::global_lock! {
    unsafe(uninit) static TRACKING: Mutex<()> = ();
}

pub(super) unsafe fn init_tracking() {
    // SAFETY: called once before registry callbacks publish any DRM device.
    unsafe {
        TRACKING.init();
        BAR1_FAULTS.init();
    }
}

// TRACKING protects each device list. A final put unlinks and releases
// its KMS resources before the removal task can observe an empty list.
unsafe fn unlink(gem: *mut Gem) {
    unsafe {
        let mut link = &raw mut (*(*gem).device).gems;
        while !(*link).is_null() {
            if *link == gem {
                *link = (*gem).next;
                return;
            }
            link = &raw mut (**link).next;
        }
    }
}

unsafe fn release_gpu(gem: *mut Gem, kms: *mut c_void, removing: bool) {
    unsafe {
        // Both detach_device and final release exclude new BAR1 faults.
        if (*gem).kind == NVKMS && !(*gem).host_pages {
            let mut faults = BAR1_FAULTS.lock();
            if (*gem).fault_linked {
                faults.remove(|g| g == gem);
            }
        }
        // Last put or drm_dev_unplug excludes new vmap calls. The TTM
        // helper releases its transient BAR1 borrow immediately after each
        // blit. vunmap needs neither TRACKING nor a live DRM device.
        if (*gem).fbdev_client {
            while (*gem).fbdev_maps.load(Ordering::Acquire) != 0 {
                b::msleep(1);
            }
        }
        if !(*gem).scanout_sgt.is_null() {
            free_scanout_sgt((*gem).device, (*gem).scanout_sgt);
            (*gem).scanout_sgt = ptr::null_mut();
        }
        let memory = (*gem).memory;
        if !memory.is_null() {
            if removing && (*gem).host_pages {
                (super::ops().disown_memory)(kms, memory);
            } else {
                (super::ops().free_memory)(kms, memory);
                (*gem).memory = ptr::null_mut();
            }
        }
        if !(*gem).semsurf.is_null() {
            (super::ops().semsurf_destroy)(kms, (*gem).semsurf);
            (*gem).semsurf = ptr::null_mut();
        }
    }
}

// Called after DRM unplug and KMS reader drain. Pin one GEM at a time
// so neither mmap locks nor fence callbacks run under TRACKING.
pub(super) unsafe fn detach_device(device: *mut Device) {
    unsafe {
        // drm_dev_unplug has stopped new exports. Drain peers before
        // dropping even one KMS allocation, including orphaned GEMs.
        if !(*device).pci.is_null() {
            nv_rs_dmabuf_revoke_gem((*device).pci);
        }
        let kms = (*device).kms;
        loop {
            let gem = {
                let guard = TRACKING.lock();
                let gem = (*device).gems;
                if gem.is_null() {
                    (*device).kms = ptr::null_mut();
                    break;
                }
                if !super::fence::try_get(&raw mut (*gem).base.refcount.refcount) {
                    // A final put is waiting to unlink this object.
                    drop(guard);
                    b::msleep(1);
                    continue;
                }
                unlink(gem);
                gem
            };
            let _pin = GemRef(gem);
            if (*gem).kind == FENCE_CTX {
                let _guard = FenceContextLock::lock(gem);
                (*gem).fence_closing.store(true, Ordering::Release);
                super::sync::cancel_waits(gem);
                super::fence::remove_context(gem);
                let queue = super::nv_rs_drm_fence_workqueue();
                if !queue.is_null() {
                    b::__flush_workqueue(queue);
                }
            }
            if !(*gem).memory.is_null() {
                let inode = (*(*device).dev).anon_inode;
                if !inode.is_null() && !(*inode).i_mapping.is_null() {
                    let start = (*gem).base.vma_node.vm_node.start << b::PAGE_SHIFT;
                    b::unmap_mapping_range((*inode).i_mapping, start as i64, (*gem).base.size as i64, 1);
                }
            }
            release_gpu(gem, kms, true);
            (*gem).detached = true;
        }
        if !kms.is_null() {
            (super::ops().close_device)(kms);
        }
    }
}

unsafe extern "C" fn nv_rs_gem_free_object(obj: *mut b::drm_gem_object) {
    // The last GEM reference owns its backing and the DRM device reference.
    unsafe {
        let gem = obj.cast::<Gem>();
        let dev = (*obj).dev;
        {
            let _tracking = TRACKING.lock();
            if (*gem).detached {
                if !(*gem).memory.is_null() {
                    (super::ops().free_memory)(ptr::null_mut(), (*gem).memory);
                }
            } else {
                unlink(gem);
                release_gpu(gem, (*(*gem).device).kms, false);
            }
        }
        match (*gem).kind {
            DMABUF => b::drm_prime_gem_destroy(obj, (*gem).import_sgt),
            USERMEMORY if !(*gem).user_pages.is_null() => {
                let count = (*gem).user_pages_count;
                b::unpin_user_pages((*gem).user_pages, count);
                b::kvfree((*gem).user_pages.cast());
                let mm = (*gem).pinned_mm;
                if !mm.is_null() {
                    AtomicI64::from_ptr(pinned_vm(mm)).fetch_sub(count as i64, Ordering::Relaxed);
                    b::mmdrop(mm);
                }
            }
            _ => {}
        }

        if (*gem).kind == FENCE_CTX {
            super::sync::SignalQueue::destroy(&raw mut (*gem).signals);
        }
        if is_fence_context((*gem).kind) {
            b::mutex_destroy(&raw mut (*gem).fence_lifecycle);
        }
        b::drm_gem_object_release(obj);
        b::kfree(gem.cast());
        b::drm_dev_put(dev);
    }
}

// PRIME calls pin at attachment. Reject an inaccessible backing before
// an importer can accept the buffer and submit work against it.
/// The GEM reference pins host pages until final put. host_pages is fixed
/// before publication, so after unplug we can check it without touching a
/// video memory pointer that release_gpu may already be clearing.
unsafe fn enter_backing(obj: *mut b::drm_gem_object) -> Result<Option<DeviceAccess>, i32> {
    let gem = obj.cast::<Gem>();
    // SAFETY: DRM holds the GEM object for the duration of the callback.
    unsafe {
        match DeviceAccess::enter((*obj).dev) {
            Ok(access) => Ok(Some(access)),
            Err(_) if (*gem).kind == NVKMS && (*gem).host_pages => Ok(None),
            Err(errno) => Err(errno),
        }
    }
}

unsafe extern "C" fn gem_pin(obj: *mut b::drm_gem_object) -> i32 {
    unsafe {
        let gem = obj.cast::<Gem>();
        match (*gem).kind {
            USERMEMORY if !(*gem).user_pages.is_null() => 0,
            NVKMS => {
                let Ok(_access) = enter_backing(obj) else { return ENODEV };
                let memory = (*gem).memory;
                if memory.is_null() {
                    ENODEV
                } else if (*memory).pages.is_null() {
                    EOPNOTSUPP
                } else {
                    0
                }
            }
            _ => EINVAL,
        }
    }
}

unsafe extern "C" fn nv_rs_gem_get_sg_table(obj: *mut b::drm_gem_object) -> *mut b::sg_table {
    // DRM holds the object alive while the callback runs.
    unsafe {
        let gem = obj.cast::<Gem>();
        if (*gem).kind == NVKMS {
            let Ok(_access) = enter_backing(obj) else { return err_ptr(ENODEV) };
            let memory = (*gem).memory;
            if memory.is_null() {
                return err_ptr(ENODEV);
            }
            if !(*memory).pages.is_null() {
                return b::drm_prime_pages_to_sg((*obj).dev, (*memory).pages, (*memory).page_count);
            }
            if (*memory).is_vidmem != 0 {
                return err_ptr(EOPNOTSUPP);
            }
        }
        if (*gem).kind == USERMEMORY && !(*gem).user_pages.is_null() {
            return b::drm_prime_pages_to_sg(
                (*obj).dev,
                (*gem).user_pages,
                (*gem).user_pages_count as u32,
            );
        }
        err_ptr(EINVAL)
    }
}

pub(super) unsafe fn init_object(
    device: *mut Device,
    size: usize,
    kind: u32,
    memory: *mut Memory,
    import_sgt: *mut b::sg_table,
) -> Result<*mut Gem, i32> {
    // GEM initializes this allocation before publication to DRM or userspace.
    unsafe {
        let gem =
            b::__kmalloc_noprof(size_of::<Gem>(), b::GFP_KERNEL | b::__GFP_ZERO).cast::<Gem>();
        if gem.is_null() {
            return Err(ENOMEM);
        }
        (&raw mut (*gem).fbdev_maps).write(AtomicUsize::new(0));
        (*gem).device = device;
        (*gem).kind = kind;
        (*gem).memory = memory;
        (*gem).surface = None;
        (*gem).host_pages = !memory.is_null() && (*memory).is_vidmem == 0 && !(*memory).pages.is_null();
        (*gem).import_sgt = import_sgt;
        (*gem).base.funcs = &raw const GEM_OBJECT_FUNCS.0;
        let dev = (*device).dev;
        let ret = b::drm_gem_object_init(dev, &raw mut (*gem).base, size);
        if ret != 0 {
            b::kfree(gem.cast());
            return Err(ret);
        }
        if is_fence_context(kind) {
            b::__mutex_init(
                &raw mut (*gem).fence_lifecycle,
                c"nv_rs_drm_fence_lifecycle".as_ptr().cast(),
                static_lock_class!().as_ptr(),
            );
            (&raw mut (*gem).fence_closing).write(AtomicBool::new(true));
            (&raw mut (*gem).fence_generation).write(AtomicU64::new(0));
        }
        b::drm_dev_get(dev);
        let _tracking = TRACKING.lock();
        (*gem).next = (*device).gems;
        (*device).gems = gem;
        Ok(gem)
    }
}

const TO_DEVICE: b::dma_data_direction = b::dma_data_direction::DMA_TO_DEVICE;

unsafe fn free_scanout_sgt(device: *mut Device, table: *mut b::sg_table) {
    // SAFETY: The GEM owns the table and the DRM device pins the PCI parent.
    unsafe {
        b::dma_unmap_sgtable(&raw mut (*(*device).pci).dev, table, TO_DEVICE, 0);
        b::sg_free_table(table);
        b::kfree(table.cast());
    }
}

unsafe fn map_scanout_sgt(device: *mut Device, memory: *mut Memory) -> Result<*mut b::sg_table, i32> {
    // SAFETY: The caller owns the page backing until the DMA mapping
    // is destroyed. C97E and later require a single nonzero DMA base.
    unsafe {
        if (*device).pci.is_null() || (*memory).pages.is_null() {
            return Err(ENOMEM);
        }
        let table = b::drm_prime_pages_to_sg((*device).dev, (*memory).pages, (*memory).page_count);
        if table.is_null() {
            return Err(ENOMEM);
        }
        if table.addr() >= usize::MAX - 4094 {
            return Err(table.addr() as i32);
        }
        let result = b::dma_map_sgtable(&raw mut (*(*device).pci).dev, table, TO_DEVICE, 0);
        if result != 0 {
            b::sg_free_table(table);
            b::kfree(table.cast());
            return Err(result);
        }
        let segment = (*table).sgl;
        if (*table).nents != 1 || segment.is_null() || (*segment).dma_address == 0
            || u64::from((*segment).dma_length) < (*memory).size
        {
            free_scanout_sgt(device, table);
            return Err(ENOMEM);
        }
        Ok(table)
    }
}

unsafe fn nv_rs_gem_create_nvkms(
    device: *mut Device,
    size: u64,
    block_linear: u8,
    compressible: u8,
    flags: u32,
) -> *mut Gem {
    unsafe {
        let kms_dev = (*device).kms;
        if kms_dev.is_null() {
            return err_ptr(ENODEV);
        }
        let memory = (super::ops().alloc_memory)(kms_dev, size, block_linear, compressible, flags);
        if memory.is_null() {
            return err_ptr(ENOMEM);
        }
        let mut scanout = ptr::null_mut();
        if flags & FORCE_SYSMEM != 0 && (*memory).is_vidmem == 0 && (*memory).no_scanout == 0 {
            let caps = &(*device).caps;
            if caps.display_present != 0 && caps.window_channel_class >= 0xc97e {
                match map_scanout_sgt(device, memory) {
                    Ok(table) => scanout = table,
                    Err(error) => {
                        (super::ops().free_memory)(kms_dev, memory);
                        return err_ptr(error);
                    }
                }
            } else if caps.display_present != 0 && caps.window_channel_class != 0
                && (*memory).rm_ctxdma_handle == 0
            {
                // Earlier windows cannot use a raw host DMA address.
                (super::ops().free_memory)(kms_dev, memory);
                return err_ptr(ENOMEM);
            }
        }
        match init_object(
            device,
            (*memory).size as usize,
            NVKMS,
            memory,
            ptr::null_mut(),
        ) {
            Ok(gem) => {
                (*gem).scanout_sgt = scanout;
                gem
            }
            Err(ret) => {
                if !scanout.is_null() {
                    free_scanout_sgt(device, scanout);
                }
                (super::ops().free_memory)(kms_dev, memory);
                err_ptr(ret)
            }
        }
    }
}

pub(super) unsafe extern "C" fn nv_rs_gem_prime_import_sg_table(
    dev: *mut b::drm_device,
    attach: *mut b::dma_buf_attachment,
    sgt: *mut b::sg_table,
) -> *mut b::drm_gem_object {
    unsafe {
        let device = (*dev).dev_private.cast::<Device>();
        let Ok(_access) = DeviceAccess::enter(dev) else { return err_ptr(ENODEV) };
        let size = (*(*attach).dmabuf).size as usize;
        match init_object(device, size, DMABUF, ptr::null_mut(), sgt) {
            Ok(gem) => gem.cast(),
            Err(ret) => err_ptr(ret),
        }
    }
}

// PAGE_KERNEL on x86-64, including the boot-time encryption and PTE masks.
#[cfg(target_arch = "x86_64")]
fn kernel_page_protection() -> b::pgprot_t {
    const FLAGS: usize = (1 << b::_PAGE_BIT_PRESENT)
        | (1 << b::_PAGE_BIT_RW)
        | (1 << b::_PAGE_BIT_ACCESSED)
        | (1 << b::_PAGE_BIT_DIRTY)
        | (1 << b::_PAGE_BIT_NX)
        | (1 << b::_PAGE_BIT_GLOBAL);
    b::pgprot_t {
        pgprot: unsafe {
            (FLAGS | (ptr::read_volatile(&raw const b::sme_me_mask) as usize))
                & ptr::read_volatile(&raw const b::__default_kernel_pte_mask)
        },
    }
}

#[cfg(target_arch = "aarch64")]
use arm64_page_protection::kernel_page as kernel_page_protection;

#[cfg(target_arch = "x86_64")]
unsafe fn io_map_wc(physical: u64, size: usize) -> *mut c_void {
    unsafe { b::ioremap_wc(physical, size) }
}

#[cfg(target_arch = "aarch64")]
use arm64_page_protection::ioremap_wc as io_map_wc;

#[cfg(target_arch = "x86_64")]
fn wc_io_protection(flags: b::vm_flags_t) -> (b::pgprot_t, b::pgprot_t) {
    let prot = unsafe { b::pgprot_writecombine(b::vm_get_page_prot(flags)) };
    // Linux io_remap_pfn_range clears the encryption bit for I/O.
    let encryption = unsafe { ptr::read_volatile(&raw const b::sme_me_mask) as usize };
    (
        prot,
        b::pgprot_t {
            pgprot: prot.pgprot & !encryption,
        },
    )
}

#[cfg(target_arch = "aarch64")]
fn wc_io_protection(flags: b::vm_flags_t) -> (b::pgprot_t, b::pgprot_t) {
    let prot = unsafe { b::vm_get_page_prot(flags) };
    let prot = arm64_page_protection::with_memory_type(prot, b::MT_NORMAL_NC);
    (prot, arm64_page_protection::for_io_remap(prot))
}

// Bindgen leaves vmap undeclared and treats some page internals as opaque.
#[allow(improper_ctypes)]
unsafe extern "C" {
    fn vmap(pages: *mut *mut b::page, count: u32, flags: usize, prot: b::pgprot_t) -> *mut c_void;
    fn vunmap(address: *mut c_void);
}

const _: () = assert!(core::mem::offset_of!(Memory, bar1_gate) == 68);

pub(super) use bar1::{pin as pin_bar1, unpin as unpin_bar1};

pub(super) unsafe fn map_memory(memory: *mut Memory) -> Result<(*mut c_void, bool), i32> {
    // All callers own a memory reference. The owner destroys the winning
    // mapping only after the last reference has been released.
    unsafe {
        let is_io = (*memory).is_vidmem != 0 && (*memory).bar1_phys != 0;
        if is_io && !bar1::user_access(&(*memory).bar1_gate) {
            return Err(ENODEV);
        }
        if !is_io && (*memory).pages.is_null() {
            return Err(EINVAL);
        }
        let cached = &*(&raw const (*memory).kmap_addr);
        let address = cached.load(Ordering::Acquire);
        if !address.is_null() {
            return Ok((address, is_io));
        }
        const VM_MAP: usize = 0x4;
        let mapped = if is_io {
            io_map_wc((*memory).bar1_phys, (*memory).size as usize)
        } else {
            vmap(
                (*memory).pages,
                (*memory).page_count,
                VM_MAP,
                (*memory).cpu_cache.apply(kernel_page_protection()),
            )
        };
        if mapped.is_null() {
            return Err(ENOMEM);
        }
        match cached.compare_exchange(ptr::null_mut(), mapped, Ordering::AcqRel, Ordering::Acquire)
        {
            Ok(_) => Ok((mapped, is_io)),
            Err(address) => {
                if is_io {
                    b::iounmap(mapped);
                } else {
                    vunmap(mapped);
                }
                Ok((address, is_io))
            }
        }
    }
}

pub(super) unsafe fn mapped_address(memory: *const Memory) -> *mut c_void {
    unsafe { (*memory).kmap_addr.load(Ordering::Acquire) }
}

unsafe extern "C" fn gem_vmap(obj: *mut b::drm_gem_object, map: *mut b::iosys_map) -> i32 {
    unsafe {
        let gem = obj.cast::<Gem>();
        let Ok(_access) = enter_backing(obj) else { return ENODEV };
        if (*gem).kind != NVKMS {
            return EINVAL;
        }
        let memory = (*gem).memory;
        if memory.is_null() {
            return ENODEV;
        }
        // Only drm_fbdev_ttm pairs each kernel BAR1 borrow with an
        // immediate vunmap. Other clients can hold it across removal.
        if (*memory).is_vidmem != 0 && !(*gem).fbdev_client {
            return EOPNOTSUPP;
        }
        let (address, is_io) = match map_memory(memory) {
            Ok(mapping) => mapping,
            Err(errno) => return errno,
        };
        if is_io {
            if !pin_bar1(&(*memory).bar1_gate) {
                return ENODEV;
            }
            // The shared BAR1 count bounds this per-GEM count.
            (*gem).fbdev_maps.fetch_add(1, Ordering::AcqRel);
        }
        (*map).__bindgen_anon_1.vaddr = address;
        (*map).is_iomem = is_io;
        0
    }
}

unsafe extern "C" fn gem_vunmap(obj: *mut b::drm_gem_object, map: *mut b::iosys_map) {
    // SAFETY: The caller still holds a GEM reference. Release the BAR1
    // borrow only after the last access, even if unplug has already begun.
    unsafe {
        let borrowed = (*map).is_iomem;
        (*map).__bindgen_anon_1.vaddr = ptr::null_mut();
        (*map).is_iomem = false;
        if borrowed {
            let gem = obj.cast::<Gem>();
            // release_gpu waits for fbdev_maps before detaching memory.
            unpin_bar1(&(*(*gem).memory).bar1_gate);
            (*gem).fbdev_maps.fetch_sub(1, Ordering::Release);
        }
    }
}

unsafe extern "C" fn gem_fault(fault: *mut b::vm_fault) -> b::vm_fault_t {
    unsafe {
        let vma = (*fault).__bindgen_anon_1.vma;
        let obj = (*vma).vm_private_data.cast::<b::drm_gem_object>();
        let Ok(_access) = DeviceAccess::enter((*obj).dev) else { return b::vm_fault_reason_VM_FAULT_SIGBUS };
        let gem = obj.cast::<Gem>();
        let offset = (*fault)
            .__bindgen_anon_1
            .pgoff
            .wrapping_sub((*obj).vma_node.vm_node.start as usize);

        let memory = (*gem).memory;
        if (*gem).kind == NVKMS && !memory.is_null() && (*memory).is_vidmem != 0 {
            if offset >= (*memory).page_count as usize || (*memory).bar1_phys == 0 {
                return b::vm_fault_reason_VM_FAULT_SIGBUS;
            }
            // Hold the sleepable mutex through PFN insertion. A concurrent
            // commit either sees this range or prevents the insertion.
            let mut faults = BAR1_FAULTS.lock();
            if !bar1::user_access(&(*memory).bar1_gate) {
                return b::vm_fault_reason_VM_FAULT_SIGBUS;
            }
            faults.track(gem);
            let (_, prot) = wc_io_protection((*vma).__bindgen_anon_2.vm_flags);
            let pfn = ((*memory).bar1_phys >> b::PAGE_SHIFT) as usize + offset;
            return b::vmf_insert_pfn_prot(vma, (*fault).__bindgen_anon_1.address, pfn, prot);
        }
        let (pages, count) = match (*gem).kind {
            NVKMS if !memory.is_null() => ((*memory).pages, (*memory).page_count as usize),
            USERMEMORY => ((*gem).user_pages, (*gem).user_pages_count),
            _ => return b::vm_fault_reason_VM_FAULT_SIGBUS,
        };
        if pages.is_null() || offset >= count {
            return b::vm_fault_reason_VM_FAULT_SIGBUS;
        }
        let page = pages.add(offset).read();
        if page.is_null() {
            return b::vm_fault_reason_VM_FAULT_SIGBUS;
        }
        let head = page_ref::compound_head(page);
        let Some(refcount) = page_ref::folio_refcount(head) else {
            return b::vm_fault_reason_VM_FAULT_SIGBUS;
        };
        refcount.fetch_add(1, Ordering::Relaxed);
        (*fault).page = page;
        0
    }
}

// One list entry per object with faulted BAR1 pages, regardless of how
// many VMAs were cloned, split or moved. No VMA pointer survives a fault.
struct Bar1Faults {
    head: *mut Gem,
}

// SAFETY: BAR1_FAULTS serializes insertion, invalidation, and final unlink.
// A GEM cannot lose its backing or DRM device before release_gpu unlinks it.
unsafe impl Send for Bar1Faults {}

kernel::sync::global_lock! {
    unsafe(uninit) static BAR1_FAULTS: Mutex<Bar1Faults> = Bar1Faults { head: ptr::null_mut() };
}

impl Bar1Faults {
    unsafe fn track(&mut self, gem: *mut Gem) {
        // SAFETY: caller holds a live GEM reference and DeviceAccess.
        unsafe {
            if !(*gem).fault_linked {
                (*gem).fault_next = self.head;
                (*gem).fault_linked = true;
                self.head = gem;
            }
        }
    }

    unsafe fn remove(&mut self, mut matches: impl FnMut(*mut Gem) -> bool) -> Option<*mut Gem> {
        let mut link = &raw mut self.head;
        // SAFETY: final unlink takes the same lock, keeping every link
        // live for this walk. The predicate never mutates the list.
        unsafe {
            while !(*link).is_null() {
                let gem = *link;
                if matches(gem) {
                    *link = (*gem).fault_next;
                    (*gem).fault_next = ptr::null_mut();
                    (*gem).fault_linked = false;
                    return Some(gem);
                }
                link = &raw mut (*gem).fault_next;
            }
        }
        None
    }

    fn take_gem(&mut self, gpu: u32) -> Option<GemRef> {
        // SAFETY: final release must unlink before freeing the object.
        // Retain the GEM itself to prevent reuse of its VMA offset while
        // the mutex is dropped. A zero refcount implies no remaining VMAs.
        unsafe {
            while let Some(gem) = self.remove(|g| (*(*g).device).gpu_id == gpu) {
                if super::fence::try_get(&raw mut (*gem).base.refcount.refcount) {
                    return Some(GemRef(gem));
                }
            }
        }
        None
    }
}

pub(super) fn zap_bar1(gpu: u32) {
    // Admission is already closed. Wait for any PFN insertion that won
    // the race, then release the mutex before unmap or the final put.
    let mut count = 0usize;
    loop {
        let gem = BAR1_FAULTS.lock().take_gem(gpu);
        let Some(gem) = gem else { break };
        // SAFETY: the GEM pins its offset, DRM device and address space.
        // All aliases use the same object-relative mapping offsets.
        unsafe {
            let obj = &raw const (*gem.0).base;
            let mapping = (*(*(*obj).dev).anon_inode).i_mapping;
            let start = (*obj).vma_node.vm_node.start << b::PAGE_SHIFT;
            b::unmap_mapping_range(mapping, start as i64, (*obj).size as i64, 1);
        }
        count += 1;
    }
    if count != 0 {
        kernel::pr_info!("nvidia_rs_drm: invalidated BAR1 mappings gpu={:#x} objects={}\n", gpu, count);
    }
}

struct VmOps(b::vm_operations_struct);

// Immutable for the lifetime of the module, shared by Linux DRM VMA callbacks.
unsafe impl Sync for VmOps {}

static GEM_VM_OPS: VmOps = VmOps(b::vm_operations_struct {
    fault: Some(gem_fault),
    open: Some(b::drm_gem_vm_open),
    close: Some(b::drm_gem_vm_close),
    // vm_operations_struct has no invalid zero-valued fields.
    ..unsafe { core::mem::zeroed() }
});

unsafe fn update_vma_flags(vma: *mut b::vm_area_struct, clear: usize, set: usize) -> usize {
    unsafe {
        // mmap owns mmap_lock for write. Preserve Linux's per-VMA reader
        // exclusion before changing flags, including the DMA-BUF delegate case.
        #[cfg(CONFIG_PER_VMA_LOCK)]
        if (*vma).vm_lock_seq != (*(*vma).vm_mm).__bindgen_anon_1.mm_lock_seq.sequence {
            b::__vma_start_write(vma, b::TASK_UNINTERRUPTIBLE as i32);
        }
        let flags = &raw mut (*vma).__bindgen_anon_2.vm_flags;
        let updated = (flags.read_volatile() & !clear) | set;
        flags.write_volatile(updated);
        updated
    }
}

unsafe extern "C" fn gem_mmap(obj: *mut b::drm_gem_object, vma: *mut b::vm_area_struct) -> i32 {
    unsafe {
        let Ok(_access) = DeviceAccess::enter((*obj).dev) else { return ENODEV };
        let gem = obj.cast::<Gem>();
        let attach = (*obj).import_attach;
        if (*gem).kind == DMABUF && !attach.is_null() {
            let dmabuf = (*attach).dmabuf;
            if !dmabuf.is_null() {
                let file = (*dmabuf).file;
                if !file.is_null() && (*(*file).f_op).mmap.is_some() {
                    (*vma).vm_pgoff = (*vma)
                        .vm_pgoff
                        .wrapping_sub((*obj).vma_node.vm_node.start as usize);
                    (*vma).vm_private_data = ptr::null_mut();
                    (*vma).vm_ops = ptr::null();
                    let result = b::dma_buf_mmap(dmabuf, vma, (*vma).vm_pgoff);
                    if result == 0 {
                        update_vma_flags(vma, 0, b::VM_DONTEXPAND);
                        // Release the reference acquired by drm_gem_mmap_obj.
                        put_object(obj);
                    }
                    return result;
                }
            }
        }

        if (*vma).__bindgen_anon_2.vm_flags & b::VM_SHARED == 0 {
            return EINVAL;
        }
        let cache = match (*gem).kind {
            NVKMS => {
                let memory = (*gem).memory;
                if memory.is_null() {
                    return EINVAL;
                }
                if (*memory).is_vidmem != 0 && (*memory).bar1_phys != 0 {
                    let bounds = (*vma).__bindgen_anon_1.__bindgen_anon_1;
                    let size = bounds.vm_end - bounds.vm_start;
                    let Some(relative) = (*vma)
                        .vm_pgoff
                        .checked_sub((*obj).vma_node.vm_node.start as usize)
                    else {
                        return EINVAL;
                    };
                    if relative as u64 > ((*memory).size >> b::PAGE_SHIFT) {
                        return EINVAL;
                    }
                    let offset = (relative as u64) << b::PAGE_SHIFT;
                    if size as u64 > (*memory).size - offset {
                        return EINVAL;
                    }
                    if !bar1::user_access(&(*memory).bar1_gate) {
                        return ENODEV;
                    }
                    // Keep the DRM object offset so suspend can revoke all
                    // mappings. Insert PFNs only in faults guarded by drm_dev_enter.
                    let flags = update_vma_flags(
                        vma, 0, b::VM_IO | b::VM_PFNMAP | b::VM_DONTEXPAND | b::VM_DONTDUMP,
                    );
                    (*vma).vm_page_prot = wc_io_protection(flags).0;
                    // x86 PAT can downgrade an unregistered PFN range to UC.
                    // Reuse the NVKMS memory's atomic WC mapping across GEMs.
                    // DeviceAccess excludes unplug until this mmap returns.
                    #[cfg(target_arch = "x86_64")]
                    if map_memory(memory).is_err() {
                        static WARNED: AtomicBool = AtomicBool::new(false);
                        if !WARNED.swap(true, Ordering::Relaxed) {
                            kernel::pr_warn!("nvidia_rs_drm: BAR1 write combining unavailable, framebuffer writes may be slow\n");
                        }
                    }
                    (*vma).vm_ops = &raw const GEM_VM_OPS.0;
                    return 0;
                }
                if (*memory).pages.is_null() {
                    return EINVAL;
                }
                (*memory).cpu_cache
            }
            USERMEMORY if !(*gem).user_pages.is_null() => PageCache::Cached,
            _ => return EINVAL,
        };
        (*vma).vm_ops = &raw const GEM_VM_OPS.0;
        let flags = update_vma_flags(vma, b::VM_PFNMAP, b::VM_DONTEXPAND | b::VM_DONTDUMP);
        (*vma).vm_page_prot = cache.apply(b::vm_get_page_prot(flags));
        0
    }
}

#[repr(transparent)]
struct ObjectFuncs(b::drm_gem_object_funcs);

// Linux only reads the callback table.
unsafe impl Sync for ObjectFuncs {}

unsafe extern "Rust" {
    fn nv_rs_dmabuf_export_gem(
        device: *mut b::pci_dev, physical: u64, size: u64, flags: i32,
        gem: *mut c_void, owner: *mut b::module, resv: *mut b::dma_resv,
        release: unsafe fn(*mut c_void),
    ) -> *mut b::dma_buf;
    fn nv_rs_dmabuf_import_gem(dmabuf: *mut b::dma_buf, owner: *mut b::module) -> *mut c_void;
    fn nv_rs_dmabuf_revoke_gem(device: *mut b::pci_dev);
}

unsafe fn release_prime_gem(private: *mut c_void) {
    // SAFETY: The exporter consumes one GEM reference on success.
    unsafe { put_object(private.cast()) };
}

pub(super) unsafe extern "C" fn gem_prime_import(
    dev: *mut b::drm_device, dmabuf: *mut b::dma_buf,
) -> *mut b::drm_gem_object {
    // SAFETY: Linux pins the DMA-BUF through import. Only the matching
    // exporter and module can lend their original object to this call.
    unsafe {
        let Ok(_access) = DeviceAccess::enter(dev) else { return err_ptr(ENODEV) };
        let obj = nv_rs_dmabuf_import_gem(dmabuf, &raw mut b::__this_module)
            .cast::<b::drm_gem_object>();
        if !obj.is_null() && (*obj).dev == dev {
            if !super::fence::try_get(&raw mut (*obj).refcount.refcount) {
                return err_ptr(ENODEV);
            }
            return obj;
        }
        super::drm_ext::drm_gem_prime_import(dev, dmabuf)
    }
}

unsafe fn export_vidmem(
    obj: *mut b::drm_gem_object, memory: *mut Memory, flags: i32,
) -> *mut b::dma_buf {
    let gem = obj.cast::<Gem>();
    // SAFETY: The caller holds a DRM reference and DeviceAccess until
    // the DMA-BUF registry owns the object or registration has failed.
    unsafe {
        let dev = (*gem).device;
        if dev.is_null() || (*dev).pci.is_null() || (*memory).bar1_phys == 0
            || !bar1::peer_access(&(*memory).bar1_gate)
        {
            return err_ptr(ENODEV);
        }
        let rc = b::drm_gem_create_mmap_offset(obj);
        if rc != 0 {
            return err_ptr(rc);
        }
        if !super::fence::try_get(&raw mut (*obj).refcount.refcount) {
            return err_ptr(ENODEV);
        }
        let held = GemRef(gem);
        let buf = nv_rs_dmabuf_export_gem(
            (*dev).pci, (*memory).bar1_phys, (*obj).size as u64, flags,
            obj.cast(), &raw mut b::__this_module, (*obj).resv, release_prime_gem,
        );
        if !buf.is_null() && !(-4095..0).contains(&(buf.addr() as isize)) {
            core::mem::forget(held);
        }
        buf
    }
}

unsafe extern "C" fn gem_export(obj: *mut b::drm_gem_object, flags: i32) -> *mut b::dma_buf {
    // SAFETY: DRM owns a reference. Keep the transient-vmap contract
    // private to the registered fbdev client.
    unsafe {
        if (*obj.cast::<Gem>()).fbdev_client {
            return err_ptr(EOPNOTSUPP);
        }
        let gem = obj.cast::<Gem>();
        if (*gem).kind == NVKMS {
            let Ok(_access) = DeviceAccess::enter((*obj).dev) else { return err_ptr(ENODEV) };
            let memory = (*gem).memory;
            if !memory.is_null() && (*memory).is_vidmem != 0 && (*memory).pages.is_null() {
                return export_vidmem(obj, memory, flags);
            }
        }
        b::drm_gem_prime_export(obj, flags)
    }
}

static GEM_OBJECT_FUNCS: ObjectFuncs = ObjectFuncs(b::drm_gem_object_funcs {
    free: Some(nv_rs_gem_free_object),
    open: Some(fence_handle_open),
    close: Some(fence_handle_close),
    export: Some(gem_export),
    pin: Some(gem_pin),
    get_sg_table: Some(nv_rs_gem_get_sg_table),
    vmap: Some(gem_vmap),
    vunmap: Some(gem_vunmap),
    mmap: Some(gem_mmap),
    vm_ops: &raw const GEM_VM_OPS.0,
    // The other optional callbacks are absent.
    ..unsafe { core::mem::zeroed() }
});

const EFAULT: i32 = -(b::EFAULT as i32);
const ENOENT: i32 = -(b::ENOENT as i32);

pub(super) struct DeviceAccess(i32);

impl DeviceAccess {
    pub(super) unsafe fn enter(dev: *mut b::drm_device) -> Result<Self, i32> {
        let mut index = 0;
        if unsafe { b::drm_dev_enter(dev, &mut index) } {
            Ok(Self(index))
        } else {
            Err(ENODEV)
        }
    }
}

impl Drop for DeviceAccess {
    fn drop(&mut self) {
        unsafe { b::drm_dev_exit(self.0) };
    }
}

pub(super) struct GemRef(pub(super) *mut Gem);

impl GemRef {
    pub(super) unsafe fn lookup(file: *mut b::drm_file, handle: u32) -> Result<Self, i32> {
        let object = unsafe { b::drm_gem_object_lookup(file, handle) };
        if object.is_null() {
            Err(ENOENT)
        } else {
            Ok(Self(object.cast()))
        }
    }

    unsafe fn from_allocation(result: *mut Gem) -> Result<Self, i32> {
        let status = result.addr() as isize;
        if (-4095..0).contains(&status) {
            Err(status as i32)
        } else {
            Ok(Self(result))
        }
    }

    pub(super) unsafe fn create_handle(&self, file: *mut b::drm_file, handle: *mut u32) -> i32 {
        unsafe { b::drm_gem_handle_create(file, self.0.cast(), handle) }
    }
}

impl Drop for GemRef {
    fn drop(&mut self) {
        unsafe { put_object(self.0.cast()) };
    }
}

pub(super) unsafe fn put_object(object: *mut b::drm_gem_object) {
    unsafe {
        let refs = &raw mut (*object).refcount;
        if b::refcount_dec_and_test(&raw mut (*refs).refcount) {
            b::drm_gem_object_free(refs);
        }
    }
}

fn ioctl_result(result: Result<i32, i32>) -> i32 {
    result.unwrap_or_else(|errno| errno)
}

#[repr(C)]
struct Allocate {
    handle: u32,
    block_linear: u8,
    compressible: u8,
    pad0: u16,
    size: u64,
    flags: u32,
    pad1: u32,
}

#[repr(C)]
struct Import {
    size: u64,
    params: u64,
    params_size: u64,
    handle: u32,
    pad: u32,
}

#[repr(C)]
struct ImportPages {
    size: u64,
    address: u64,
    handle: u32,
}

#[repr(C)]
struct Export {
    handle: u32,
    pad: u32,
    params: u64,
    params_size: u64,
}

#[repr(C)]
struct MapOffset {
    handle: u32,
    pad: u32,
    offset: u64,
}

#[repr(C)]
struct Identify {
    handle: u32,
    kind: u32,
}

unsafe extern "C" {
    fn nv_rs_drm_validate_gem_alloc_nvkms(
        modeset: u8,
        pad0: u16,
        pad1: u32,
        size: u64,
        page_size: u64,
        aligned_size: *mut u64,
    ) -> i32;
    fn nv_rs_drm_validate_gem_import_userspace(
        address: u64,
        size: u64,
        page_size: u64,
        count: *mut u64,
    ) -> i32;
}

pub(super) fn copy_user<const N: usize>(address: u64) -> Result<[u8; N], i32> {
    let mut data = [0; N];
    let missing = unsafe {
        b::copy_from_user(
            data.as_mut_ptr().cast(),
            ptr::without_provenance(address as usize),
            N,
        )
    };
    if missing == 0 {
        Ok(data)
    } else {
        Err(EFAULT)
    }
}

pub(super) unsafe extern "C" fn nv_rs_ioctl_gem_alloc_nvkms_memory(
    dev: *mut b::drm_device,
    data: *mut c_void,
    file: *mut b::drm_file,
) -> i32 {
    ioctl_result((|| unsafe {
        let _access = DeviceAccess::enter(dev)?;
        let p = &mut *data.cast::<Allocate>();
        let device = (*dev).dev_private.cast::<Device>();
        let modeset = super::nv_rs_drm_modeset_enabled();
        if !modeset || (*device).kms.is_null() {
            return Err(EOPNOTSUPP);
        }

        let mut size = 0;
        let ret = nv_rs_drm_validate_gem_alloc_nvkms(
            u8::from(modeset),
            p.pad0,
            p.pad1,
            p.size,
            b::PAGE_SIZE as u64,
            &mut size,
        );
        if ret != 0 {
            return Err(ret);
        }
        let gem = GemRef::from_allocation(nv_rs_gem_create_nvkms(
            device,
            size,
            p.block_linear,
            p.compressible,
            p.flags,
        ))?;
        let ret = gem.create_handle(file, &mut p.handle);
        if ret == 0 {
            // The allocation owns a reference through the reply. Report the
            // backing actually obtained, not the caller's compression hint.
            p.compressible = (*gem.0).memory.as_ref().map_or(0, |memory| memory.compressible);
        }
        Ok(ret)
    })())
}

pub(super) unsafe extern "C" fn nv_rs_ioctl_gem_import_nvkms_memory(
    dev: *mut b::drm_device,
    data: *mut c_void,
    file: *mut b::drm_file,
) -> i32 {
    ioctl_result((|| unsafe {
        let _access = DeviceAccess::enter(dev)?;
        super::atomic::kms_for_ioctls(dev)?;
        let p = &mut *data.cast::<Import>();
        let device = (*dev).dev_private.cast::<Device>();
        let kms_dev = (*device).kms;
        if p.size == 0 {
            return Err(EINVAL);
        }

        let ops = super::ops();
        let mut memory = ptr::null_mut();
        let mut by_fd = false;
        let mut surface = None;
        if let Some(import_fd) = ops.import_memory_fd {
            if p.params != 0 && p.params_size == 28 {
                let raw = copy_user::<28>(p.params)?;
                let fd = u32::from_ne_bytes([raw[0], raw[1], raw[2], raw[3]]);
                surface = Some(framebuffer::ImportLayout::decode(&raw));
                memory = import_fd(kms_dev, fd, p.size, raw[0x18]);
                by_fd = true;
            }
        }
        if !by_fd {
            let id = if p.params != 0 && p.params_size >= 8 {
                u64::from_ne_bytes(copy_user::<8>(p.params)?)
            } else {
                0
            };
            memory = (ops.import_memory)(kms_dev, id, p.size);
        }
        if memory.is_null() {
            return Err(if by_fd { ENOMEM } else { ENOENT });
        }
        let object = match init_object(
            device,
            (*memory).size as usize,
            NVKMS,
            memory,
            ptr::null_mut(),
        ) {
            Ok(object) => object,
            Err(ret) => {
                (ops.free_memory)(kms_dev, memory);
                return Err(ret);
            }
        };
        (*object).surface = surface;
        Ok(GemRef(object).create_handle(file, &mut p.handle))
    })())
}

struct PinnedPages {
    mm: *mut b::mm_struct,
    pages: *mut *mut b::page,
    count: usize,
    pinned: usize,
}

unsafe fn pinned_vm(mm: *mut b::mm_struct) -> *mut i64 {
    unsafe { &raw mut (*mm).__bindgen_anon_1.pinned_vm.counter }
}

impl PinnedPages {
    unsafe fn new(task: *mut b::task_struct, address: u64, count: usize) -> Result<Self, i32> {
        unsafe {
            let mm = (*task).mm;
            let signal = (*task).signal;
            let count_i32 = i32::try_from(count).map_err(|_| EINVAL)?;
            let size = count.checked_mul(size_of::<*mut b::page>()).ok_or(ENOMEM)?;
            let maximum =
                ptr::read_volatile(&raw const (*signal).rlim[b::RLIMIT_MEMLOCK as usize].rlim_cur)
                    >> b::PAGE_SHIFT;
            let accounting = AtomicI64::from_ptr(pinned_vm(mm));
            let new_total = accounting
                .fetch_add(count as i64, Ordering::SeqCst)
                .wrapping_add(count as i64);
            let mut owned = Self {
                mm,
                pages: ptr::null_mut(),
                count,
                pinned: 0,
            };
            if new_total > maximum as i64 && !b::capable(b::CAP_IPC_LOCK as i32) {
                return Err(ENOMEM);
            }
            owned.pages = b::__kvmalloc_node_noprof(
                size,
                ptr::null_mut(),
                1,
                b::GFP_KERNEL | b::__GFP_ZERO,
                b::NUMA_NO_NODE,
            )
            .cast();
            if owned.pages.is_null() {
                return Err(ENOMEM);
            }
            let result = b::pin_user_pages_fast(
                address as usize,
                count_i32,
                b::FOLL_WRITE | b::FOLL_LONGTERM,
                owned.pages,
            );
            if result < 0 {
                return Err(result);
            }
            owned.pinned = result as usize;
            if owned.pinned != count {
                return Err(EFAULT);
            }
            Ok(owned)
        }
    }

    unsafe fn install(self, gem: *mut Gem) {
        unsafe {
            b::mmgrab(self.mm);
            (*gem).pinned_mm = self.mm;
            (*gem).user_pages = self.pages;
            (*gem).user_pages_count = self.count;
        }
        core::mem::forget(self);
    }
}

impl Drop for PinnedPages {
    fn drop(&mut self) {
        unsafe {
            if self.pinned > 0 {
                b::unpin_user_pages(self.pages, self.pinned);
            }
            b::kvfree(self.pages.cast());
            AtomicI64::from_ptr(pinned_vm(self.mm)).fetch_sub(self.count as i64, Ordering::Relaxed);
        }
    }
}

pub(super) unsafe extern "C" fn nv_rs_ioctl_gem_import_userspace_memory(
    dev: *mut b::drm_device,
    data: *mut c_void,
    file: *mut b::drm_file,
) -> i32 {
    ioctl_result((|| unsafe {
        let _access = DeviceAccess::enter(dev)?;
        let task = kernel::current!().as_ptr();
        if (*task).mm.is_null() {
            return Err(EINVAL);
        }
        let p = &mut *data.cast::<ImportPages>();
        let mut count = 0;
        let ret = nv_rs_drm_validate_gem_import_userspace(
            p.address,
            p.size,
            b::PAGE_SIZE as u64,
            &mut count,
        );
        if ret != 0 {
            return Err(ret);
        }
        let pages = PinnedPages::new(task, p.address, count as usize)?;
        let device = (*dev).dev_private.cast::<Device>();
        let gem = GemRef(init_object(
            device,
            p.size as usize,
            USERMEMORY,
            ptr::null_mut(),
            ptr::null_mut(),
        )?);
        pages.install(gem.0);
        Ok(gem.create_handle(file, &mut p.handle))
    })())
}

pub(super) unsafe extern "C" fn nv_rs_ioctl_gem_export_nvkms_memory(
    dev: *mut b::drm_device,
    data: *mut c_void,
    file: *mut b::drm_file,
) -> i32 {
    ioctl_result((|| unsafe {
        let _access = DeviceAccess::enter(dev)?;
        super::atomic::kms_for_ioctls(dev)?;
        let p = &*data.cast::<Export>();
        let gem = GemRef::lookup(file, p.handle)?;
        let memory = (*gem.0).memory;
        if (*gem.0).kind != NVKMS || memory.is_null() {
            return Err(EINVAL);
        }
        let device = (*dev).dev_private.cast::<Device>();
        let kms_dev = (*device).kms;
        let ops = super::ops();
        if p.params != 0 && p.params_size == 4 {
            let fd = u32::from_ne_bytes(copy_user::<4>(p.params)?);
            return Ok(ops
                .export_memory_fd
                .map_or(EOPNOTSUPP, |export_fd| export_fd(kms_dev, memory, fd)));
        }
        let mut id = 0;
        let ret = (ops.export_memory)(kms_dev, memory, &mut id);
        if ret == 0 && p.params != 0 && p.params_size >= 8 {
            let bytes = id.to_ne_bytes();
            let missing = b::copy_to_user(
                ptr::without_provenance_mut(p.params as usize),
                bytes.as_ptr().cast(),
                bytes.len(),
            );
            if missing != 0 {
                return Err(EFAULT);
            }
        }
        Ok(ret)
    })())
}

unsafe extern "C" fn release_exported_gem(private: *mut c_void) {
    unsafe { put_object(private.cast()) };
}

pub(super) unsafe extern "C" fn nv_rs_ioctl_gem_export_dmabuf_memory(
    dev: *mut b::drm_device,
    data: *mut c_void,
    file: *mut b::drm_file,
) -> i32 {
    ioctl_result((|| unsafe {
        let _access = DeviceAccess::enter(dev)?;
        super::atomic::kms_for_ioctls(dev).map_err(|_| EINVAL)?;
        let p = &*data.cast::<Export>();
        if p.pad != 0 {
            return Err(EINVAL);
        }
        let gem = GemRef::lookup(file, p.handle)?;
        let table = (*gem.0).import_sgt;
        let device = (*dev).dev_private.cast::<Device>();
        let object = gem.0.cast::<b::drm_gem_object>();
        let size = (*object).size as u64;
        if size == 0
            || size & (b::PAGE_SIZE as u64 - 1) != 0
            || (*gem.0).kind != DMABUF
            || p.params == 0
            || p.params_size != 4
            || (*device).kms.is_null()
            || table.is_null()
            || (*table).sgl.is_null()
        {
            return Err(EINVAL);
        }
        let fd = u32::from_ne_bytes(copy_user::<4>(p.params)?);
        let export = super::ops().export_dmabuf_sgt_fd.ok_or(EOPNOTSUPP)?;
        let owner = &raw mut b::__this_module;
        if !b::try_module_get(owner) {
            return Err(-(b::ENODEV as i32));
        }
        // The backend consumes the GEM reference and module pin on every path.
        core::mem::forget(gem);
        Ok(export(
            (*device).kms,
            table,
            size,
            fd,
            Some(release_exported_gem),
            object.cast(),
            owner,
        ))
    })())
}

pub(super) unsafe extern "C" fn nv_rs_ioctl_gem_map_offset(
    _dev: *mut b::drm_device,
    data: *mut c_void,
    file: *mut b::drm_file,
) -> i32 {
    ioctl_result((|| unsafe {
        let p = &mut *data.cast::<MapOffset>();
        let gem = GemRef::lookup(file, p.handle)?;
        let object = gem.0.cast::<b::drm_gem_object>();
        let ret = b::drm_gem_create_mmap_offset(object);
        if ret == 0 {
            p.offset = (*object).vma_node.vm_node.start << b::PAGE_SHIFT;
        }
        Ok(ret)
    })())
}

pub(super) unsafe extern "C" fn nv_rs_ioctl_gem_identify_object(
    dev: *mut b::drm_device,
    data: *mut c_void,
    file: *mut b::drm_file,
) -> i32 {
    ioctl_result((|| unsafe {
        let _access = DeviceAccess::enter(dev)?;
        super::atomic::kms_for_ioctls(dev)?;
        let p = &mut *data.cast::<Identify>();
        let gem = GemRef::lookup(file, p.handle)?;
        p.kind = match (*gem.0).kind {
            NVKMS => 0,
            DMABUF => 1,
            USERMEMORY => 2,
            _ => 0x7fff_ffff,
        };
        Ok(0)
    })())
}

#[cfg(CONFIG_DRM_FBDEV_EMULATION)]
unsafe fn fbdev_ttm_client(file: *mut b::drm_file, dev: *mut b::drm_device) -> bool {
    // SAFETY: drm_fbdev_ttm owns this file and its helper while creating
    // the buffer. The kernel-provided offset tracks both header layouts.
    unsafe {
        if file.is_null() || !(*file).filp.is_null() {
            return false;
        }
        let helper = ptr::read_volatile(&raw const (*dev).fb_helper);
        !helper.is_null() && ptr::read_volatile(
            helper.byte_add(super::drm_ext::NV_RS_FBDEV_CLIENT_FILE_OFFSET as usize)
                .cast::<*mut b::drm_file>(),
        ) == file
    }
}

fn needs_sysmem(memory: &Memory, window: Option<u32>) -> bool {
    // NVKMS publishes a BAR address only for the permanent static window.
    // A dynamic mapping requires a revocation cookie and is never published
    // by this allocator. A C97E host allocation needs the forced DMA setup.
    if memory.is_vidmem != 0 {
        memory.bar1_phys == 0
    } else {
        window.is_some_and(|class| class >= 0xc97e || memory.rm_ctxdma_handle == 0)
    }
}

unsafe fn dumb_buffer(device: *mut Device, size: u64, file: *mut b::drm_file) -> Result<GemRef, i32> {
    // SAFETY: The caller holds DeviceAccess until handle publication.
    unsafe {
        #[cfg(CONFIG_DRM_FBDEV_EMULATION)]
        let fbdev = fbdev_ttm_client(file, (*device).dev);
        #[cfg(not(CONFIG_DRM_FBDEV_EMULATION))]
        let fbdev = false;
        let allocate = |flags| GemRef::from_allocation(nv_rs_gem_create_nvkms(device, size, 0, 0, flags));
        if !fbdev {
            return allocate(if file.is_null() || (*file).filp.is_null() { FORCE_SYSMEM } else { 0 });
        }
        let caps = &(*device).caps;
        let window = (caps.display_present != 0 && caps.window_channel_class != 0)
            .then_some(caps.window_channel_class);
        let gem = match allocate(0) {
            Ok(gem) => {
                let memory = (*gem.0).memory.as_ref().ok_or(ENODEV)?;
                if needs_sysmem(memory, window) {
                    drop(gem);
                    allocate(FORCE_SYSMEM)?
                } else {
                    gem
                }
            }
            Err(ENOMEM) => allocate(FORCE_SYSMEM)?,
            Err(error) => return Err(error),
        };
        (*gem.0).fbdev_client = true;
        Ok(gem)
    }
}

pub(super) unsafe extern "C" fn nv_rs_dumb_create(
    file: *mut b::drm_file,
    dev: *mut b::drm_device,
    args: *mut b::drm_mode_create_dumb,
) -> i32 {
    ioctl_result((|| unsafe {
        let _access = DeviceAccess::enter(dev)?;
        let args = &mut *args;
        if args.width == 0 || args.height == 0 || args.bpp == 0 {
            return Err(EINVAL);
        }
        let pitch = (u64::from(args.width) * u64::from(args.bpp.div_ceil(8))).next_multiple_of(256);
        let frame_bytes = pitch.checked_mul(u64::from(args.height)).ok_or(EINVAL)?;
        let page_size = b::PAGE_SIZE as u64;
        let size = frame_bytes.checked_add(page_size - 1).ok_or(EINVAL)? & !(page_size - 1);
        let returned_pitch = u32::try_from(pitch).map_err(|_| EINVAL)?;
        let device = (*dev).dev_private.cast::<Device>();
        let gem = dumb_buffer(device, size, file)?;
        let ret = gem.create_handle(file, &mut args.handle);
        if ret == 0 {
            args.pitch = returned_pitch;
            args.size = size;
        }
        Ok(ret)
    })())
}

pub(super) unsafe fn scanout_backing(
    obj: *mut b::drm_gem_object,
) -> (*mut super::drm_ext::nv_rs_kms_memory, u64) {
    unsafe {
        let gem = obj.cast::<Gem>();
        if gem.is_null() {
            return (ptr::null_mut(), 0);
        }
        if (*gem).kind != DMABUF {
            let table = (*gem).scanout_sgt;
            let dma = if table.is_null() { 0 } else { (*(*table).sgl).dma_address };
            return ((*gem).memory.cast(), dma);
        }
        let table = (*gem).import_sgt;
        if table.is_null() || (*table).nents != 1 || (*table).sgl.is_null() {
            return (ptr::null_mut(), 0);
        }
        (ptr::null_mut(), (*(*table).sgl).dma_address)
    }
}
