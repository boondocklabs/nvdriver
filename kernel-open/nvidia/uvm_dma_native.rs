// SPDX-License-Identifier: MIT

//! UVM page-to-device DMA mapping ownership and ledger serialization.

use core::{ffi::c_void, mem::MaybeUninit, ptr};
use kernel::{bindings, static_lock_class, types::Opaque};

const PAGE_SIZE: usize = bindings::PAGE_SIZE as usize;
const BIDIRECTIONAL: bindings::dma_data_direction = bindings::dma_data_direction::DMA_BIDIRECTIONAL;

// Matches UvmCpuDmaRecord in the portable Rust core, including pointer integers.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Record {
    cpu: usize,
    page: usize,
    gpu_id: u32,
    dev: usize,
    dma: u64,
}

unsafe extern "C" {






fn nv_rs_uvm_dma_find(cpu: *mut c_void, gpu_id: u32, dma: *mut u64) -> bool;
    fn nv_rs_uvm_dma_insert(
        cpu: *mut c_void,
        page: *mut c_void,
        gpu_id: u32,
        dev: *mut c_void,
        dma: u64,
        existing_dma: *mut u64,
    ) -> i32;
    fn nv_rs_uvm_dma_pop_cpu(cpu: *mut c_void, out: *mut Record) -> bool;
    fn nv_rs_uvm_dma_detach_dev(dev: *mut c_void) -> u32;
    fn nv_rs_uvm_dma_pop_detached_batch(head: *mut u32, out: *mut Record, capacity: u32) -> u32;
    fn nv_rs_uvm_dma_cached_prefix(pages: *const *mut c_void, gpu: u32, dma: u64, count: u32) -> i32;
    fn nv_rs_uvm_dma_pop_batch(out: *mut Record, capacity: u32) -> u32;
    fn nv_rs_uvm_dma_release_storage();
}

static mut LEDGER_LOCK: Opaque<bindings::mutex> = Opaque::uninit();

struct LedgerGuard;

impl LedgerGuard {
    fn lock() -> Self {
        // SAFETY: The lock is initialized before the module publishes users.
        // Nothing under this leaf lock acquires the RMAPI or UVM lock.
        unsafe { bindings::mutex_lock(Opaque::cast_into(&raw const LEDGER_LOCK)) };
        Self
    }
}

impl Drop for LedgerGuard {
    fn drop(&mut self) {
        unsafe { bindings::mutex_unlock(Opaque::cast_into(&raw const LEDGER_LOCK)) };
    }
}

/// Initialize the CPU DMA ledger lock before any mapping can be created.
/// # Safety
/// Module initialization must call this once before publishing UVM.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_uvm_dma_lock_init() {
    unsafe {
        bindings::__mutex_init(
            Opaque::cast_into(&raw const LEDGER_LOCK),
            c"nv_rs_uvm_cpu_dma_lock".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        )
    };
}

/// A page reference, a device reference, and their streaming DMA mapping.
/// Ownership moves into the ledger only when insertion succeeds.
struct Mapping {
    page: *mut c_void,
    dev: *mut c_void,
    dma: bindings::dma_addr_t,
}

impl Drop for Mapping {
    fn drop(&mut self) {
        // Each owned reference stays live through unmapping.
        unsafe {
            bindings::dma_unmap_page_attrs(self.dev.cast(), self.dma, PAGE_SIZE, BIDIRECTIONAL, 0);
            nv_rs_uvm_dma_page_put(self.page);
            nv_rs_uvm_dev_put(self.dev);
        }
    }
}

/// Convert a direct-mapped CPU page into a GPU DMA address.
/// # Safety
/// A non-null CPU pointer must refer to a live, direct-mapped kernel page.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_uvm_cpu_to_dma(gpu_id: u32, cpu: *mut c_void) -> u64 {
    if cpu.is_null() {
        return 0;
    }
    let mut existing = 0;
    {
        let _guard = LedgerGuard::lock();
        if unsafe { nv_rs_uvm_dma_find(cpu, gpu_id, &mut existing) } {
            return existing;
        }
    }
    let dev = unsafe { nv_rs_uvm_dev_get(gpu_id) };
    if dev.is_null() {
        return unsafe { nv_rs_uvm_cpu_to_phys(cpu) };
    }
    let page = unsafe { nv_rs_uvm_dma_page_get(cpu) };
    let dma = unsafe {
        bindings::dma_map_page_attrs(dev.cast(), page.cast(), 0, PAGE_SIZE, BIDIRECTIONAL, 0)
    };
    // This is dma_mapping_error() from linux/dma-mapping.h.
    #[cfg(CONFIG_DMA_API_DEBUG)]
    unsafe {
        bindings::debug_dma_mapping_error(dev.cast(), dma)
    };
    if dma == bindings::dma_addr_t::MAX {
        unsafe {
            nv_rs_uvm_dma_page_put(page);
            nv_rs_uvm_dev_put(dev);
        }
        return 0;
    }

    let mapping = Mapping { page, dev, dma };
    let result = {
        let _guard = LedgerGuard::lock();
        unsafe { nv_rs_uvm_dma_insert(cpu, page, gpu_id, dev, dma as u64, &mut existing) }
    };
    match result {
        0 => {
            core::mem::forget(mapping);
            dma as u64
        }
        1 => existing,
        _ => 0,
    }
}

fn drain(mut pop: impl FnMut(*mut Record) -> bool) {
    loop {
        let mut record = MaybeUninit::<Record>::uninit();
        {
            let _guard = LedgerGuard::lock();
            if !pop(record.as_mut_ptr()) {
                break;
            }
        }
        // A successful pop initialized the record and transferred ownership.
        release_record(unsafe { record.assume_init() });
    }
}

fn release_record(record: Record) {
    drop(Mapping {
        page: ptr::with_exposed_provenance_mut(record.page),
        dev: ptr::with_exposed_provenance_mut(record.dev),
        dma: record.dma as _,
    });
}

/// Release mappings belonging to a CPU page before it is freed.
#[no_mangle]
pub extern "C" fn nv_rs_uvm_unmap_cpu_dma(cpu: *mut c_void) {
    if !cpu.is_null() {
        drain(|record| unsafe { nv_rs_uvm_dma_pop_cpu(cpu, record.cast()) });
    }
}

/// Disconnect a device's UVM DMA mappings.
/// # Safety
/// A non-null device pointer must refer to the device being removed.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_uvm_unmap_gpu_dev(dev: *mut c_void) {
    if dev.is_null() {
        return;
    }
    let mut head = {
        let _guard = LedgerGuard::lock();
        unsafe { nv_rs_uvm_dma_detach_dev(dev) }
    };
    let mut records = [Record::default(); 16];
    while head != 0 {
        let count = {
            let _guard = LedgerGuard::lock();
            unsafe { nv_rs_uvm_dma_pop_detached_batch(&mut head, records.as_mut_ptr().cast(), 16) }
        };
        if count == 0 { break; }
        for &record in records.iter().take(count as usize) { release_record(record); }
    }
}

/// Drain the ledger after UVM users have stopped.
/// # Safety
/// No new DMA mappings may be created after this teardown begins.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_uvm_drain_cpu_dma_ht() {
    let mut records = [Record::default(); 16];
    loop {
        let count = {
            let _guard = LedgerGuard::lock();
            unsafe { nv_rs_uvm_dma_pop_batch(records.as_mut_ptr().cast(), records.len() as u32) }
        };
        if count == 0 {
            break;
        }
        // Only the returned prefix owns mappings. Release them outside the lock.
        for &record in records.iter().take(count as usize) {
            release_record(record);
        }
    }
    let _guard = LedgerGuard::lock();
    unsafe { nv_rs_uvm_dma_release_storage() };
}

// Direct same-crate calls to native Rust modules.
#[cfg(any(nv_rs_unified, nv_rs_typed_uvm_guest))]
use crate::uvm_page_native::nv_rs_uvm_cpu_to_phys;
#[cfg(any(nv_rs_unified, nv_rs_typed_uvm_guest))]
use crate::uvm_memory_native::nv_rs_uvm_dev_get;
#[cfg(any(nv_rs_unified, nv_rs_typed_uvm_guest))]
use crate::uvm_page_native::nv_rs_uvm_dma_page_put;

// Direct same-crate calls to native Rust modules.
#[cfg(any(nv_rs_unified, nv_rs_typed_uvm_guest))]
use crate::uvm_memory_native::nv_rs_uvm_dev_put;
#[cfg(any(nv_rs_unified, nv_rs_typed_uvm_guest))]
use crate::uvm_page_native::nv_rs_uvm_dma_page_get;

#[cfg(nv_rs_unified)]
const _: () = assert!(core::mem::size_of::<Record>() == core::mem::size_of::<crate::nv_rs_core::rmapi::alloc_registry::UvmCpuDmaRecord>() && core::mem::align_of::<Record>() == core::mem::align_of::<crate::nv_rs_core::rmapi::alloc_registry::UvmCpuDmaRecord>());

pub(crate) unsafe fn nv_rs_uvm_cached_dma_prefix(gpu: u32, pages: *const *mut c_void, dma: u64, count: u32) -> i32 {
    let _guard = LedgerGuard::lock();
    unsafe { nv_rs_uvm_dma_cached_prefix(pages, gpu, dma, count) }
}

// Standalone FFI declarations for individually compiled oracle and guest modules.
#[cfg(not(any(nv_rs_unified, nv_rs_typed_uvm_guest)))]
unsafe extern "C" {
    fn nv_rs_uvm_cpu_to_phys(cpu: *mut c_void) -> u64;
    fn nv_rs_uvm_dev_get(gpu_id: u32) -> *mut c_void;
    fn nv_rs_uvm_dma_page_put(page: *mut c_void);
    fn nv_rs_uvm_dev_put(dev: *mut c_void);
    fn nv_rs_uvm_dma_page_get(cpu: *mut c_void) -> *mut c_void;
}
