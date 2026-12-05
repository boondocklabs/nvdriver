// SPDX-License-Identifier: MIT

//! GEM backing ownership, virtual mappings, and PRIME operations.

#[path = "../nvidia/page_ref.rs"]
mod page_ref;

use core::{
    ffi::c_void,
    mem::size_of,
    ptr,
    sync::atomic::{AtomicI64, AtomicPtr, Ordering},
};
use kernel::bindings as b;

// These structures share their layout with the remaining DRM backend and KMS ABI.
#[repr(C)]
pub(super) struct Device {
    link: b::list_head,
    dev: *mut b::drm_device,
    pdev: *mut b::pci_dev,
    platform_dev: *mut b::platform_device,
    kms_dev: *mut c_void,
}

#[repr(C)]
pub(super) struct Memory {
    handle_id: u64,
    size: u64,
    page_count: u32,
    block_linear: u8,
    compressible: u8,
    is_vidmem: u8,
    no_scanout: u8,
    vram_offset: u64,
    vram_token: u64,
    bar1_phys: u64,
    rm_mem_handle: u32,
    rm_ctxdma_handle: u32,
    pages: *mut *mut b::page,
    kmap_addr: AtomicPtr<c_void>,
}

#[repr(C)]
struct Gem {
    base: b::drm_gem_object,
    device: *mut Device,
    kind: u32,
    memory: *mut Memory,
    user_pages: *mut *mut b::page,
    user_pages_count: usize,
    pinned_mm: *mut b::mm_struct,
    import_sgt: *mut b::sg_table,
    semsurf: *mut c_void,
    fence_ctx_id: u64,
    fence_sem_index: u64,
    fence_seqno: b::atomic64_t,
}

const NVKMS: u32 = 0;
const DMABUF: u32 = 1;
const USERMEMORY: u32 = 2;
const FENCE_CTX: u32 = 3;
const PRIME_FENCE_CTX: u32 = 4;

const EINVAL: i32 = -(b::EINVAL as i32);
const ENODEV: i32 = -(b::ENODEV as i32);
const ENOMEM: i32 = -(b::ENOMEM as i32);
const EOPNOTSUPP: i32 = -(b::EOPNOTSUPP as i32);

fn err_ptr<T>(errno: i32) -> *mut T {
    ptr::without_provenance_mut(errno as isize as usize)
}

unsafe extern "C" fn nv_rs_gem_free_object(obj: *mut b::drm_gem_object) {
    // The last GEM reference owns its backing and the DRM device reference.
    unsafe {
        let gem = obj.cast::<Gem>();
        let dev = (*obj).dev;
        let kms_dev = (*(*gem).device).kms_dev;
        let memory = (*gem).memory;

        match (*gem).kind {
            NVKMS | PRIME_FENCE_CTX | DMABUF => {
                if !memory.is_null() && !kms_dev.is_null() {
                    (super::ops().free_memory)(kms_dev, memory);
                }
                if (*gem).kind == DMABUF {
                    b::drm_prime_gem_destroy(obj, (*gem).import_sgt);
                }
            }
            USERMEMORY if !(*gem).user_pages.is_null() => {
                let count = (*gem).user_pages_count;
                b::unpin_user_pages((*gem).user_pages, count);
                b::kvfree((*gem).user_pages.cast());
                let mm = (*gem).pinned_mm;
                if !mm.is_null() {
                    AtomicI64::from_ptr(&raw mut (*mm).__bindgen_anon_1.pinned_vm.counter)
                        .fetch_sub(count as i64, Ordering::Relaxed);
                    b::mmdrop(mm);
                }
            }
            FENCE_CTX if !(*gem).semsurf.is_null() && !kms_dev.is_null() => {
                (super::ops().semsurf_destroy)(kms_dev, (*gem).semsurf);
            }
            _ => {}
        }

        b::drm_gem_object_release(obj);
        b::kfree(gem.cast());
        b::drm_dev_put(dev);
    }
}

unsafe extern "C" fn nv_rs_gem_get_sg_table(obj: *mut b::drm_gem_object) -> *mut b::sg_table {
    // DRM holds the object alive while the callback runs.
    unsafe {
        let gem = obj.cast::<Gem>();
        let memory = (*gem).memory;
        if (*gem).kind == NVKMS && !memory.is_null() {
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

unsafe fn init_object(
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
        (*gem).device = device;
        (*gem).kind = kind;
        (*gem).memory = memory;
        (*gem).import_sgt = import_sgt;
        (*gem).base.funcs = &raw const nv_rs_gem_object_funcs.0;
        let dev = (*device).dev;
        let ret = b::drm_gem_object_init(dev, &raw mut (*gem).base, size);
        if ret != 0 {
            b::kfree(gem.cast());
            return Err(ret);
        }
        b::drm_dev_get(dev);
        Ok(gem)
    }
}

#[no_mangle]
unsafe extern "C" fn nv_rs_gem_create_nvkms(
    device: *mut Device,
    size: u64,
    block_linear: u8,
    compressible: u8,
    flags: u32,
) -> *mut Gem {
    unsafe {
        let kms_dev = (*device).kms_dev;
        if kms_dev.is_null() {
            return err_ptr(ENODEV);
        }
        let memory = (super::ops().alloc_memory)(kms_dev, size, block_linear, compressible, flags);
        if memory.is_null() {
            return err_ptr(ENOMEM);
        }
        match init_object(
            device,
            (*memory).size as usize,
            NVKMS,
            memory,
            ptr::null_mut(),
        ) {
            Ok(gem) => gem,
            Err(ret) => {
                (super::ops().free_memory)(kms_dev, memory);
                err_ptr(ret)
            }
        }
    }
}

#[no_mangle]
unsafe extern "C" fn nv_rs_gem_prime_import_sg_table(
    dev: *mut b::drm_device,
    attach: *mut b::dma_buf_attachment,
    sgt: *mut b::sg_table,
) -> *mut b::drm_gem_object {
    unsafe {
        let device = (*dev).dev_private.cast::<Device>();
        let size = (*(*attach).dmabuf).size as usize;
        match init_object(device, size, DMABUF, ptr::null_mut(), sgt) {
            Ok(gem) => gem.cast(),
            Err(ret) => err_ptr(ret),
        }
    }
}

// PAGE_KERNEL on x86-64, including the boot-time encryption and PTE masks.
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

// Bindgen leaves vmap undeclared and treats some page internals as opaque.
#[allow(improper_ctypes)]
unsafe extern "C" {
    fn vmap(pages: *mut *mut b::page, count: u32, flags: usize, prot: b::pgprot_t) -> *mut c_void;
    fn vunmap(address: *mut c_void);
}

unsafe fn map_memory(memory: *mut Memory) -> Result<(*mut c_void, bool), i32> {
    // All callers own a memory reference. The owner destroys the winning
    // mapping only after the last reference has been released.
    unsafe {
        let is_io = (*memory).is_vidmem != 0 && (*memory).bar1_phys != 0;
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
            b::ioremap_wc((*memory).bar1_phys, (*memory).size as usize)
        } else {
            vmap(
                (*memory).pages,
                (*memory).page_count,
                VM_MAP,
                kernel_page_protection(),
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

#[no_mangle]
unsafe extern "C" fn nv_rs_drm_gem_map_memory(memory: *mut Memory) -> i32 {
    match unsafe { map_memory(memory) } {
        Ok(_) => 0,
        Err(errno) => errno,
    }
}

#[no_mangle]
unsafe extern "C" fn nv_rs_drm_gem_mapped_address(memory: *const Memory) -> *mut c_void {
    unsafe { (*memory).kmap_addr.load(Ordering::Acquire) }
}

unsafe extern "C" fn gem_vmap(obj: *mut b::drm_gem_object, map: *mut b::iosys_map) -> i32 {
    unsafe {
        let gem = obj.cast::<Gem>();
        let memory = (*gem).memory;
        if (*gem).kind != NVKMS || memory.is_null() {
            return EINVAL;
        }
        let (address, is_io) = match map_memory(memory) {
            Ok(mapping) => mapping,
            Err(errno) => return errno,
        };
        (*map).__bindgen_anon_1.vaddr = address;
        (*map).is_iomem = is_io;
        0
    }
}

unsafe extern "C" fn gem_vunmap(_obj: *mut b::drm_gem_object, map: *mut b::iosys_map) {
    // A GEM vmap is borrowed. The final NVKMS memory release owns the unmap.
    unsafe {
        (*map).__bindgen_anon_1.vaddr = ptr::null_mut();
        (*map).is_iomem = false;
    }
}

unsafe extern "C" fn gem_fault(fault: *mut b::vm_fault) -> b::vm_fault_t {
    unsafe {
        let vma = (*fault).__bindgen_anon_1.vma;
        let obj = (*vma).vm_private_data.cast::<b::drm_gem_object>();
        let gem = obj.cast::<Gem>();
        let offset = (*fault)
            .__bindgen_anon_1
            .pgoff
            .wrapping_sub((*obj).vma_node.vm_node.start as usize);

        let memory = (*gem).memory;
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
                        let refs = &raw mut (*obj).refcount;
                        if b::refcount_dec_and_test(&raw mut (*refs).refcount) {
                            b::drm_gem_object_free(refs);
                        }
                    }
                    return result;
                }
            }
        }

        if (*vma).__bindgen_anon_2.vm_flags & b::VM_SHARED == 0 {
            return EINVAL;
        }
        match (*gem).kind {
            NVKMS => {
                let memory = (*gem).memory;
                if memory.is_null() {
                    return EINVAL;
                }
                if (*memory).is_vidmem != 0 && (*memory).bar1_phys != 0 {
                    let bounds = (*vma).__bindgen_anon_1.__bindgen_anon_1;
                    let size = bounds.vm_end - bounds.vm_start;
                    if size as u64 > (*memory).size {
                        return EINVAL;
                    }
                    let flags = update_vma_flags(
                        vma,
                        0,
                        b::VM_IO | b::VM_PFNMAP | b::VM_DONTEXPAND | b::VM_DONTDUMP,
                    );
                    let mut prot = b::pgprot_writecombine(b::vm_get_page_prot(flags));
                    (*vma).vm_page_prot = prot;
                    // x86-64 io_remap_pfn_range clears the encryption bit for
                    // an I/O mapping while preserving the VMA's stored protection.
                    prot.pgprot &= !(ptr::read_volatile(&raw const b::sme_me_mask) as usize);
                    return b::remap_pfn_range(
                        vma,
                        bounds.vm_start,
                        ((*memory).bar1_phys >> b::PAGE_SHIFT) as usize,
                        size,
                        prot,
                    );
                }
                if (*memory).pages.is_null() {
                    return EINVAL;
                }
            }
            USERMEMORY if !(*gem).user_pages.is_null() => {}
            _ => return EINVAL,
        }
        (*vma).vm_ops = &raw const GEM_VM_OPS.0;
        let flags = update_vma_flags(vma, b::VM_PFNMAP, b::VM_DONTEXPAND | b::VM_DONTDUMP);
        (*vma).vm_page_prot = b::vm_get_page_prot(flags);
        0
    }
}

#[repr(transparent)]
struct ObjectFuncs(b::drm_gem_object_funcs);

// Linux only reads the callback table.
unsafe impl Sync for ObjectFuncs {}

#[no_mangle]
static nv_rs_gem_object_funcs: ObjectFuncs = ObjectFuncs(b::drm_gem_object_funcs {
    free: Some(nv_rs_gem_free_object),
    export: Some(b::drm_gem_prime_export),
    get_sg_table: Some(nv_rs_gem_get_sg_table),
    vmap: Some(gem_vmap),
    vunmap: Some(gem_vunmap),
    mmap: Some(gem_mmap),
    vm_ops: &raw const GEM_VM_OPS.0,
    // The other optional callbacks are absent.
    ..unsafe { core::mem::zeroed() }
});
