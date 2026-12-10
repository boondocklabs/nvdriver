// SPDX-License-Identifier: MIT
//! CPU backing for stock UVM allocations.

use super::{
    abi::{self, *},
    handle, pointer,
};
#[cfg(not(nv_rs_uvm_resources_standalone))]
use core::pin::Pin;
use core::{
    alloc::Layout,
    ffi::c_void,
    ptr::{self, NonNull},
};
#[cfg(not(nv_rs_uvm_resources_standalone))]
use kernel::{
    alloc::{
        allocator::KVmalloc,
        flags::{__GFP_ZERO, GFP_KERNEL},
        Allocator, NumaNode,
    },
    bindings as b,
};

const MAX_ALLOCATIONS: usize = 1024;
const NO_MEMORY: NV_STATUS = 0x51;
#[cfg(nv_rs_uvm_resources_standalone)]
use super::uvm_platform;

#[cfg(nv_rs_uvm_resources_standalone)]
const PAGE_SHIFT: usize = uvm_platform::PAGE_SHIFT;
#[cfg(not(nv_rs_uvm_resources_standalone))]
const PAGE_SHIFT: usize = b::PAGE_SHIFT as usize;
pub(super) const PAGE_SIZE: usize = 1 << PAGE_SHIFT;

unsafe extern "C" {
    fn nv_rs_uvm_iface_memory_alloc_fb(
        space: u64,
        length: u64,
        gpu_va: *mut u64,
        info: *mut c_void,
    ) -> u32;
    fn nv_rs_uvm_iface_memory_alloc_sys(
        space: u64,
        length: u64,
        pages: *const u64,
        count: u64,
        gpu_va: *mut u64,
        info: *mut c_void,
        cpu_ptr: usize,
    ) -> u32;
    fn nv_rs_uvm_iface_memory_free(space: u64, gpu_va: u64);
    fn nv_rs_uvm_iface_memory_cpu_map(space: u64, gpu_va: u64, length: u64, cpu: *mut u64) -> u32;
}

pub(super) fn page_align(size: usize) -> Option<usize> {
    size.checked_add(PAGE_SIZE - 1)
        .map(|rounded| rounded & !(PAGE_SIZE - 1))
}

#[cfg(all(not(nv_rs_uvm_resources_standalone), target_arch = "x86_64"))]
pub(super) fn direct_phys(cpu: *const c_void) -> u64 {
    let base = unsafe { ptr::read_volatile(&raw const b::page_offset_base) };
    cpu.addr().wrapping_sub(base) as u64
}

#[cfg(all(
    not(nv_rs_uvm_resources_standalone),
    target_arch = "aarch64",
    CONFIG_DEBUG_VIRTUAL
))]
pub(super) fn direct_phys(cpu: *const c_void) -> u64 {
    unsafe extern "C" {
        fn __virt_to_phys(address: usize) -> u64;
    }
    // Use the kernel's checked translation when the caller's build enables it.
    unsafe { __virt_to_phys(cpu.addr()) }
}

#[cfg(all(
    not(nv_rs_uvm_resources_standalone),
    target_arch = "aarch64",
    not(CONFIG_DEBUG_VIRTUAL)
))]
pub(super) fn direct_phys(cpu: *const c_void) -> u64 {
    // This path receives only linear-map addresses from the page or kmalloc
    // allocator. Linux's arm64 __lm_to_phys uses PAGE_OFFSET and PHYS_OFFSET.
    const PAGE_OFFSET: u64 = 0u64.wrapping_sub(1u64 << b::CONFIG_ARM64_VA_BITS);
    let address = ((cpu.addr() as i64) << 8 >> 8) as u64;
    let start = unsafe { ptr::read_volatile(&raw const b::memstart_addr) } as u64;
    address.wrapping_sub(PAGE_OFFSET).wrapping_add(start)
}

#[derive(Clone, Copy)]
pub(super) enum BufferKind {
    ZeroedBytes,
    PhysicalAddresses,
}

impl BufferKind {
    pub(super) fn zeroed(self) -> bool {
        matches!(self, Self::ZeroedBytes)
    }
}

struct Buffer {
    ptr: NonNull<u8>,
}

// The buffer is exclusively owned by one allocation or by the locked table.
unsafe impl Send for Buffer {}

impl Buffer {
    fn allocate(size: usize, kind: BufferKind) -> Option<Self> {
        let layout = Layout::from_size_align(size, 1).ok()?;
        #[cfg(nv_rs_uvm_resources_standalone)]
        let ptr = uvm_platform::allocate(layout.size(), kind)?;
        #[cfg(not(nv_rs_uvm_resources_standalone))]
        let ptr = {
            let flags = if kind.zeroed() {
                GFP_KERNEL | __GFP_ZERO
            } else {
                GFP_KERNEL
            };
            KVmalloc::alloc(layout, flags, NumaNode::NO_NODE)
                .ok()?
                .cast()
        };
        Some(Self { ptr })
    }

    fn cpu(&self) -> *mut c_void {
        self.ptr.as_ptr().cast()
    }

    fn page_phys(&self, index: usize) -> u64 {
        let page = unsafe { self.ptr.as_ptr().add(index << PAGE_SHIFT) };
        #[cfg(nv_rs_uvm_resources_standalone)]
        return unsafe { uvm_platform::page_phys(page) };
        #[cfg(not(nv_rs_uvm_resources_standalone))]
        if unsafe { b::is_vmalloc_addr(page.cast()) } {
            (unsafe { b::vmalloc_to_pfn(page.cast()) } as u64) << PAGE_SHIFT
        } else {
            direct_phys(page.cast())
        }
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        #[cfg(nv_rs_uvm_resources_standalone)]
        unsafe {
            uvm_platform::free(self.ptr)
        };
        #[cfg(not(nv_rs_uvm_resources_standalone))]
        unsafe {
            b::kvfree(self.cpu().cast_const())
        };
    }
}

enum Backing {
    Bridge(Buffer),
    Rm,
}

impl Backing {
    fn cpu(&self) -> Option<*mut c_void> {
        match self {
            Self::Bridge(buffer) => Some(buffer.cpu()),
            Self::Rm => None,
        }
    }
}

struct Allocation {
    space: u64,
    address: u64,
    backing: Backing,
}

#[cfg(not(nv_rs_uvm_resources_standalone))]
kernel::sync::global_lock! {
    unsafe(uninit) static ALLOCATIONS: Mutex<[Option<Allocation>; MAX_ALLOCATIONS]> =
        [const { None }; MAX_ALLOCATIONS];
}

#[cfg(nv_rs_uvm_resources_standalone)]
static ALLOCATIONS: uvm_platform::GlobalMutex<[Option<Allocation>; MAX_ALLOCATIONS]> =
    uvm_platform::GlobalMutex::new([const { None }; MAX_ALLOCATIONS]);

pub(super) fn init() {
    #[cfg(nv_rs_uvm_resources_standalone)]
    unsafe {
        ALLOCATIONS.init(c"nv_rs_uvm_allocations")
    };
    #[cfg(not(nv_rs_uvm_resources_standalone))]
    unsafe {
        ALLOCATIONS.init()
    };
}

pub(super) fn drain() {
    for index in 0..MAX_ALLOCATIONS {
        let entry = ALLOCATIONS.lock()[index].take();
        if let Some(entry) = entry {
            unsafe { nv_rs_uvm_iface_memory_free(entry.space, entry.address) };
        }
    }
}

fn store(space: u64, address: u64, backing: Backing) -> bool {
    let mut allocations = ALLOCATIONS.lock();
    let Some(slot) = allocations.iter_mut().find(|slot| slot.is_none()) else {
        return false;
    };
    *slot = Some(Allocation {
        space,
        address,
        backing,
    });
    true
}

fn find(space: u64, address: u64) -> Option<*mut c_void> {
    ALLOCATIONS
        .lock()
        .iter()
        .flatten()
        .find(|entry| entry.space == space && entry.address == address)
        .and_then(|entry| entry.backing.cpu())
}

fn remove(space: u64, address: u64) -> Option<Allocation> {
    ALLOCATIONS
        .lock()
        .iter_mut()
        .find(|slot| {
            slot.as_ref()
                .is_some_and(|entry| entry.space == space && entry.address == address)
        })
        .and_then(Option::take)
}

uvm_abi! {
    fn nvUvmInterfaceMemoryAllocFB(space: uvmGpuAddressSpaceHandle, length: NvLength, gpu: *mut UvmGpuPointer, info: *mut UvmGpuAllocInfo) -> NV_STATUS {
        let space = handle(space);
        let status = unsafe { nv_rs_uvm_iface_memory_alloc_fb(space, length, gpu, info.cast()) };
        if status == NV_OK && !gpu.is_null() && length != 0 {
            let address = unsafe { gpu.read() };
            if !Buffer::allocate(length as usize, BufferKind::ZeroedBytes).is_some_and(|buffer| store(space, address, Backing::Bridge(buffer))) {
                unsafe { nv_rs_uvm_iface_memory_free(space, address) };
                return NO_MEMORY;
            }
        }
        let address = if status != NV_OK || gpu.is_null() { 0 } else { unsafe { gpu.read() } };
        trace_abi!("MemoryAllocFB(vas=0x%llx, len=0x%llx) -> st=0x%x va=0x%llx", space, length, status, address);
        status
    }
}

uvm_abi! {
    fn nvUvmInterfaceMemoryAllocSys(space: uvmGpuAddressSpaceHandle, length: NvLength, gpu: *mut UvmGpuPointer, info: *mut UvmGpuAllocInfo) -> NV_STATUS {
        let space = handle(space);
        if length == 0 || gpu.is_null() || info.is_null() {
            return NV_ERR_INVALID_ARGUMENT;
        }
        let Some(rounded) = page_align(length as usize) else {
            return NV_ERR_INVALID_ARGUMENT;
        };
        let count = rounded >> PAGE_SHIFT;
        let Some(buffer) = Buffer::allocate(rounded, BufferKind::ZeroedBytes) else {
            return NO_MEMORY;
        };
        let Some(pages) = Buffer::allocate(count * size_of::<u64>(), BufferKind::PhysicalAddresses) else {
            return NO_MEMORY;
        };
        let physical = pages.cpu().cast::<u64>();
        for index in 0..count {
            unsafe { physical.add(index).write(buffer.page_phys(index)) };
        }
        let cpu = buffer.ptr.cast::<c_void>();
        // RM consumes this pointer on every outcome. It may keep the allocation
        // after a failed map until it can confirm the GPU has stopped using it.
        core::mem::forget(buffer);
        let status = unsafe {
            nv_rs_uvm_iface_memory_alloc_sys(space, length, physical, count as u64, gpu, info.cast(), cpu.as_ptr().addr())
        };
        drop(pages);
        if status != NV_OK || gpu.is_null() {
            return status;
        }
        let address = unsafe { gpu.read() };
        if !store(space, address, Backing::Rm) {
            unsafe { nv_rs_uvm_iface_memory_free(space, address) };
            return NO_MEMORY;
        }
        trace_abi!("MemoryAllocSys(vas=0x%llx, len=0x%llx) -> st=0x%x va=0x%llx", space, length, status, address);
        status
    }
}

uvm_abi! {
    fn nvUvmInterfaceMemoryCpuMap(space: uvmGpuAddressSpaceHandle, gpu: UvmGpuPointer, length: NvLength, cpu: *mut *mut c_void, _page_size: NvU64) -> NV_STATUS {
        if cpu.is_null() {
            return NV_ERR_INVALID_ARGUMENT;
        }
        let space = handle(space);
        let mut value = 0;
        let status = unsafe { nv_rs_uvm_iface_memory_cpu_map(space, gpu, length, &mut value) };
        if status == NV_OK {
            unsafe { cpu.write(find(space, gpu).unwrap_or_else(|| pointer(value))) };
        }
        status
    }
}

uvm_abi! {
    fn nvUvmInterfaceMemoryFree(space: uvmGpuAddressSpaceHandle, gpu: UvmGpuPointer) {
        let space = handle(space);
        let removed = remove(space, gpu);
        unsafe { nv_rs_uvm_iface_memory_free(space, gpu) };
        drop(removed);
    }
}
