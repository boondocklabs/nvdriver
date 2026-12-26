// SPDX-License-Identifier: MIT

//! Page primitives shared by UVM and ROM firmware on SPARSEMEM_VMEMMAP kernels.

pub(crate) mod page_layout;
mod page_ref;

use core::{arch::asm, ffi::c_void, mem::size_of, ptr, sync::atomic::Ordering};
use kernel::bindings;
#[cfg(not(CONFIG_DEBUG_VIRTUAL))]
use page_layout::direct_map_base;
use page_layout::{direct_map_phys_base, vmemmap_base};
use page_ref::{compound_head, folio_refcount};

const PAGE_SIZE: usize = bindings::PAGE_SIZE;
const PAGE_SHIFT: u32 = bindings::PAGE_SHIFT;

unsafe extern "C" {
#[cfg(all(target_arch = "x86_64", CONFIG_DEBUG_VIRTUAL))]
    fn __phys_addr(address: usize) -> usize;
    #[cfg(all(target_arch = "aarch64", CONFIG_DEBUG_VIRTUAL))]
    fn __virt_to_phys(address: usize) -> usize;
    #[cfg(CONFIG_DEBUG_PAGE_REF)]
    fn __page_ref_mod(page: *mut c_void, amount: i32);
    #[cfg(CONFIG_DEBUG_PAGE_REF)]
    fn __page_ref_mod_and_test(page: *mut c_void, amount: i32, zero: i32);
}

fn direct_page_phys(cpu: *mut c_void) -> usize {
    let address = cpu.addr();
    #[cfg(all(
        target_arch = "aarch64",
        any(CONFIG_KASAN_SW_TAGS, CONFIG_KASAN_HW_TAGS)
    ))]
    // ARM64 __untagged_addr sign-extends bit 55.
    let address = ((address << 8) as isize >> 8) as usize;
    // The caller supplies a linear-map address. Use Linux's checked
    // translation when the kernel enables DEBUG_VIRTUAL.
    #[cfg(all(target_arch = "x86_64", CONFIG_DEBUG_VIRTUAL))]
    let physical = unsafe { __phys_addr(address) };
    #[cfg(all(target_arch = "aarch64", CONFIG_DEBUG_VIRTUAL))]
    let physical = unsafe { __virt_to_phys(address) };
    #[cfg(not(CONFIG_DEBUG_VIRTUAL))]
    let physical = address
        .wrapping_sub(direct_map_base())
        .wrapping_add(direct_map_phys_base());
    physical & !(PAGE_SIZE - 1)
}

pub(crate) fn direct_page(cpu: *mut c_void) -> *mut bindings::page {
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
pub(crate) unsafe extern "C" fn nv_rs_uvm_dma_page_get(cpu: *mut c_void) -> *mut c_void {
    let page = direct_page(cpu);
    unsafe { get_page_reference(page) };
    // The DMA mapping uses the exact page, even when the reference is on the head.
    page.cast()
}

/// The caller owns a live reference to this page.
pub(crate) unsafe fn get_page_reference(page: *mut bindings::page) {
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
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_uvm_dma_page_put(page: *mut c_void) {
    unsafe { put_page_reference(page.cast()) };
}

pub(crate) unsafe fn put_page_reference(page: *mut bindings::page) {
    let head = unsafe { compound_head(page) };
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
pub(crate) extern "C" fn nv_rs_uvm_cpu_to_phys(cpu: *mut c_void) -> u64 {
    if cpu.is_null() {
        return 0;
    }
    direct_page_phys(cpu) as u64
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_uvm_alloc_phys_pages(
    order: u32,
    phys_out: *mut u64,
    cpu_out: *mut *mut c_void,
) -> i32 {
    if phys_out.is_null() || cpu_out.is_null() {
        return -(bindings::EINVAL as i32);
    }
    let (physical, cpu) = match allocate_physical(order) {
        Ok(pair) => pair,
        Err(error) => return error,
    };
    unsafe {
        phys_out.write(physical);
        cpu_out.write(cpu);
    }
    0
}

pub(crate) fn allocate_physical(order: u32) -> Result<(u64, *mut c_void), i32> {
    let page = unsafe { bindings::alloc_pages(bindings::GFP_KERNEL_ACCOUNT | bindings::__GFP_ZERO, order) };
    if page.is_null() {
        return Err(-(bindings::ENOMEM as i32));
    }
    // GFP_KERNEL pages use the permanent linear mapping on these targets.
    unsafe { Ok((page_layout::physical(page) as u64, page_layout::direct_address(page))) }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_uvm_alloc_pt_page(phys_out: *mut u64, cpu_out: *mut *mut c_void) -> i32 {
    unsafe { nv_rs_uvm_alloc_phys_pages(0, phys_out, cpu_out) }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_uvm_free_pt_page(cpu: *mut c_void) {
    if !cpu.is_null() {
        // Retire streaming mappings before releasing the allocator's reference.
        unsafe {
            nv_rs_uvm_unmap_cpu_dma(cpu);
            bindings::free_pages(cpu.addr(), 0);
        }
    }
}

// The EDU allocation fixture has no UVM file or GPU page directory.
// Hold the per-file read lock through insertion. Recompute protections after
// mprotect instead of carrying an x86 writable PTE's dirty bit into a read-only mapping.
#[cfg(not(nv_rs_typed_uvm_guest))]
struct Protection(*mut bindings::rw_semaphore);

#[cfg(not(nv_rs_typed_uvm_guest))]
impl Drop for Protection {
    fn drop(&mut self) {
        if !self.0.is_null() { unsafe { bindings::up_read(self.0) }; }
    }
}

#[cfg(not(nv_rs_typed_uvm_guest))]
unsafe fn protection(vma: *mut bindings::vm_area_struct) -> Protection {
    unsafe {
        let lock = crate::uvm_device_native::protection_lock(vma);
        if lock.is_null() { return Protection(lock); }
        let mut target = bindings::vm_get_page_prot((*vma).__bindgen_anon_2.vm_flags);
        #[cfg(target_arch = "x86_64")]
        if target.pgprot & 2 != 0 { target.pgprot |= 64; }
        let prot = &raw mut (*vma).vm_page_prot;
        bindings::down_read(lock);
        if (*prot).pgprot != target.pgprot {
            bindings::up_read(lock);
            bindings::down_write(lock);
            if (*prot).pgprot != target.pgprot { prot.write(target); }
            bindings::downgrade_write(lock);
        }
        Protection(lock)
    }
}

#[cfg(not(nv_rs_typed_uvm_guest))]
/// Every published page remains owned by the caller, even after partial insertion.
#[inline(never)]
#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_uvm_alloc_insert_pages(
    raw: *mut c_void, addr: u64, out: *mut *mut c_void, count: u32,
) -> i32 {
    let vma = raw.cast::<bindings::vm_area_struct>();
    if vma.is_null() || out.is_null() || !(1..=64).contains(&count) {
        return -(bindings::EINVAL as i32);
    }
    let mut pages = [ptr::null_mut(); 64];
    // SAFETY: mmap owns the VMA and count slots of the caller's zeroed array.
    unsafe {
        let range = &(*vma).__bindgen_anon_1.__bindgen_anon_1;
        let blocks = range.vm_end - range.vm_start > 8 << 20;
        let mut done = 0usize;
        while done < count as usize {
            let mut order = if blocks { (count as usize - done).ilog2() } else { 0 };
            let flags = bindings::GFP_KERNEL_ACCOUNT | bindings::__GFP_ZERO;
            let head = loop {
                let mask = if order == 0 { flags } else {
                    (flags & !(1 << bindings::___GFP_DIRECT_RECLAIM_BIT)) | bindings::__GFP_NOWARN
                };
                let page = bindings::alloc_pages(mask, order);
                if !page.is_null() {
                    if order != 0 { bindings::split_page(page, order); }
                    break page;
                }
                if order == 0 { return -(bindings::ENOMEM as i32); }
                order -= 1;
            };
            for i in 0..(1usize << order) {
                let page = head.add(i);
                pages[done] = page;
                out.add(done).write(page_layout::direct_address(page));
                done += 1;
            }
        }
        let _protection = protection(vma);
        #[cfg(nv_rs_vm_insert_pages)]
        {
            let mut remaining = count as _;
            let rc = bindings::vm_insert_pages(vma, addr as _, pages.as_mut_ptr(), &mut remaining);
            if rc != 0 { return rc; }
            if remaining != 0 { return -(bindings::EAGAIN as i32); }
        }
        #[cfg(not(nv_rs_vm_insert_pages))]
        for (i, page) in pages[..done].iter().enumerate() {
            let rc = bindings::vm_insert_page(vma, addr as usize + i * PAGE_SIZE, *page);
            if rc != 0 { return rc; }
        }
    }
    0
}

#[cfg(not(nv_rs_typed_uvm_guest))]
#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_uvm_insert_page(vma: *mut c_void, addr: u64, cpu: *mut c_void) -> i32 {
    if vma.is_null() || cpu.is_null() {
        return -(bindings::EINVAL as i32);
    }
    let _protection = unsafe { protection(vma.cast()) };
    unsafe { bindings::vm_insert_page(vma.cast(), addr as _, direct_page(cpu)) }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_uvm_write32(cpu: *mut c_void, offset: u32, value: u32) {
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
pub(crate) unsafe extern "C" fn nv_rs_uvm_write64(cpu: *mut c_void, offset: u32, value: u64) {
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

// Direct same-crate calls to native Rust modules.
#[cfg(any(nv_rs_unified, nv_rs_typed_uvm_guest))]
use crate::uvm_dma_native::nv_rs_uvm_unmap_cpu_dma;

#[cfg(not(any(nv_rs_edu_guest, nv_rs_typed_uvm_guest)))]
pub(crate) struct SystemPageRef(*mut bindings::page);

#[cfg(not(any(nv_rs_edu_guest, nv_rs_typed_uvm_guest)))]
impl SystemPageRef {
    pub(crate) fn acquire(physical: u64) -> Result<Self, crate::nv_rs_abi::NvStatus> {
        use crate::nv_rs_core::rmapi::status;
        let physical = usize::try_from(physical).map_err(|_| status::INVALID_ADDRESS)?;
        if physical % PAGE_SIZE != 0 || unsafe { bindings::page_is_ram(physical >> PAGE_SHIFT) } == 0 {
            return Err(status::INVALID_ADDRESS);
        }
        let page = page_layout::descriptor(physical >> PAGE_SHIFT).ok_or(status::INVALID_ADDRESS)?;
        // SAFETY: the caller keeps this RAM page stable through the reference increment.
        let head = unsafe { compound_head(page) };
        let refs = unsafe { folio_refcount(head) }.ok_or(status::INVALID_ADDRESS)?;
        refs.try_update(Ordering::Relaxed, Ordering::Relaxed, |refs| {
            (refs > 0 && refs < i32::MAX - 127).then(|| refs + 1)
        }).map_err(|_| status::INVALID_ADDRESS)?;
        Ok(Self(page))
    }
}

#[cfg(not(any(nv_rs_edu_guest, nv_rs_typed_uvm_guest)))]
impl Drop for SystemPageRef {
    fn drop(&mut self) {
        // SAFETY: acquire took one nonzero folio reference for this page.
        unsafe { put_page_reference(self.0) };
    }
}

#[cfg(not(any(nv_rs_edu_guest, nv_rs_typed_uvm_guest)))]
pub(crate) struct PinnedSystemRoot {
    device: *mut bindings::device,
    page: *mut bindings::page,
    dma: bindings::dma_addr_t,
}

#[cfg(not(any(nv_rs_edu_guest, nv_rs_typed_uvm_guest)))]
impl PinnedSystemRoot {
    const DIRECTION: bindings::dma_data_direction = bindings::dma_data_direction::DMA_BIDIRECTIONAL;
    const ATTRS: usize = bindings::DMA_ATTR_SKIP_CPU_SYNC as usize;

    pub(crate) fn new(gpu: u32, physical: u64) -> Result<Self, crate::nv_rs_abi::NvStatus> {
        Self::map(gpu, SystemPageRef::acquire(physical)?)
    }

    pub(crate) fn map(gpu: u32, pin: SystemPageRef) -> Result<Self, crate::nv_rs_abi::NvStatus> {
        use crate::nv_rs_core::rmapi::status;
        let page = pin.0;
        let device = crate::rmapi_ioctl_native::rmapi_device_state::nv_rs_rmapi_gpu_device_get(gpu);
        if device.is_null() {
            return Err(status::INVALID_ADDRESS);
        }
        let dma = unsafe { bindings::dma_map_page_attrs(device, page, 0, PAGE_SIZE, Self::DIRECTION, Self::ATTRS) };
        #[cfg(CONFIG_DMA_API_DEBUG)]
        // SAFETY: the mapping result belongs to this live device.
        unsafe { bindings::debug_dma_mapping_error(device, dma) };
        let result = if dma == bindings::dma_addr_t::MAX {
            Err(status::INVALID_ADDRESS)
        } else if unsafe { crate::rmapi_ioctl_native::rmapi_host_dma::address_needs_sync(device, dma, page) } {
            unsafe { bindings::dma_unmap_page_attrs(device, dma, PAGE_SIZE, Self::DIRECTION, Self::ATTRS) };
            Err(status::NOT_SUPPORTED)
        } else {
            unsafe { bindings::__module_get(&raw mut bindings::__this_module) };
            // Transfer the page reference to the DMA owner. Its Drop releases
            // the page after unmapping and before dropping the module pin.
            core::mem::forget(pin);
            return Ok(Self { device, page, dma });
        };
        unsafe {
            bindings::put_device(device);
        }
        result
    }

    pub(crate) fn dma_address(&self) -> u64 {
        self.dma as u64
    }
}

#[cfg(not(any(nv_rs_edu_guest, nv_rs_typed_uvm_guest)))]
impl Drop for PinnedSystemRoot {
    fn drop(&mut self) {
        unsafe {
            bindings::dma_unmap_page_attrs(self.device, self.dma, PAGE_SIZE, Self::DIRECTION, Self::ATTRS);
            put_page_reference(self.page);
            bindings::put_device(self.device);
            bindings::module_put(&raw mut bindings::__this_module);
        }
    }
}

// Standalone FFI declarations for individually compiled oracle and guest modules.
#[cfg(not(any(nv_rs_unified, nv_rs_typed_uvm_guest)))]
unsafe extern "C" {
    fn nv_rs_uvm_unmap_cpu_dma(cpu: *mut c_void);
}
