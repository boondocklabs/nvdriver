// SPDX-License-Identifier: MIT

//! Page primitives shared by UVM and ROM firmware on SPARSEMEM_VMEMMAP kernels.

mod page_ref;

use core::{arch::asm, ffi::c_void, mem::size_of, ptr, sync::atomic::Ordering};
use kernel::bindings;
use page_ref::{compound_head, folio_refcount};

const PAGE_SIZE: usize = bindings::PAGE_SIZE;
const PAGE_SHIFT: u32 = bindings::PAGE_SHIFT;

unsafe extern "C" {
    fn nv_rs_uvm_unmap_cpu_dma(cpu: *mut c_void);
    #[cfg(all(target_arch = "x86_64", CONFIG_DEBUG_VIRTUAL))]
    fn __phys_addr(address: usize) -> usize;
    #[cfg(all(target_arch = "aarch64", CONFIG_DEBUG_VIRTUAL))]
    fn __virt_to_phys(address: usize) -> usize;
    #[cfg(CONFIG_DEBUG_PAGE_REF)]
    fn __page_ref_mod(page: *mut c_void, amount: i32);
    #[cfg(CONFIG_DEBUG_PAGE_REF)]
    fn __page_ref_mod_and_test(page: *mut c_void, amount: i32, zero: i32);
}

#[cfg(target_arch = "x86_64")]
fn direct_map_base() -> usize {
    unsafe { ptr::read_volatile(&raw const bindings::page_offset_base) }
}

#[cfg(target_arch = "x86_64")]
fn vmemmap_base() -> usize {
    unsafe { ptr::read_volatile(&raw const bindings::vmemmap_base) }
}

#[cfg(target_arch = "aarch64")]
const ARM64_VA_BITS: u32 = bindings::CONFIG_ARM64_VA_BITS;

#[cfg(target_arch = "aarch64")]
fn direct_map_base() -> usize {
    0usize.wrapping_sub(1usize << ARM64_VA_BITS)
}

#[cfg(target_arch = "x86_64")]
fn direct_map_phys_base() -> usize {
    0
}

#[cfg(target_arch = "aarch64")]
fn direct_map_phys_base() -> usize {
    unsafe { ptr::read_volatile(&raw const bindings::memstart_addr) as usize }
}

#[cfg(target_arch = "aarch64")]
fn vmemmap_base() -> usize {
    // See arch/arm64/include/asm/memory.h. A 52-bit kernel reserves the
    // vmemmap needed by the whole linear range, including the 48-bit fallback
    // window (47 bits for 16 KiB pages).
    let va_bits_min = ARM64_VA_BITS.min(if PAGE_SHIFT == 14 { 47 } else { 48 });
    let page_end = 0usize.wrapping_sub(1usize << va_bits_min.wrapping_sub(1));
    let span = page_end.wrapping_sub(direct_map_base()) >> PAGE_SHIFT;
    const VMEMMAP_END: usize = 0usize.wrapping_sub(1 << 30);
    VMEMMAP_END.wrapping_sub(span.wrapping_mul(size_of::<bindings::page>()))
}

fn direct_page_phys(cpu: *mut c_void) -> usize {
    // The caller supplies a linear-map address. Use Linux's checked
    // translation when the kernel enables DEBUG_VIRTUAL.
    #[cfg(all(target_arch = "x86_64", CONFIG_DEBUG_VIRTUAL))]
    let physical = unsafe { __phys_addr(cpu.addr()) };
    #[cfg(all(target_arch = "aarch64", CONFIG_DEBUG_VIRTUAL))]
    let physical = unsafe { __virt_to_phys(cpu.addr()) };
    #[cfg(not(CONFIG_DEBUG_VIRTUAL))]
    let physical = cpu
        .addr()
        .wrapping_sub(direct_map_base())
        .wrapping_add(direct_map_phys_base());
    physical & !(PAGE_SIZE - 1)
}

fn direct_page(cpu: *mut c_void) -> *mut bindings::page {
    let index = direct_page_phys(cpu).wrapping_sub(direct_map_phys_base()) >> PAGE_SHIFT;
    // SPARSEMEM_VMEMMAP gives each PFN one fixed-size page descriptor.
    ptr::with_exposed_provenance_mut(
        vmemmap_base().wrapping_add(index.wrapping_mul(size_of::<bindings::page>())),
    )
}

#[cfg(CONFIG_DEBUG_VM)]
#[allow(binary_asm_labels)] // The kernel-generated x86 BUG template uses label 1.
#[cold]
#[inline(never)]
unsafe fn bad_page_ref(page: *mut bindings::page) -> ! {
    unsafe {
        bindings::dump_page(
            page,
            c"nvidia_rs: invalid UVM page reference".as_ptr().cast(),
        )
    };
    // Emit the architecture BUG instruction with the kernel-generated bug table.
    #[cfg(all(CONFIG_GENERIC_BUG, CONFIG_DEBUG_BUGVERBOSE))]
    unsafe {
        const NAME: &[u8] = file!().as_bytes();
        static FILE: [u8; NAME.len() + 1] = {
            let mut bytes = [0; NAME.len() + 1];
            let mut offset = 0;
            while offset < NAME.len() {
                bytes[offset] = NAME[offset];
                offset += 1;
            }
            bytes
        };
        asm!(
            include!(concat!(env!("OBJTREE"), "/rust/kernel/generated_arch_warn_asm.rs")),
            file = sym FILE,
            line = const line!(),
            flags = const 0,
            size = const size_of::<bindings::bug_entry>(),
            options(noreturn),
        );
    }
    #[cfg(all(CONFIG_GENERIC_BUG, not(CONFIG_DEBUG_BUGVERBOSE)))]
    unsafe {
        asm!(
            include!(concat!(env!("OBJTREE"), "/rust/kernel/generated_arch_warn_asm.rs")),
            flags = const 0,
            size = const size_of::<bindings::bug_entry>(),
            options(noreturn),
        );
    }
    #[cfg(all(not(CONFIG_GENERIC_BUG), target_arch = "x86_64"))]
    unsafe {
        asm!("ud2", options(noreturn));
    }
    #[cfg(all(not(CONFIG_GENERIC_BUG), target_arch = "aarch64"))]
    unsafe {
        asm!("brk #0x800", options(noreturn));
    }
}

#[no_mangle]
unsafe extern "C" fn nv_rs_uvm_dma_page_get(cpu: *mut c_void) -> *mut c_void {
    let page = direct_page(cpu);
    let head = unsafe { compound_head(page) };
    if let Some(refcount) = unsafe { folio_refcount(head) } {
        #[cfg(CONFIG_DEBUG_VM)]
        if (refcount.load(Ordering::Relaxed) as u32).wrapping_add(127) <= 127 {
            unsafe { bad_page_ref(head) };
        }
        refcount.fetch_add(1, Ordering::Relaxed);
        #[cfg(CONFIG_DEBUG_PAGE_REF)]
        unsafe {
            if kernel::static_branch_unlikely!(
                bindings::__tracepoint_page_ref_mod,
                bindings::tracepoint,
                key
            ) {
                __page_ref_mod(head.cast(), 1);
            }
        }
    }
    // The DMA mapping uses the exact page, even when the reference is on the head.
    page.cast()
}

#[no_mangle]
unsafe extern "C" fn nv_rs_uvm_dma_page_put(page: *mut c_void) {
    let head = unsafe { compound_head(page.cast()) };
    if let Some(refcount) = unsafe { folio_refcount(head) } {
        #[cfg(CONFIG_DEBUG_VM)]
        if refcount.load(Ordering::Relaxed) == 0 {
            unsafe { bad_page_ref(head) };
        }
        // Match Linux's fully ordered folio_put_testzero before final release.
        let zero = refcount.fetch_sub(1, Ordering::SeqCst) == 1;
        #[cfg(CONFIG_DEBUG_PAGE_REF)]
        unsafe {
            if kernel::static_branch_unlikely!(
                bindings::__tracepoint_page_ref_mod_and_test,
                bindings::tracepoint,
                key
            ) {
                __page_ref_mod_and_test(head.cast(), -1, i32::from(zero));
            }
        }
        if zero {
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
    let index = page.addr().wrapping_sub(vmemmap_base()) / size_of::<bindings::page>();
    let offset = index << PAGE_SHIFT;
    let phys = direct_map_phys_base().wrapping_add(offset);
    // GFP_KERNEL pages use the permanent linear mapping on these targets.
    let cpu = ptr::with_exposed_provenance_mut(direct_map_base().wrapping_add(offset));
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
        // Use a single WRITE_ONCE-equivalent store without a Rust alignment promise.
        unsafe {
            let dest = cpu.cast::<u8>().add(offset);
            bindings::smp_wmb();
            #[cfg(target_arch = "x86_64")]
            asm!("mov dword ptr [{dest}], {value:e}", dest = in(reg) dest,
                value = in(reg) value, options(nostack, preserves_flags));
            #[cfg(target_arch = "aarch64")]
            asm!("str {value:w}, [{dest}]", dest = in(reg) dest,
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
            #[cfg(target_arch = "x86_64")]
            asm!("mov qword ptr [{dest}], {value}", dest = in(reg) dest,
                value = in(reg) value, options(nostack, preserves_flags));
            #[cfg(target_arch = "aarch64")]
            asm!("str {value:x}, [{dest}]", dest = in(reg) dest,
                value = in(reg) value, options(nostack, preserves_flags));
        }
    }
}
