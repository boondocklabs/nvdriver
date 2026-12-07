// SPDX-License-Identifier: MIT

//! RMAPI-owned system pages and the retained page pool.

use core::{ffi::c_void, mem, ptr, sync::atomic::{AtomicI64, Ordering}};
#[cfg(nv_rs_unified)]
use crate::rmapi_node::memory_os::nv_rs_alloc_reg_can_admit;
use kernel::bindings as b;

use super::rmapi_pins::nv_rs_rmapi_alloc_destroy;
use super::rmapi_system_view::{direct_address, nv_rs_rmapi_alloc_unmap, AllocLock, Allocation};

const INVALID_ARGUMENT: u32 = 0x1f;
const NO_MEMORY: u32 = 0x51;
const NOT_SUPPORTED: u32 = 0x56;
const PAGE_SIZE: usize = 1 << b::PAGE_SHIFT;
const ALLOC_FLAGS: b::gfp_t = b::GFP_KERNEL | b::__GFP_ZERO;

#[allow(improper_ctypes)]
unsafe extern "C" {
    static mut nv_rs_sysmem_pool_lock: b::mutex;
    static mut nv_rs_rmapi_pool_retain: i32;
    fn nv_rs_sysmem_pool_pop_batch(out: *mut *mut b::page, limit: u32) -> u32;
    fn nv_rs_sysmem_pool_push(page: *mut b::page) -> bool;
    fn nv_rs_sysmem_pool_pop_for_trim(retain: u64) -> *mut b::page;
    fn nv_rs_sysmem_pool_len() -> u64;
    fn nv_rs_sysmem_pool_release_storage();
    fn nv_rs_rmapi_total_max_pages() -> u64;
    fn nv_rs_rmapi_memory_max_pages() -> u64;
    fn nv_rs_sysmem_make_uncached(pages: *mut *mut b::page, count: u64) -> i32;
    fn nv_rs_sysmem_may_release(pages: *mut *mut b::page, count: u64, uncached: bool) -> bool;
    #[cfg(target_arch = "x86_64")]
    fn set_pages_array_uc(pages: *mut *mut b::page, count: i32) -> i32;
    #[cfg(target_arch = "x86_64")]
    fn set_pages_array_wb(pages: *mut *mut b::page, count: i32) -> i32;
}

static KV_ALLOCS: AtomicI64 = AtomicI64::new(0);

struct PoolLock;

impl PoolLock {
    fn lock() -> Self {
        unsafe { b::mutex_lock(&raw mut nv_rs_sysmem_pool_lock) };
        Self
    }
}

impl Drop for PoolLock {
    fn drop(&mut self) {
        unsafe { b::mutex_unlock(&raw mut nv_rs_sysmem_pool_lock) };
    }
}

pub(super) fn allocate_zeroed(size: usize, align: usize) -> *mut c_void {
    unsafe { b::__kvmalloc_node_noprof(size, ptr::null_mut(), align, ALLOC_FLAGS, b::NUMA_NO_NODE) }
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_rmapi_kvzalloc(size: usize) -> *mut c_void {
    let allocation = allocate_zeroed(size, 1);
    if !allocation.is_null() {
        KV_ALLOCS.fetch_add(1, Ordering::Relaxed);
    }
    allocation
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_kvfree(allocation: *mut c_void) {
    if !allocation.is_null() {
        KV_ALLOCS.fetch_sub(1, Ordering::Relaxed);
        unsafe { b::kvfree(allocation) };
    }
}

unsafe fn pop_pooled_pages(pages: *mut *mut b::page, limit: u32) -> usize {
    let count = {
        let _pool = PoolLock::lock();
        unsafe { nv_rs_sysmem_pool_pop_batch(pages.cast(), limit) as usize }
    };
    // Pool admission only accepts pages whose direct mapping is write-back.
    for index in 0..count {
        let page = unsafe { pages.add(index).read() };
        unsafe { ptr::write_bytes(direct_address(page).cast::<u8>(), 0, PAGE_SIZE) };
    }
    count
}

#[no_mangle]
pub(super) unsafe extern "C" fn nv_rs_sysmem_pool_push_page(page: *mut b::page) {
    let pooled = {
        let _pool = PoolLock::lock();
        unsafe { nv_rs_sysmem_pool_push(page.cast()) }
    };
    if !pooled {
        unsafe { b::__free_pages(page, 0) };
    }
}

fn trim(retain: u64) {
    loop {
        let page = {
            let _pool = PoolLock::lock();
            unsafe { nv_rs_sysmem_pool_pop_for_trim(retain).cast::<b::page>() }
        };
        if page.is_null() {
            break;
        }
        unsafe { b::__free_pages(page, 0) };
    }
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_rmapi_trim_page_pools_on_client_close() {
    let retain_mb = unsafe { ptr::read_volatile(&raw const nv_rs_rmapi_pool_retain) };
    if retain_mb >= 0 {
        trim(((retain_mb as u64) << 20) >> b::PAGE_SHIFT);
    }
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_rmapi_pool_exit() {
    trim(0);
    let _pool = PoolLock::lock();
    unsafe { nv_rs_sysmem_pool_release_storage() };
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_rmapi_kvalloc_count() -> i64 {
    KV_ALLOCS.load(Ordering::Relaxed)
}

#[cfg(target_arch = "x86_64")]
#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_os_pages_uc(pages: *mut *mut b::page, count: u64) -> bool {
    i32::try_from(count).is_ok_and(|count| unsafe { set_pages_array_uc(pages, count) == 0 })
}

#[cfg(target_arch = "x86_64")]
#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_os_pages_wb(pages: *mut *mut b::page, count: u64) -> bool {
    i32::try_from(count).map_or(true, |count| unsafe { set_pages_array_wb(pages, count) == 0 })
}

#[cfg(target_arch = "aarch64")]
#[no_mangle]
pub(crate) extern "C" fn nv_rs_rmapi_os_pages_uc(_: *mut *mut b::page, _: u64) -> bool {
    false
}

#[cfg(target_arch = "aarch64")]
#[no_mangle]
pub(crate) extern "C" fn nv_rs_rmapi_os_pages_wb(_: *mut *mut b::page, _: u64) -> bool {
    true
}

pub(super) fn allocation_bytes(count: usize) -> Result<usize, u32> {
    count.checked_mul(mem::size_of::<*mut b::page>())
        .and_then(|bytes| bytes.checked_add(mem::size_of::<Allocation>()))
        .ok_or(NO_MEMORY)
}

struct NewAllocation {
    raw: *mut Allocation,
    initialized: usize,
}

impl NewAllocation {
    fn new(count: usize) -> Result<Self, u32> {
        let bytes = allocation_bytes(count)?;
        let raw = allocate_zeroed(bytes, mem::align_of::<Allocation>()).cast::<Allocation>();
        if raw.is_null() {
            return Err(NO_MEMORY);
        }
        Ok(Self { raw, initialized: 0 })
    }

    fn pages(&self) -> *mut *mut b::page {
        unsafe { (&raw mut (*self.raw).pages).cast() }
    }

    fn push(&mut self, page: *mut b::page) {
        unsafe { self.pages().add(self.initialized).write(page) };
        self.initialized = self.initialized.wrapping_add(1);
    }

    fn allocate(&mut self, count: usize, contiguous: bool) -> Result<(), u32> {
        if contiguous {
            let order = usize::BITS - count.wrapping_sub(1).leading_zeros();
            if order > b::MAX_PAGE_ORDER {
                return Err(NO_MEMORY);
            }
            let head = unsafe { b::alloc_pages_noprof(ALLOC_FLAGS, order) };
            if head.is_null() {
                return Err(NO_MEMORY);
            }
            unsafe {
                b::split_page(head, order);
                for index in 0..count {
                    self.push(head.add(index));
                }
                for index in count..1usize << order {
                    b::__free_pages(head.add(index), 0);
                }
            }
        } else {
            while self.initialized < count {
                let limit = (count - self.initialized).min(32);
                let pages = unsafe { self.pages().add(self.initialized) };
                let pooled = unsafe { pop_pooled_pages(pages, limit as u32) };
                self.initialized = self.initialized.wrapping_add(pooled);
                if pooled == limit {
                    continue;
                }
                // Allocate one fresh page before retrying a pool that may refill.
                let page = unsafe { b::alloc_pages_noprof(ALLOC_FLAGS, 0) };
                if page.is_null() {
                    return Err(NO_MEMORY);
                }
                self.push(page);
            }
        }
        Ok(())
    }

    fn leak_pages(&mut self) {
        self.initialized = 0;
    }
}

impl Drop for NewAllocation {
    fn drop(&mut self) {
        unsafe {
            for index in (0..self.initialized).rev() {
                b::__free_pages(self.pages().add(index).read(), 0);
            }
            b::kvfree(self.raw.cast());
        }
    }
}

pub(super) fn log_uncached_leak(count: u64) {
    unsafe {
        if b::__printk_ratelimit(c"nv_rs_rmapi_os_alloc_pages".as_ptr().cast()) != 0 {
            b::_printk(
                c"\x014nvidia_rs: leaking %llu pages whose cached attribute could not be restored\n"
                    .as_ptr().cast(),
                count,
            );
        }
    }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_os_alloc_pages(
    count: u64, page: u64, contiguous: bool, cache: u32, out: *mut u64,
) -> u32 {
    let result = (|| unsafe {
        if count == 0 || cache > 2 || out.is_null() {
            return Err(INVALID_ARGUMENT);
        }
        if page != PAGE_SIZE as u64 {
            return Err(NOT_SUPPORTED);
        }
        let pool = nv_rs_sysmem_pool_len();
        {
            let _lock = AllocLock::lock();
            if !nv_rs_alloc_reg_can_admit(
                count, false, true, pool, nv_rs_rmapi_total_max_pages(), nv_rs_rmapi_memory_max_pages(),
            ) {
                return Err(NO_MEMORY);
            }
        }
        let pages = usize::try_from(count).map_err(|_| NO_MEMORY)?;
        let mut allocation = NewAllocation::new(pages)?;
        let contiguous = contiguous && count > 1;
        allocation.allocate(pages, contiguous)?;
        let raw = allocation.raw;
        (*raw).count = count;
        (*raw).cache = cache;
        (*raw).contiguous = contiguous;
        if cache != 0 {
            let status = nv_rs_sysmem_make_uncached(allocation.pages().cast(), count);
            if status < 0 {
                log_uncached_leak(count);
                allocation.leak_pages();
                return Err(NO_MEMORY);
            }
            (*raw).kernel_uc = status == 0;
        }
        let mut token = 0;
        let inserted = {
            let _lock = AllocLock::lock();
            nv_rs_alloc_reg_insert(raw.cast(), count, count, 0, false, &mut token)
        };
        if !inserted {
            if !nv_rs_sysmem_may_release(allocation.pages().cast(), count, (*raw).kernel_uc) {
                allocation.leak_pages();
            }
            return Err(NO_MEMORY);
        }
        (*raw).token = token;
        out.write(token);
        mem::forget(allocation);
        Ok(())
    })();
    result.err().unwrap_or(0)
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_rmapi_os_free_pages(token: u64) {
    let mut allocation: *mut Allocation = ptr::null_mut();
    let mut charge = 0;
    let destroy = {
        let _lock = AllocLock::lock();
        unsafe { nv_rs_alloc_reg_mark_freed_and_put(token, (&mut allocation as *mut *mut Allocation).cast(), &mut charge) }
    };
    if allocation.is_null() {
        return;
    }
    unsafe {
        nv_rs_rmapi_alloc_unmap(allocation);
        if destroy {
            nv_rs_rmapi_alloc_destroy(allocation, charge);
        }
    }
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_rmapi_os_retain_pages(token: u64) -> u32 {
    let retained = {
        let _lock = AllocLock::lock();
        unsafe { nv_rs_alloc_reg_retain(token) }
    };
    if retained.is_null() { INVALID_ARGUMENT } else { 0 }
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_rmapi_os_release_retained(token: u64) {
    let mut allocation: *mut Allocation = ptr::null_mut();
    let mut charge = 0;
    let destroy = {
        let _lock = AllocLock::lock();
        unsafe { nv_rs_alloc_reg_put_token(token, (&mut allocation as *mut *mut Allocation).cast(), &mut charge) }
    };
    if destroy && !allocation.is_null() {
        unsafe { nv_rs_rmapi_alloc_destroy(allocation, charge) };
    }
}

// Internal allocation registry calls use the Rust definition in this crate.
#[cfg(nv_rs_unified)]
use crate::rmapi_node::memory_os::{nv_rs_alloc_reg_insert, nv_rs_alloc_reg_mark_freed_and_put, nv_rs_alloc_reg_put_token, nv_rs_alloc_reg_retain};

// Standalone FFI declarations for individually compiled oracle and guest modules.
#[cfg(not(nv_rs_unified))]
unsafe extern "C" {
    fn nv_rs_alloc_reg_can_admit(count: u64, pinned: bool, pool_reuse: bool, pool: u64, total: u64, scoped: u64) -> bool;
    fn nv_rs_alloc_reg_insert(allocation: *mut Allocation, count: u64, charge: u64, map_charge: u64, pinned: bool, token: *mut u64) -> bool;
    fn nv_rs_alloc_reg_mark_freed_and_put(token: u64, allocation: *mut *mut Allocation, charge: *mut u64) -> bool;
    fn nv_rs_alloc_reg_retain(token: u64) -> *mut Allocation;
    fn nv_rs_alloc_reg_put_token(token: u64, allocation: *mut *mut Allocation, charge: *mut u64) -> bool;
}
