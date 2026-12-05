// SPDX-License-Identifier: MIT

//! Page primitives shared by UVM and ROM firmware on x86-64 SPARSEMEM_VMEMMAP.

use core::{
    arch::asm,
    ffi::c_void,
    mem::size_of,
    ptr,
    sync::atomic::{AtomicI32, Ordering},
};
use kernel::bindings;

const PAGE_SIZE: usize = bindings::PAGE_SIZE;
const PAGE_SHIFT: u32 = bindings::PAGE_SHIFT;

unsafe extern "C" {
    fn nv_rs_uvm_unmap_cpu_dma(cpu: *mut c_void);
}

fn direct_map_base() -> usize {
    unsafe { ptr::read_volatile(&raw const bindings::page_offset_base) }
}

fn vmemmap_base() -> usize {
    unsafe { ptr::read_volatile(&raw const bindings::vmemmap_base) }
}

fn direct_page_phys(cpu: *mut c_void) -> usize {
    // The caller supplies a linear-map address. PAGE_OFFSET is selected at
    // boot, and removing the page offset gives the PFN's physical address.
    cpu.addr().wrapping_sub(direct_map_base()) & !(PAGE_SIZE - 1)
}

fn direct_page(cpu: *mut c_void) -> *mut bindings::page {
    let pfn = direct_page_phys(cpu) >> PAGE_SHIFT;
    // SPARSEMEM_VMEMMAP gives each PFN one fixed-size page descriptor.
    ptr::with_exposed_provenance_mut(
        vmemmap_base().wrapping_add(pfn.wrapping_mul(size_of::<bindings::page>())),
    )
}

unsafe fn compound_head(page: *mut bindings::page) -> *mut bindings::page {
    // Low bit distinguishes tails. Linux uses a mask for HugeTLB vmemmap
    // optimization on power-of-two page layouts, otherwise a tagged pointer.
    let info = unsafe {
        ptr::read_volatile(&raw const (*page).__bindgen_anon_1.__bindgen_anon_3.compound_info)
    };
    if info & 1 == 0 {
        return page;
    }
    if cfg!(CONFIG_HUGETLB_PAGE_OPTIMIZE_VMEMMAP) && size_of::<bindings::page>().is_power_of_two() {
        return ptr::with_exposed_provenance_mut(page.addr() & info);
    }
    ptr::with_exposed_provenance_mut(info & !1)
}

unsafe fn folio_refcount<'a>(head: *mut bindings::page) -> Option<&'a AtomicI32> {
    let kind = unsafe { ptr::read_volatile(&raw const (*head).__bindgen_anon_2.page_type) } >> 24;
    // As with get_page/put_page, slab and large kmalloc pages do not use
    // ordinary folio references. Driver allocations use the buddy allocator.
    if kind == bindings::pagetype_PGTY_slab || kind == bindings::pagetype_PGTY_large_kmalloc {
        return None;
    }
    // SAFETY: The caller holds a live reference. Linux updates this field
    // with the architecture's atomic_t operations.
    Some(unsafe { AtomicI32::from_ptr(&raw mut (*head)._refcount.counter) })
}

#[no_mangle]
unsafe extern "C" fn nv_rs_uvm_dma_page_get(cpu: *mut c_void) -> *mut c_void {
    let page = direct_page(cpu);
    let head = unsafe { compound_head(page) };
    if let Some(refcount) = unsafe { folio_refcount(head) } {
        refcount.fetch_add(1, Ordering::Relaxed);
    }
    // The DMA mapping uses the exact page, even when the reference is on the head.
    page.cast()
}

#[no_mangle]
unsafe extern "C" fn nv_rs_uvm_dma_page_put(page: *mut c_void) {
    let head = unsafe { compound_head(page.cast()) };
    if let Some(refcount) = unsafe { folio_refcount(head) } {
        // Match Linux's fully ordered folio_put_testzero before final release.
        if refcount.fetch_sub(1, Ordering::SeqCst) == 1 {
            unsafe { bindings::__folio_put(head.cast()) };
        }
    }
}

#[no_mangle]
extern "C" fn nv_rs_uvm_cpu_to_phys(cpu: *mut c_void) -> u64 {
    if cpu.is_null() {
        return 0;
    }
    direct_page_phys(cpu) as u64
}

#[no_mangle]
unsafe extern "C" fn nv_rs_uvm_alloc_phys_pages(
    order: u32,
    phys_out: *mut u64,
    cpu_out: *mut *mut c_void,
) -> i32 {
    if phys_out.is_null() || cpu_out.is_null() {
        return -(bindings::EINVAL as i32);
    }
    let page = unsafe { bindings::alloc_pages(bindings::GFP_KERNEL | bindings::__GFP_ZERO, order) };
    if page.is_null() {
        return -(bindings::ENOMEM as i32);
    }
    let pfn = page.addr().wrapping_sub(vmemmap_base()) / size_of::<bindings::page>();
    let phys = pfn << PAGE_SHIFT;
    // GFP_KERNEL pages use the permanent linear mapping on this target.
    let cpu = ptr::with_exposed_provenance_mut(direct_map_base().wrapping_add(phys));
    unsafe {
        phys_out.write(phys as u64);
        cpu_out.write(cpu);
    }
    0
}

#[no_mangle]
unsafe extern "C" fn nv_rs_uvm_alloc_pt_page(phys_out: *mut u64, cpu_out: *mut *mut c_void) -> i32 {
    unsafe { nv_rs_uvm_alloc_phys_pages(0, phys_out, cpu_out) }
}

#[no_mangle]
unsafe extern "C" fn nv_rs_uvm_free_pt_page(cpu: *mut c_void) {
    if !cpu.is_null() {
        // Retire streaming mappings before releasing the allocator's reference.
        unsafe {
            nv_rs_uvm_unmap_cpu_dma(cpu);
            bindings::free_pages(cpu.addr(), 0);
        }
    }
}

#[no_mangle]
unsafe extern "C" fn nv_rs_uvm_insert_page(vma: *mut c_void, addr: u64, cpu: *mut c_void) -> i32 {
    if vma.is_null() || cpu.is_null() {
        return -(bindings::EINVAL as i32);
    }
    unsafe { bindings::vm_insert_page(vma.cast(), addr as _, direct_page(cpu)) }
}

#[no_mangle]
unsafe extern "C" fn nv_rs_uvm_write32(cpu: *mut c_void, offset: u32, value: u32) {
    let offset = offset as usize;
    if !cpu.is_null() && offset <= PAGE_SIZE - size_of::<u32>() {
        // WRITE_ONCE permits an unaligned store on x86. A single explicit
        // instruction preserves that behavior without a Rust alignment promise.
        unsafe {
            let dest = cpu.cast::<u8>().add(offset);
            bindings::smp_wmb();
            asm!("mov dword ptr [{dest}], {value:e}", dest = in(reg) dest,
                value = in(reg) value, options(nostack, preserves_flags));
        }
    }
}

#[no_mangle]
unsafe extern "C" fn nv_rs_uvm_write64(cpu: *mut c_void, offset: u32, value: u64) {
    let offset = offset as usize;
    if !cpu.is_null() && offset <= PAGE_SIZE - size_of::<u64>() {
        unsafe {
            let dest = cpu.cast::<u8>().add(offset);
            bindings::smp_wmb();
            asm!("mov qword ptr [{dest}], {value}", dest = in(reg) dest,
                value = in(reg) value, options(nostack, preserves_flags));
        }
    }
}
