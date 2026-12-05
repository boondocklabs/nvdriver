// SPDX-License-Identifier: MIT

//! Verify the UVM CPU-to-DMA cache against the guest's page descriptors.

use core::{
    ffi::c_void,
    mem::size_of,
    ptr,
    sync::atomic::{AtomicI32, Ordering},
};
use kernel::{bindings as b, prelude::*};

const __LOG_PREFIX: &[u8] = b"nv_rs_edu_test\0";
const GFP_COMP: b::gfp_t = 1 << b::___GFP_COMP_BIT;
const PAGE_SIZE: usize = b::PAGE_SIZE;
const PAGE_SHIFT: u32 = b::PAGE_SHIFT;
const EIO: i32 = -(b::EIO as i32);

unsafe extern "C" {
    #[cfg(CONFIG_DEBUG_VIRTUAL)]
    fn __phys_addr(address: usize) -> usize;
    fn nv_rs_uvm_alloc_pt_page(phys: *mut u64, cpu: *mut *mut c_void) -> i32;
    fn nv_rs_uvm_cpu_to_phys(cpu: *mut c_void) -> u64;
    fn nv_rs_uvm_cpu_to_dma(gpu_id: u32, cpu: *mut c_void) -> u64;
    fn nv_rs_uvm_dma_page_get(cpu: *mut c_void) -> *mut b::page;
    fn nv_rs_uvm_dma_page_put(page: *mut b::page);
    fn nv_rs_uvm_free_pt_page(cpu: *mut c_void);
    fn nv_rs_uvm_unmap_cpu_dma(cpu: *mut c_void);
    fn nv_rs_uvm_unmap_gpu_dev(device: *mut b::device);
    fn nv_rs_uvm_write32(cpu: *mut c_void, offset: u32, value: u32);
    fn nv_rs_uvm_write64(cpu: *mut c_void, offset: u32, value: u64);
}

fn linear_map() -> usize {
    unsafe { ptr::read_volatile(&raw const b::page_offset_base) }
}

fn page_array() -> usize {
    unsafe { ptr::read_volatile(&raw const b::vmemmap_base) }
}

// The EDU fixture builds for x86-64. Read Linux's linear map and sparse
// page array directly to obtain expectations without calling the UVM helpers.
#[no_mangle]
extern "C" fn vm_edu_linear_physical(cpu: *mut c_void) -> usize {
    #[cfg(CONFIG_DEBUG_VIRTUAL)]
    let phys = unsafe { __phys_addr(cpu.addr()) };
    #[cfg(not(CONFIG_DEBUG_VIRTUAL))]
    let phys = cpu.addr() - linear_map();
    phys
}

fn page_for_address(cpu: *mut c_void) -> *mut b::page {
    let phys = vm_edu_linear_physical(cpu);
    ptr::with_exposed_provenance_mut(page_array() + (phys >> PAGE_SHIFT) * size_of::<b::page>())
}

fn physical_page(page: *mut b::page) -> usize {
    ((page.addr() - page_array()) / size_of::<b::page>()) << PAGE_SHIFT
}

unsafe fn refcount(page: *mut b::page) -> i32 {
    // The fixture owns a live reference throughout the check.
    unsafe { AtomicI32::from_ptr(&raw mut (*page)._refcount.counter) }.load(Ordering::Relaxed)
}

unsafe fn check_dma_mapping(
    device: *mut b::device,
    gpu_id: u32,
    cpu: *mut c_void,
    head: *mut b::page,
) -> i32 {
    unsafe {
        let exact = nv_rs_uvm_dma_page_get(cpu);
        let matches = exact == page_for_address(cpu) && refcount(head) == 2;
        nv_rs_uvm_dma_page_put(exact);
        if !matches || refcount(head) != 1 {
            return EIO;
        }

        let status = (|| {
            let first = nv_rs_uvm_cpu_to_dma(gpu_id, cpu);
            let cached = nv_rs_uvm_cpu_to_dma(gpu_id, cpu);
            if first == 0 || first != cached || refcount(head) != 2 {
                return EIO;
            }

            nv_rs_uvm_unmap_gpu_dev(device);
            if refcount(head) != 1 {
                return EIO;
            }

            let remapped = nv_rs_uvm_cpu_to_dma(gpu_id, cpu);
            if remapped == 0 || refcount(head) != 2 {
                return EIO;
            }

            nv_rs_uvm_unmap_cpu_dma(cpu);
            if refcount(head) == 1 {
                0
            } else {
                EIO
            }
        })();
        nv_rs_uvm_unmap_cpu_dma(cpu);
        status
    }
}

unsafe fn check_allocated_page(
    device: *mut b::device,
    gpu_id: u32,
    phys: u64,
    cpu: *mut c_void,
) -> i32 {
    let page = page_for_address(cpu);
    let bytes = cpu.cast::<u8>();
    unsafe {
        if phys != physical_page(page) as u64
            || phys != nv_rs_uvm_cpu_to_phys(bytes.add(1).cast())
            || !b::memchr_inv(cpu, 0, PAGE_SIZE).is_null()
        {
            return EIO;
        }
        let end = PAGE_SIZE - size_of::<u64>();
        nv_rs_uvm_write32(cpu, 1, 0x01234567);
        nv_rs_uvm_write64(cpu, end as u32, 0xfedcba9876543210);
        nv_rs_uvm_write32(cpu, PAGE_SIZE as u32 - 1, 0);
        if u32::from_le(bytes.add(1).cast::<u32>().read_unaligned()) != 0x01234567
            || u64::from_le(bytes.add(end).cast::<u64>().read_unaligned()) != 0xfedcba9876543210
        {
            return EIO;
        }
        check_dma_mapping(device, gpu_id, cpu, page)
    }
}

#[no_mangle]
unsafe extern "C" fn vm_uvm_dma_ledger_check(device: *mut b::device, gpu_id: u32) -> i32 {
    let mut phys = 0;
    let mut cpu = ptr::null_mut();
    unsafe {
        let status = nv_rs_uvm_alloc_pt_page(&mut phys, &mut cpu);
        if status != 0 {
            return status;
        }
        let status = check_allocated_page(device, gpu_id, phys, cpu);
        nv_rs_uvm_free_pt_page(cpu);
        if status != 0 {
            return status;
        }

        // Map the tail while proving that references stay on the compound head.
        let head = b::alloc_pages(b::GFP_KERNEL | GFP_COMP, 1);
        if head.is_null() {
            return -(b::ENOMEM as i32);
        }
        let tail = ptr::with_exposed_provenance_mut(linear_map() + physical_page(head.add(1)));
        let status = check_dma_mapping(device, gpu_id, tail, head);
        b::__free_pages(head, 1);
        if status == 0 {
            pr_info!("NV_RS_VM_UVM_DMA_LEDGER_OK\n");
        } else {
            pr_err!("NV_RS_VM_FAIL UVM DMA ledger references\n");
        }
        status
    }
}
