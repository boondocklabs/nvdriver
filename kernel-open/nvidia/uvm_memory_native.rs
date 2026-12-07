// SPDX-License-Identifier: MIT

//! UVM coherent DMA allocations and CPU storage.

use core::{alloc::Layout, ffi::c_void, ptr};
use kernel::{
    alloc::{
        allocator::KVmalloc,
        flags::{__GFP_ZERO, GFP_KERNEL, GFP_KERNEL_ACCOUNT},
        Allocator, NumaNode,
    },
    bindings,
};

const PAGE_SIZE: usize = bindings::PAGE_SIZE as usize;
const RING_ORDER: u32 = 2;
const RING_BYTES: usize = PAGE_SIZE << RING_ORDER;
const RING_ENTRY_BYTES: usize = 32;

unsafe extern "C" {
    fn nv_rs_rmapi_gpu_device_get(gpu_id: u32) -> *mut c_void;
    fn nv_rs_rmapi_gpu_dma_bits(gpu_id: u32) -> u32;
    fn nv_rs_rmapi_gpu_negotiate_dma(gpu_id: u32, bits: u32);


}

/// Look up a GPU and negotiate its DMA mask while holding a device reference.
#[no_mangle]
pub extern "C" fn nv_rs_uvm_dev_get(gpu_id: u32) -> *mut c_void {
    // SAFETY: The RM API lookup accepts any ID and returns an owned reference.
    let dev = unsafe { nv_rs_rmapi_gpu_device_get(gpu_id) };
    if !dev.is_null() {
        unsafe { nv_rs_rmapi_gpu_negotiate_dma(gpu_id, nv_rs_rmapi_gpu_dma_bits(gpu_id)) };
    }
    dev.cast()
}

/// Release the device reference returned by nv_rs_uvm_dev_get.
/// # Safety
/// A non-null pointer must carry one owned device reference.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_uvm_dev_put(dev: *mut c_void) {
    if !dev.is_null() {
        unsafe { bindings::put_device(dev.cast()) };
    }
}

unsafe fn alloc_coherent(dev: *mut c_void, bytes: usize) -> Option<(*mut c_void, u64)> {
    let mut dma = 0;
    // SAFETY: The caller retains the device. Request explicit zeroing for the
    // UVM page-table and fault-buffer contracts.
    let cpu = unsafe {
        bindings::dma_alloc_attrs(
            dev.cast(),
            bytes,
            &mut dma,
            bindings::GFP_KERNEL | bindings::__GFP_ZERO,
            0,
        )
    };
    (!cpu.is_null()).then_some((cpu, dma as u64))
}

unsafe fn free_backing(dev: *mut c_void, cpu: *mut c_void, dma: u64, order: u32) {
    if cpu.is_null() {
        return;
    }
    // SAFETY: The caller supplies the device, pointer and order from allocation.
    if dev.is_null() {
        unsafe { bindings::free_pages(cpu as _, order) };
    } else {
        unsafe { bindings::dma_free_attrs(dev.cast(), PAGE_SIZE << order, cpu, dma as _, 0) };
    }
}

/// Allocate a zeroed UVM page using the PCI device or the physical allocator.
/// # Safety
/// Non-null outputs must be writable and a non-null device must remain retained
/// until the page is freed.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_uvm_alloc_pt_page_for_dev(
    dev: *mut c_void,
    dma_out: *mut u64,
    cpu_out: *mut *mut c_void,
) -> i32 {
    if dma_out.is_null() || cpu_out.is_null() {
        return -(bindings::EINVAL as i32);
    }
    if dev.is_null() {
        return unsafe { nv_rs_uvm_alloc_phys_pages(0, dma_out, cpu_out) };
    }
    let Some((cpu, dma)) = (unsafe { alloc_coherent(dev, PAGE_SIZE) }) else {
        return -(bindings::ENOMEM as i32);
    };
    unsafe {
        dma_out.write(dma);
        cpu_out.write(cpu);
    }
    0
}

/// Release a page returned by nv_rs_uvm_alloc_pt_page_for_dev.
/// # Safety
/// All arguments must match a live allocation, or the CPU pointer must be null.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_uvm_free_pt_page_for_dev(
    dev: *mut c_void,
    cpu: *mut c_void,
    dma: u64,
) {
    unsafe { free_backing(dev, cpu, dma, 0) };
}

/// Allocate a zeroed fault ring and transfer its optional device reference.
/// # Safety
/// Non-null outputs must be writable and must not alias.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_uvm_alloc_fault_ring(
    gpu_id: u32,
    dma_out: *mut u64,
    cpu_out: *mut *mut c_void,
    dev_out: *mut *mut c_void,
    entries_out: *mut u32,
) -> i32 {
    if dma_out.is_null() || cpu_out.is_null() || dev_out.is_null() || entries_out.is_null() {
        return -(bindings::EINVAL as i32);
    }
    let dev = nv_rs_uvm_dev_get(gpu_id);
    if dev.is_null() {
        let error = unsafe { nv_rs_uvm_alloc_phys_pages(RING_ORDER, dma_out, cpu_out) };
        if error != 0 {
            return error;
        }
    } else {
        let Some((cpu, dma)) = (unsafe { alloc_coherent(dev, RING_BYTES) }) else {
            unsafe { nv_rs_uvm_dev_put(dev) };
            return -(bindings::ENOMEM as i32);
        };
        unsafe {
            dma_out.write(dma);
            cpu_out.write(cpu);
        }
    }
    unsafe {
        dev_out.write(dev);
        entries_out.write((RING_BYTES / RING_ENTRY_BYTES) as u32);
    }
    0
}

/// Release a fault ring and its optional device reference.
/// # Safety
/// All arguments must match a live allocation, or only the reference will be
/// released if the CPU pointer is null.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_uvm_free_fault_ring(dev: *mut c_void, cpu: *mut c_void, dma: u64) {
    unsafe {
        free_backing(dev, cpu, dma, RING_ORDER);
        nv_rs_uvm_dev_put(dev);
    }
}

/// Allocate zeroed, virtually contiguous CPU storage.
#[no_mangle]
pub extern "C" fn nv_rs_uvm_kvzalloc(size: usize) -> *mut c_void {
    if size == 0 {
        // Linux slab.h uses address 16 as its freeable zero-size sentinel.
        return ptr::without_provenance_mut(16);
    }
    let Ok(layout) = Layout::from_size_align(size, 1) else {
        return ptr::null_mut();
    };
    KVmalloc::alloc(layout, GFP_KERNEL_ACCOUNT | __GFP_ZERO, NumaNode::NO_NODE)
        .map_or(ptr::null_mut(), |buffer| {
            buffer.as_ptr().cast::<u8>().cast()
        })
}

/// Release storage from nv_rs_uvm_kvzalloc.
/// # Safety
/// The pointer must be null or come from one live matching allocation.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_uvm_kvfree(cpu: *mut c_void) {
    unsafe { bindings::kvfree(cpu.cast_const()) };
}

// Direct same-crate calls to native Rust modules.
#[cfg(nv_rs_unified)]
use crate::uvm_page_native::nv_rs_uvm_alloc_phys_pages;

// Standalone FFI declarations for individually compiled oracle and guest modules.
#[cfg(not(nv_rs_unified))]
unsafe extern "C" {
    fn nv_rs_uvm_alloc_phys_pages(order: u32, phys_out: *mut u64, cpu_out: *mut *mut c_void)
            -> i32;
}
