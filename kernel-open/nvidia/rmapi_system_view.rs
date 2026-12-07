// SPDX-License-Identifier: MIT

//! Kernel views and physical addresses of RMAPI system-memory allocations.

use core::{ffi::c_void, ptr};
use kernel::bindings as b;

use super::rmapi_file::nv_rs_rmapi_alloc_put;

const INVALID_ARGUMENT: u32 = 0x1f;
const NO_MEMORY: u32 = 0x51;
const OBJECT_NOT_FOUND: u32 = 0x57;
const PAGE_SIZE: u64 = 1 << b::PAGE_SHIFT;

#[repr(C)]
pub(super) struct Allocation {
    pub(super) token: u64,
    pub(super) count: u64,
    pub(super) cache: u32,
    pub(super) contiguous: bool,
    pub(super) user_pinned: bool,
    pub(super) writable: bool,
    pub(super) kernel_uc: bool,
    pub(super) sources: *mut *mut Allocation,
    pub(super) source_count: u64,
    pub(super) kernel: *mut c_void,
    pub(super) coherent_cpu: *mut c_void,
    pub(super) coherent_dma: b::dma_addr_t,
    pub(super) coherent_dev: *mut b::device,
    pub(super) coherent_bytes: usize,
    pub(super) external: *mut super::rmapi_external::External,
    pub(super) pages: [*mut b::page; 0],
}

#[allow(improper_ctypes)]
unsafe extern "C" {
    static mut nv_rs_rmapi_alloc_lock: b::mutex;
    fn nv_rs_file_map_insert_alloc(
        owner: u64, allocation: *mut Allocation, page: u64, protection: u32, caching: u32,
    ) -> i32;
    fn vmap(pages: *mut *mut b::page, count: u32, flags: usize, protection: b::pgprot_t) -> *mut c_void;
    fn vunmap(address: *mut c_void);
}

pub(super) struct AllocLock;

impl AllocLock {
    pub(super) fn lock() -> Self {
        unsafe { b::mutex_lock(&raw mut nv_rs_rmapi_alloc_lock) };
        Self
    }

    pub(super) fn find(&self, token: u64) -> Result<*mut Allocation, u32> {
        let allocation = unsafe { nv_rs_alloc_reg_find(token).cast::<Allocation>() };
        if allocation.is_null() { Err(INVALID_ARGUMENT) } else { Ok(allocation) }
    }
}

impl Drop for AllocLock {
    fn drop(&mut self) {
        unsafe { b::mutex_unlock(&raw mut nv_rs_rmapi_alloc_lock) };
    }
}

fn status(result: Result<(), u32>) -> u32 {
    result.err().unwrap_or(0)
}

pub(super) fn physical(page: *mut b::page) -> u64 {
    super::page_layout::physical(page) as u64
}

pub(super) unsafe fn page_at(allocation: *mut Allocation, index: u64) -> *mut b::page {
    unsafe { (&raw const (*allocation).pages).cast::<*mut b::page>().add(index as usize).read() }
}

#[cfg(target_arch = "x86_64")]
unsafe fn protection(allocation: *mut Allocation) -> b::pgprot_t {
    const KERNEL: usize = (1 << b::_PAGE_BIT_PRESENT)
        | (1 << b::_PAGE_BIT_RW)
        | (1 << b::_PAGE_BIT_ACCESSED)
        | (1 << b::_PAGE_BIT_DIRTY)
        | (1 << b::_PAGE_BIT_NX)
        | (1 << b::_PAGE_BIT_GLOBAL);
    unsafe {
        let uncached = (*allocation).kernel_uc;
        let combine = uncached && (*allocation).user_pinned && (*allocation).cache == 2;
        let cache_bits = if uncached && !combine {
            b::cachemode2protval(b::page_cache_mode__PAGE_CACHE_MODE_UC)
        } else {
            0
        };
        let encryption = ptr::read_volatile(&raw const b::sme_me_mask) as usize;
        let mask = ptr::read_volatile(&raw const b::__default_kernel_pte_mask);
        let protection = b::pgprot_t { pgprot: (KERNEL | encryption | cache_bits) & mask };
        if combine {
            b::pgprot_writecombine(protection)
        } else {
            protection
        }
    }
}

pub(super) use super::page_layout::direct_address;

#[cfg(target_arch = "aarch64")]
unsafe fn protection(_: *mut Allocation) -> b::pgprot_t {
    super::arm64_page_protection::kernel_page()
}

unsafe fn uses_vmap(allocation: *mut Allocation) -> bool {
    unsafe { ((*allocation).count > 1 || (*allocation).user_pinned) && (*allocation).coherent_cpu.is_null() }
}

unsafe fn ensure_mapped(allocation: *mut Allocation) -> Result<*mut u8, u32> {
    unsafe {
        if !(*allocation).external.is_null() {
            return Err(INVALID_ARGUMENT);
        }
        if (*allocation).kernel.is_null() && !(*allocation).coherent_cpu.is_null() {
            (*allocation).kernel = (*allocation).coherent_cpu;
        }
        if (*allocation).kernel.is_null() {
            const VM_MAP: usize = 0x4;
            (*allocation).kernel = if uses_vmap(allocation) {
                let count = u32::try_from((*allocation).count).map_err(|_| INVALID_ARGUMENT)?;
                let pages = (&raw mut (*allocation).pages).cast::<*mut b::page>();
                vmap(pages, count, VM_MAP, protection(allocation))
            } else {
                direct_address(page_at(allocation, 0))
            };
        }
        if (*allocation).kernel.is_null() {
            return Err(NO_MEMORY);
        }
        Ok((*allocation).kernel.cast())
    }
}

unsafe fn region(token: u64, offset: u64, length: u64, action: impl FnOnce(*mut u8)) -> u32 {
    status((|| unsafe {
        let lock = AllocLock::lock();
        let allocation = lock.find(token)?;
        let size = (*allocation).count.checked_mul(PAGE_SIZE).ok_or(INVALID_ARGUMENT)?;
        if offset > size || length > size - offset {
            return Err(INVALID_ARGUMENT);
        }
        action(ensure_mapped(allocation)?.add(offset as usize));
        Ok(())
    })())
}

// The caller owns the allocation and excludes other kernel mapping changes.
#[no_mangle]
pub(super) unsafe extern "C" fn nv_rs_rmapi_alloc_unmap(allocation: *mut Allocation) {
    unsafe {
        let address = (*allocation).kernel;
        if !address.is_null() && uses_vmap(allocation) {
            vunmap(address);
        }
        if (*allocation).coherent_cpu.is_null() {
            (*allocation).kernel = ptr::null_mut();
        }
    }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_os_kernel_unmap(token: u64) {
    let lock = AllocLock::lock();
    if let Ok(allocation) = lock.find(token) {
        unsafe { nv_rs_rmapi_alloc_unmap(allocation) };
    }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_os_kernel_map(token: u64, size: u64) -> u32 {
    unsafe { region(token, 0, size, |_| {}) }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_os_kernel_map_va(token: u64, offset: u64, size: u64, out: *mut u64) -> u32 {
    if out.is_null() || size == 0 {
        return INVALID_ARGUMENT;
    }
    unsafe { region(token, offset, size, |address| out.write(address.expose_provenance() as u64)) }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_os_kernel_read_u64(token: u64, offset: u64, out: *mut u64) -> u32 {
    if out.is_null() || offset & 7 != 0 {
        return INVALID_ARGUMENT;
    }
    unsafe { region(token, offset, 8, |address| out.write(address.cast::<u64>().read_volatile())) }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_os_kernel_write(
    gpu_id: u32, token: u64, offset: u64, bytes: *const u8, len: usize,
) -> u32 {
    if bytes.is_null() {
        return INVALID_ARGUMENT;
    }
    unsafe {
        region(token, offset, len as u64, |address| {
            super::rmapi_host_dma::sync_range(
                nv_rs_alloc_reg_find(token).cast(), gpu_id, offset, len, false,
            );
            match len {
                4 if offset & 3 == 0 => {
                    let value = bytes.cast::<u32>().read_unaligned();
                    b::smp_wmb();
                    address.cast::<u32>().write_volatile(value);
                }
                8 if offset & 7 == 0 => {
                    let value = bytes.cast::<u64>().read_unaligned();
                    b::smp_wmb();
                    address.cast::<u64>().write_volatile(value);
                }
                _ => {
                    #[cfg(nv_rs_unified)]
                    crate::mem_ops_native::copy_bytes(address, bytes, len);
                    #[cfg(not(nv_rs_unified))]
                    ptr::copy_nonoverlapping(bytes, address, len);
                }
            }
            super::rmapi_host_dma::sync_range(
                nv_rs_alloc_reg_find(token).cast(), gpu_id, offset, len, true,
            );
        })
    }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_os_kernel_read(
    gpu_id: u32, token: u64, offset: u64, bytes: *mut u8, len: usize,
) -> u32 {
    if bytes.is_null() {
        return INVALID_ARGUMENT;
    }
    unsafe {
        region(token, offset, len as u64, |address| {
            super::rmapi_host_dma::sync_range(
                nv_rs_alloc_reg_find(token).cast(), gpu_id, offset, len, false,
            );
            #[cfg(nv_rs_unified)]
            crate::mem_ops_native::copy_bytes(bytes, address, len);
            #[cfg(not(nv_rs_unified))]
            ptr::copy_nonoverlapping(address, bytes, len);
        })
    }
}

#[no_mangle]
unsafe extern "C" fn nv_rs_rmapi_os_page_phys(token: u64, page: u64, out: *mut u64) -> u32 {
    status((|| unsafe {
        let lock = AllocLock::lock();
        let allocation = lock.find(token)?;
        if out.is_null() || page >= (*allocation).count {
            return Err(INVALID_ARGUMENT);
        }
        let external = (*allocation).external;
        out.write(if external.is_null() {
            physical(page_at(allocation, page))
        } else {
            super::rmapi_external::address(external, page)
        });
        Ok(())
    })())
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_os_user_map(token: u64, page: u64, offset: u32, out: *mut u64) -> u32 {
    status((|| unsafe {
        let lock = AllocLock::lock();
        let allocation = lock.find(token)?;
        if out.is_null() || !(*allocation).external.is_null() || page >= (*allocation).count || u64::from(offset) >= PAGE_SIZE {
            return Err(INVALID_ARGUMENT);
        }
        out.write(physical(page_at(allocation, page)) + u64::from(offset));
        Ok(())
    })())
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_os_match_offset(token: u64, address: u64, out: *mut u64) -> u32 {
    status((|| unsafe {
        if out.is_null() {
            return Err(OBJECT_NOT_FOUND);
        }
        let lock = AllocLock::lock();
        let allocation = lock.find(token).map_err(|_| OBJECT_NOT_FOUND)?;
        if !(*allocation).external.is_null() {
            return Err(OBJECT_NOT_FOUND);
        }
        let page = (0..(*allocation).count)
            .find(|index| physical(page_at(allocation, *index)) == address)
            .ok_or(OBJECT_NOT_FOUND)?;
        out.write(page);
        Ok(())
    })())
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_os_add_context(
    descriptor: i32, protection: u32, token: u64, page: u64, caching: u32,
) -> u32 {
    const STATE_IN_USE: u32 = 0x63;
    let Some((_reference, context)) = super::rmapi_file::control_reference(descriptor) else {
        return INVALID_ARGUMENT;
    };
    let (status, retained) = unsafe {
        let lock = AllocLock::lock();
        let Ok(allocation) = lock.find(token) else {
            return INVALID_ARGUMENT;
        };
        if !(*allocation).external.is_null() || page >= (*allocation).count {
            return INVALID_ARGUMENT;
        }
        let retained = nv_rs_alloc_reg_retain(token).cast::<Allocation>();
        if retained.is_null() {
            return INVALID_ARGUMENT;
        }
        (nv_rs_file_map_insert_alloc((*context).owner, retained.cast(), page, protection, caching), retained)
    };
    match status {
        1 => {
            unsafe { nv_rs_rmapi_alloc_put(retained.cast()) };
            STATE_IN_USE
        }
        status if status < 0 => {
            unsafe { nv_rs_rmapi_alloc_put(retained.cast()) };
            NO_MEMORY
        }
        _ => 0,
    }
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_rmapi_os_kernel_address(token: u64) -> *mut c_void {
    let lock = AllocLock::lock();
    lock.find(token).map_or(ptr::null_mut(), |allocation| unsafe { (*allocation).kernel })
}

#[cfg(nv_rs_rmapi_edu)]
#[no_mangle]
unsafe extern "C" fn nv_rs_rmapi_os_pinned_sources(token: u64, source: u64, out: *mut u64) -> u64 {
    let lock = AllocLock::lock();
    unsafe { out.write(0) };
    let Ok(allocation) = lock.find(token) else { return u64::MAX };
    if !unsafe { (*allocation).user_pinned } {
        return u64::MAX;
    }
    unsafe {
        let count = (*allocation).source_count;
        if let Ok(source) = lock.find(source) {
            let mut instances: u64 = 0;
            for index in 0..count as usize {
                if (*allocation).sources.add(index).read() == source {
                    instances = instances.wrapping_add(1);
                }
            }
            out.write(instances);
        }
        count
    }
}

// Internal allocation registry calls use the Rust definition in this crate.
#[cfg(nv_rs_unified)]
use crate::rmapi_node::memory_os::{nv_rs_alloc_reg_find, nv_rs_alloc_reg_retain};

// Standalone FFI declarations for individually compiled oracle and guest modules.
#[cfg(not(nv_rs_unified))]
unsafe extern "C" {
    fn nv_rs_alloc_reg_find(token: u64) -> *mut Allocation;
    fn nv_rs_alloc_reg_retain(token: u64) -> *mut Allocation;
}
