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
const RING_ENTRY_BYTES: usize = 32;
const TO_DEVICE: bindings::dma_data_direction = bindings::dma_data_direction::DMA_TO_DEVICE;

#[cfg(not(nv_rs_unified))]
unsafe extern "C" {
    fn nv_rs_rmapi_gpu_device_get(gpu_id: u32) -> *mut c_void;
    fn nv_rs_rmapi_gpu_dma_bits(gpu_id: u32) -> u32;
    fn nv_rs_rmapi_gpu_negotiate_dma(gpu_id: u32, bits: u32);


}

/// Look up a GPU and negotiate its DMA mask while holding a device reference.
#[no_mangle]
pub extern "C" fn nv_rs_uvm_dev_get(gpu_id: u32) -> *mut c_void {
    get_device(gpu_id)
}

pub(crate) fn get_device(gpu_id: u32) -> *mut c_void {
    #[cfg(nv_rs_unified)]
    {
        use crate::rmapi_ioctl_native::rmapi_device_state::{ensure_default_dma, nv_rs_rmapi_gpu_device_get};
        let dev = nv_rs_rmapi_gpu_device_get(gpu_id);
        if !dev.is_null() { ensure_default_dma(gpu_id); }
        dev.cast()
    }
    #[cfg(not(nv_rs_unified))]
    unsafe {
        let dev = nv_rs_rmapi_gpu_device_get(gpu_id);
        if !dev.is_null() { nv_rs_rmapi_gpu_negotiate_dma(gpu_id, nv_rs_rmapi_gpu_dma_bits(gpu_id)); }
        dev
    }
}

/// Release the device reference returned by nv_rs_uvm_dev_get.
/// # Safety
/// A non-null pointer must carry one owned device reference.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_uvm_dev_put(dev: *mut c_void) {
    unsafe { put_device(dev) };
}

unsafe fn put_device(dev: *mut c_void) {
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
            bindings::GFP_KERNEL_ACCOUNT | bindings::__GFP_ZERO,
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
    coherent_out: *mut bool,
) -> i32 {
    // SAFETY: the caller guarantees the outputs and device for a single page.
    unsafe { nv_rs_uvm_alloc_pt_block_for_dev(dev, PAGE_SIZE as u32, dma_out, cpu_out, coherent_out) }
}

fn pt_order(bytes: u32) -> Option<u32> {
    (bytes.is_power_of_two() && bytes <= 256 * 1024)
        .then(|| bytes.ilog2().saturating_sub(PAGE_SIZE.ilog2()))
}

/// # Safety
/// Outputs are writable and the PCI device remains held to the matching free.
pub(crate) unsafe fn nv_rs_uvm_alloc_pt_block_for_dev(
    dev: *mut c_void, bytes: u32, dma_out: *mut u64, cpu_out: *mut *mut c_void, coherent_out: *mut bool,
) -> i32 {
    let Some(order) = pt_order(bytes) else { return -(bindings::EINVAL as i32) };
    let span = PAGE_SIZE << order;
    if dma_out.is_null() || cpu_out.is_null() || coherent_out.is_null() {
        return -(bindings::EINVAL as i32);
    }
    unsafe { coherent_out.write(false) };
    if dev.is_null() {
        return unsafe { nv_rs_uvm_alloc_phys_pages(order, dma_out, cpu_out) };
    }
    let device = dev.cast::<bindings::device>();
    let mask = unsafe { (*device).dma_mask.as_ref().copied().unwrap_or(0) };
    let bus_limit = unsafe { (*device).bus_dma_limit };
    let limit = if bus_limit == 0 { mask } else { mask.min(bus_limit) };
    // A non-null pool may force bounce copies; never stream GPU PTEs through it.
    if unsafe { (*device).dma_io_tlb_mem.is_null() } && limit > u32::MAX as u64 {
        let mut phys = 0u64;
        let mut cpu = ptr::null_mut();
        let rc = unsafe { nv_rs_uvm_alloc_phys_pages(order, &mut phys, &mut cpu) };
        if rc != 0 { return rc }
        if phys.checked_add(span as u64 - 1).is_some_and(|end| end <= limit) {
            let page = uvm_direct_page(cpu);
            let dma = unsafe { bindings::dma_map_page_attrs(device, page, 0, span, TO_DEVICE, 0) };
            #[cfg(CONFIG_DMA_API_DEBUG)]
            unsafe { bindings::debug_dma_mapping_error(device, dma) };
            if dma != bindings::dma_addr_t::MAX && (dma as u64).checked_add(span as u64 - 1).is_some_and(|end| end <= limit) {
                unsafe {
                    dma_out.write(dma as u64);
                    cpu_out.write(cpu);
                }
                return 0;
            }
            if dma != bindings::dma_addr_t::MAX {
                // SAFETY: the successful but out-of-range mapping still belongs to this block.
                unsafe { bindings::dma_unmap_page_attrs(device, dma, span, TO_DEVICE, 0) };
            }
        }
        // SAFETY: no live DMA mapping remains for this allocation.
        unsafe { bindings::free_pages(cpu as _, order) };
    }
    let Some((cpu, dma)) = (unsafe { alloc_coherent(dev, span) }) else {
        return -(bindings::ENOMEM as i32);
    };
    unsafe {
        dma_out.write(dma);
        cpu_out.write(cpu);
        coherent_out.write(true);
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
    coherent: bool,
) {
    // SAFETY: this is the single-page counterpart to the allocator above.
    unsafe { nv_rs_uvm_free_pt_block_for_dev(dev, PAGE_SIZE as u32, cpu, dma, coherent) }
}

/// # Safety
/// All parameters must identify the same live block returned by the allocator.
pub(crate) unsafe fn nv_rs_uvm_free_pt_block_for_dev(
    dev: *mut c_void, bytes: u32, cpu: *mut c_void, dma: u64, coherent: bool,
) {
    let Some(order) = pt_order(bytes) else { return };
    if cpu.is_null() { return }
    if !dev.is_null() && !coherent {
        unsafe {
            bindings::dma_unmap_page_attrs(dev.cast(), dma, PAGE_SIZE << order, TO_DEVICE, 0);
            bindings::free_pages(cpu as _, order);
        }
    } else {
        unsafe { free_backing(dev, cpu, dma, order) };
    }
}

/// Publish one GPU page-table word through its coherent or streaming DMA mapping.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_uvm_write64_for_dev(
    dev: *mut c_void,
    cpu: *mut c_void,
    dma: u64,
    coherent: bool,
    offset: u32,
    value: u64,
) {
    unsafe { store_page_batch(dev, cpu, dma, coherent, offset, 1, |_| value) };
}

/// Publish a bounded batch in a single streaming DMA synchronization.
pub(crate) unsafe fn store_page_batch(
    dev: *mut c_void,
    cpu: *mut c_void,
    dma: u64,
    coherent: bool,
    offset: u32,
    count: usize,
    value: impl Fn(usize) -> u64,
) {
    // SAFETY: the caller supplies the mapped page and immutable source.
    unsafe { store_block_batch(dev, cpu, dma, coherent, PAGE_SIZE as u32, offset, count, value) };
}

/// # Safety
/// The pinned GPU table mapping must cover the specified size.
pub(crate) unsafe fn nv_rs_uvm_write64_block_for_dev(
    dev: *mut c_void, cpu: *mut c_void, dma: u64, coherent: bool, span: u32, offset: u32, value: u64,
) -> bool {
    // SAFETY: the same live mapping covers this checked single-word store.
    unsafe { store_block_batch(dev, cpu, dma, coherent, span, offset, 1, |_| value) }
}

/// # Safety
/// The UVM lock protects a mapped block of `span` bytes through both synchronizations.
pub(crate) unsafe fn store_block_batch(
    dev: *mut c_void, cpu: *mut c_void, dma: u64, coherent: bool, span: u32,
    offset: u32, count: usize, value: impl Fn(usize) -> u64,
) -> bool {
    if pt_order(span).is_none() { return false; }
    let span = span as usize;
    let offset = offset as usize;
    if cpu.is_null() || offset % 8 != 0 || offset >= span || count > (span - offset) / 8 || count == 0 {
        return false;
    }
    let bytes = count * 8;
    let streaming = !dev.is_null() && !coherent;
    // SAFETY: alignment and every byte of the pinned range were checked above.
    unsafe {
        if streaming {
            bindings::__dma_sync_single_for_cpu(dev.cast(), dma + offset as u64, bytes, TO_DEVICE);
        }
        bindings::smp_wmb();
        let words = cpu.byte_add(offset).cast::<u64>();
        for index in 0..count {
            words.add(index).write_volatile(value(index));
        }
        bindings::smp_wmb();
        if streaming {
            bindings::__dma_sync_single_for_device(dev.cast(), dma + offset as u64, bytes, TO_DEVICE);
        }
    }
    true
}

/// Give the scheduler a chance to run between page-table retirement batches.
pub(crate) fn reschedule() {
    unsafe { bindings::schedule() };
}

/// The Pascal cursor is 14 bits wide. GV100 requests 512 entries.
fn ring_layout(entries: u32) -> Result<(usize, u32), i32> {
    if !(1..=0x3fff).contains(&entries) {
        return Err(-(bindings::EINVAL as i32));
    }
    let pages = (entries as usize * RING_ENTRY_BYTES).div_ceil(PAGE_SIZE);
    Ok((pages * PAGE_SIZE, pages.next_power_of_two().trailing_zeros()))
}

/// Return the DMA address, CPU mapping and retained device (null for physical pages).
#[cfg_attr(not(nv_rs_unified), no_mangle)]
pub(crate) fn allocate_fault_ring(
    gpu_id: u32,
    entries: u32,
) -> Result<(u64, *mut c_void, *mut c_void), i32> {
    let (bytes, order) = ring_layout(entries)?;
    let dev = get_device(gpu_id);
    if dev.is_null() {
        let (dma, cpu) = crate::uvm_page_native::allocate_physical(order)?;
        return Ok((dma, cpu, dev));
    }
    // SAFETY: get_device retained the device for this allocation.
    match unsafe { alloc_coherent(dev, bytes) } {
        Some((cpu, dma)) => Ok((dma, cpu, dev)),
        None => {
            unsafe { put_device(dev) };
            Err(-(bindings::ENOMEM as i32))
        }
    }
}

/// # Safety
/// The allocation must be live, match the original entry count, and have no pending DMA.
#[cfg_attr(not(nv_rs_unified), no_mangle)]
pub(crate) unsafe fn release_fault_ring(dev: *mut c_void, cpu: *mut c_void, dma: u64, entries: u32) {
    let Ok((bytes, order)) = ring_layout(entries) else { return };
    if dev.is_null() {
        unsafe { free_backing(dev, cpu, dma, order) };
    } else {
        // DMA allocations take the page-rounded byte length, not the buddy order.
        unsafe {
            bindings::dma_free_attrs(dev.cast(), bytes, cpu, dma as _, 0);
            put_device(dev);
        }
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

// Direct same-crate calls to the page adapter.
use crate::uvm_page_native::{
    direct_page as uvm_direct_page, nv_rs_uvm_alloc_phys_pages, nv_rs_uvm_write64,
};
