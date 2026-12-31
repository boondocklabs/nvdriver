// SPDX-License-Identifier: MIT

//! RMAPI-owned system pages and the retained page pool.

use core::{ffi::c_void, mem, ptr, sync::atomic::{AtomicI64, Ordering}};
#[cfg(nv_rs_unified)]
use crate::rmapi_node::memory_os::{nv_rs_alloc_reg_can_admit, nv_rs_alloc_reg_reserve, nv_rs_alloc_reg_unreserve, nv_rs_alloc_reg_abandon, nv_rs_alloc_reg_release_charge, nv_rs_alloc_reg_pool_trim_target_fresh};
use kernel::bindings as b;

use super::rmapi_globals::{nv_rs_rmapi_memory_max_pages, nv_rs_rmapi_total_max_pages};
use super::rmapi_pins::nv_rs_rmapi_alloc_destroy;
use super::rmapi_device_state::{nv_rs_rmapi_gpu_device_get, nv_rs_rmapi_gpu_device_live, nv_rs_rmapi_gpu_negotiate_dma};
use super::rmapi_host_dma::{abandon_maps, insert_coherent};
use super::rmapi_system_view::{direct_address, nv_rs_rmapi_alloc_unmap, AllocLock, Allocation};

const INVALID_ARGUMENT: u32 = 0x1f;
const NO_MEMORY: u32 = 0x51;
const NOT_SUPPORTED: u32 = 0x56;
const PAGE_SIZE: usize = 1 << b::PAGE_SHIFT;
const ALLOC_FLAGS: b::gfp_t = b::GFP_KERNEL_ACCOUNT | b::__GFP_ZERO;

// Keep kernel memory accounting on every attempt. Once compaction fails,
// the caller lowers max_order for the rest of this allocation.
fn fresh_pages<T>(order: u32, mut alloc: impl FnMut(b::gfp_t) -> Option<T>) -> Option<T> {
    if order == 0 {
        return alloc(ALLOC_FLAGS | b::__GFP_NOWARN | (1 << b::___GFP_RETRY_MAYFAIL_BIT));
    }
    let flags = ALLOC_FLAGS | b::__GFP_NOWARN;
    let quick = alloc(flags | (1 << b::___GFP_NORETRY_BIT));
    if order == 9 && quick.is_none() {
        alloc(flags | (1 << b::___GFP_RETRY_MAYFAIL_BIT))
    } else {
        quick
    }
}

#[allow(improper_ctypes)]
unsafe extern "C" {
    static mut nv_rs_sysmem_pool_lock: b::mutex;
    static mut nv_rs_rmapi_pool_retain: i32;
    fn nv_rs_sysmem_pool_pop_batch(out: *mut *mut b::page, limit: u32) -> u32;
    fn nv_rs_sysmem_pool_push(page: *mut b::page) -> bool;
    fn nv_rs_sysmem_pool_pop_for_trim(retain: u64) -> *mut b::page;
    fn nv_rs_sysmem_pool_len() -> u64;
    fn nv_rs_sysmem_pool_release_storage();
    #[cfg(not(any(nv_rs_unified, nv_rs_rmapi_edu)))]
    fn nv_rs_sysmem_make_uncached(pages: *mut *mut b::page, count: u64) -> i32;
    fn nv_rs_sysmem_may_release(pages: *mut *mut b::page, count: u64, uncached: bool) -> bool;
    #[cfg(target_arch = "x86_64")]
    fn set_pages_array_wc(pages: *mut *mut b::page, count: i32) -> i32;
    fn set_pages_array_uc(pages: *mut *mut b::page, count: i32) -> i32;
    #[cfg(target_arch = "x86_64")]
    fn set_pages_array_wb(pages: *mut *mut b::page, count: i32) -> i32;
}

#[cfg(all(nv_rs_unified, not(nv_rs_rmapi_edu)))]
#[path = "rmapi_wb.rs"]
pub(crate) mod wb;

pub(super) fn pooled_pages() -> u64 {
    let pages = unsafe { nv_rs_sysmem_pool_len() };
    #[cfg(all(nv_rs_unified, not(nv_rs_rmapi_edu)))]
    let pages = pages.saturating_add(wb::pages());
    pages
}

fn trim_budget(target: u64) {
    #[cfg(all(nv_rs_unified, not(nv_rs_rmapi_edu)))]
    let target = {
        wb::trim(target);
        target.saturating_sub(wb::pages())
    };
    trim(target);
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
    #[cfg(all(nv_rs_unified, not(nv_rs_rmapi_edu)))]
    wb::exit();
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
pub(crate) unsafe extern "C" fn nv_rs_rmapi_os_pages_wc(pages: *mut *mut b::page, count: u64) -> bool {
    i32::try_from(count).is_ok_and(|count| unsafe { set_pages_array_wc(pages, count) == 0 })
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
pub(crate) extern "C" fn nv_rs_rmapi_os_pages_wc(_: *mut *mut b::page, _: u64) -> bool {
    false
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

// Every insertion consumes a reservation in the shared ledger. Leaving a
// pinned registration unreserved could consume another allocation's credit.
pub(super) struct Reservation {
    count: u64,
    pinned: bool,
}

impl Reservation {
    pub(super) fn pinned(count: u64) -> Result<Self, u32> {
        Self::acquire(count, true, None).map(|(reservation, _)| reservation)
    }

    fn acquire(count: u64, pinned: bool, cached: Option<&mut NewAllocation>) -> Result<(Self, usize), u32> {
        let total = nv_rs_rmapi_total_max_pages();
        let scoped = nv_rs_rmapi_memory_max_pages();
        let mut lock = AllocLock::lock();
        let high = cached.map_or(0, |a| a.take_cached(count as usize, &lock));
        for attempt in 0..2 {
            let pool = pooled_pages();
            // Only complete order-9 chunks have been detached. Charge the allocation
            // against the remaining pool, including any too-large chunks.
            if unsafe { nv_rs_alloc_reg_reserve(count, pinned, false, pool, total, scoped) } {
                return Ok((Self { count, pinned }, high));
            }
            let mut target = 0;
            if attempt != 0 || !unsafe { nv_rs_alloc_reg_pool_trim_target_fresh(
                count, pinned, pool, total, scoped, &mut target,
            ) } {
                break;
            }
            drop(lock);
            trim_budget(target);
            lock = AllocLock::lock();
        }
        Err(NO_MEMORY)
    }

    pub(super) fn registered(self) {
        mem::forget(self);
    }
}

impl Drop for Reservation {
    fn drop(&mut self) {
        let _lock = AllocLock::lock();
        unsafe { nv_rs_alloc_reg_unreserve(self.count, self.pinned) };
    }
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

    // Smaller runs stay reclaimable while the buddy allocator tries compaction.
    fn take_cached(&mut self, count: usize, _lock: &AllocLock) -> usize {
        #[cfg(all(nv_rs_unified, not(nv_rs_rmapi_edu)))]
        { self.initialized = unsafe { wb::pop_large(self.pages(), count) }; }
        self.initialized
    }

    fn take_tail(&mut self, count: usize) -> (usize, usize) {
        let _lock = AllocLock::lock();
        let start = self.initialized;
        #[cfg(all(nv_rs_unified, not(nv_rs_rmapi_edu)))]
        { self.initialized += unsafe { wb::pop(self.pages().add(start), count - start) }; }
        let high = self.initialized;
        while self.initialized < count {
            let limit = (count - self.initialized).min(32) as u32;
            let out = unsafe { self.pages().add(self.initialized) };
            let _pool = PoolLock::lock();
            let pooled = unsafe { nv_rs_sysmem_pool_pop_batch(out.cast(), limit) };
            self.initialized += pooled as usize;
            if pooled != limit { break; }
        }
        (high - start, self.initialized - high)
    }

    fn scrub_range(&self, start: usize, end: usize) {
        for index in start..end {
            // SAFETY: each page is exclusively owned and restored to WB.
            unsafe {
                let page = self.pages().add(index).read();
                ptr::write_bytes(direct_address(page).cast::<u8>(), 0, PAGE_SIZE);
            }
        }
    }

    fn allocate(&mut self, count: usize, contiguous: bool, pool: bool) -> Result<(usize, usize), u32> {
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
            return Ok((0, 0));
        }
        let large_cached = self.initialized;
        while b::MAX_PAGE_ORDER >= 9 && count - self.initialized >= 512 && self.try_run(9) {}
        let fresh_end = self.initialized;
        let (high, low) = if pool { self.take_tail(count) } else { (0, 0) };
        // Every retained page must be cleared before publication. Fresh pages were
        // zeroed by the buddy allocator and need no second pass.
        self.scrub_range(0, large_cached);
        self.scrub_range(fresh_end, self.initialized);
        if self.fill_tail(count).is_ok() {
            return Ok((large_cached + high, low));
        }
        if !pool || fresh_end == large_cached || pooled_pages() == 0 {
            return Err(NO_MEMORY);
        }
        // Reclaim can skip a contended pool. Exchange just the last fresh
        // order-9 run, preserving all earlier aligned runs and the owned tail.
        let hole = fresh_end - 512;
        unsafe {
            for i in hole..fresh_end {
                b::__free_pages(self.pages().add(i).read(), 0);
            }
            for i in fresh_end..self.initialized {
                self.pages().add(i - 512).write(self.pages().add(i).read());
            }
        }
        self.initialized -= 512;
        let start = self.initialized;
        let (extra_high, extra_low) = self.take_tail(count);
        self.scrub_range(start, self.initialized);
        self.fill_tail(count)?;
        Ok((large_cached + high + extra_high, low + extra_low))
    }

    /// Naturally aligned GPU pages cannot be assembled from the ordinary
    /// pool. Never lower the order after allocation failure. Drop releases
    /// the pages already split and recorded in the partial allocation.
    fn allocate_aligned(&mut self, count: usize, order: u32) -> Result<(), u32> {
        if order == 0 || order > b::MAX_PAGE_ORDER || count & ((1usize << order) - 1) != 0 {
            return Err(NO_MEMORY);
        }
        let flags = ALLOC_FLAGS | b::__GFP_NOWARN | (1 << b::___GFP_RETRY_MAYFAIL_BIT);
        while self.initialized < count {
            // SAFETY: the buddy allocator returns a full, zeroed run of 2^order
            // pages. The caller starts with no pooled pages, and count is a
            // whole number of these runs.
            unsafe {
                let head = b::alloc_pages_noprof(flags, order);
                if head.is_null() {
                    return Err(NO_MEMORY);
                }
                b::split_page(head, order);
                for i in 0..1usize << order {
                    self.push(head.add(i));
                }
            }
        }
        Ok(())
    }

    fn try_run(&mut self, order: u32) -> bool {
        let Some(head) = fresh_pages(order, |flags| {
            core::ptr::NonNull::new(unsafe { b::alloc_pages_noprof(flags, order) })
        }) else { return false };
        let head = head.as_ptr();
        // SAFETY: every caller bounds the run by the remaining page slots.
        unsafe {
            if order != 0 { b::split_page(head, order); }
            for i in 0..1usize << order { self.push(head.add(i)); }
        }
        true
    }

    fn fill_tail(&mut self, count: usize) -> Result<(), u32> {
        let mut max_order = b::MAX_PAGE_ORDER.min(8);
        while self.initialized < count {
            let order = (usize::BITS - 1 - (count - self.initialized).leading_zeros()).min(max_order);
            let order = if order < 4 { 0 } else { order };
            if !self.try_run(order) {
                if order == 0 { return Err(NO_MEMORY); }
                max_order = order - 1;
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

static GTT_PAGES: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

pub(crate) fn eviction_enabled() -> bool {
    #[cfg(nv_rs_unified)]
    { PAGE_SIZE == 4096 && crate::gpu_owner_native::params::gtt() && crate::gpu_owner_native::params::gtt_evict() }
    #[cfg(not(nv_rs_unified))]
    { false }
}

pub(crate) fn mapped_eviction_enabled() -> bool {
    #[cfg(nv_rs_unified)]
    { eviction_enabled() && crate::gpu_owner_native::params::gtt_evict_mapped() }
    #[cfg(not(nv_rs_unified))]
    { false }
}

pub(super) fn release_gtt(count: u64) {
    GTT_PAGES.fetch_sub(count, Ordering::Relaxed);
}

// EDU runs with a one MiB cap so its second half-sized charge fills the budget.
#[cfg(nv_rs_rmapi_edu)]
#[no_mangle]
pub extern "Rust" fn nv_rs_rmapi_os_alloc_gtt(gpu_id: u32, count: u64) -> Result<u64, u32> {
    alloc_gtt(gpu_id, count)
}

/// The charge follows the allocation through its final VMA and alias.
#[cfg(any(nv_rs_unified, nv_rs_rmapi_edu))]
pub(crate) fn alloc_gtt(gpu: u32, count: u64) -> Result<u64, u32> {
    if PAGE_SIZE != 4096 || count == 0 { return Err(NO_MEMORY); }
    #[cfg(nv_rs_unified)]
    let mib = {
        use crate::gpu_owner_native::params;
        if !params::gtt() { return Err(NO_MEMORY); }
        u64::from(params::gtt_size())
    };
    #[cfg(nv_rs_rmapi_edu)]
    let mib = 1u64;
    let limit = if mib == 0 { u64::MAX } else { mib << 8 };
    GTT_PAGES.try_update(Ordering::Relaxed, Ordering::Relaxed,
        |used| used.checked_add(count).filter(|&n| n <= limit)).map_err(|_| NO_MEMORY)?;
    let mut token = 0;
    // SAFETY: the output slot is live and the allocation is private until return.
    let rc = unsafe { allocate_pages(count, PAGE_SIZE as u64, false, 0, &mut token) };
    if rc != 0 { release_gtt(count); return Err(rc); }
    let tagged = {
        let lock = AllocLock::lock();
        lock.find(token).map(|a| unsafe {
            (*a).gtt = true;
            (*a).gtt_gpu = gpu;
        })
    };
    if let Err(rc) = tagged {
        release_gtt(count);
        free_pages(token);
        return Err(rc);
    }
    if let Err(rc) = super::rmapi_host_dma::prepare_gtt(gpu, token, count) {
        free_pages(token);
        return Err(rc);
    }
    Ok(token)
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_os_alloc_pages(
    count: u64, page: u64, contiguous: bool, cache: u32, out: *mut u64,
) -> u32 {
    unsafe { allocate_pages(count, page, contiguous, cache, out) }
}

fn gpu_page_order(count: u64, page: u64, base: u64) -> Option<u32> {
    if page == base { return Some(0); }
    // RM counts 4 KiB pages. A larger GPU granule requires complete runs
    // of that size on a 4 KiB host.
    if base != 4096 || !page.is_power_of_two() || !(base..=base << 9).contains(&page) {
        return None;
    }
    let pages = page / base;
    (count & (pages - 1) == 0).then_some(pages.trailing_zeros())
}

unsafe fn allocate_pages(count: u64, page: u64, contiguous: bool, cache: u32, out: *mut u64) -> u32 {
    let result = (|| unsafe {
        if count == 0 || cache > 2 || out.is_null() {
            return Err(INVALID_ARGUMENT);
        }
        let order = gpu_page_order(count, page, PAGE_SIZE as u64).ok_or(NOT_SUPPORTED)?;
        let contiguous = contiguous && count > 1;
        let use_pool = order == 0 && !contiguous && matches!(cache, 0 | 2);
        let total = nv_rs_rmapi_total_max_pages();
        let scoped = nv_rs_rmapi_memory_max_pages();
        {
            let _lock = AllocLock::lock();
            if !nv_rs_alloc_reg_can_admit(count, false, false, 0, total, scoped) {
                return Err(NO_MEMORY);
            }
        }
        let pages = usize::try_from(count).map_err(|_| NO_MEMORY)?;
        let mut allocation = NewAllocation::new(pages)?;
        let (reservation, _) = Reservation::acquire(
            count, false, use_pool.then_some(&mut allocation),
        )?;
        let (high, low) = if !contiguous && order != 0 {
            allocation.allocate_aligned(pages, order)?;
            (0, 0)
        } else {
            allocation.allocate(pages, contiguous, use_pool)?
        };
        let raw = allocation.raw;
        (*raw).count = count;
        (*raw).writable = true;
        (*raw).contiguous = contiguous;
        // Keep the direct map, pin provenance, and all CPU aliases consistent.
        #[cfg(all(any(nv_rs_unified, nv_rs_rmapi_edu), target_arch = "x86_64", CONFIG_X86_PAT))]
        let wc_supported = b::pat_enabled();
        #[cfg(not(all(any(nv_rs_unified, nv_rs_rmapi_edu), target_arch = "x86_64", CONFIG_X86_PAT)))]
        let wc_supported = false;
        use super::page_cache::PageCache;
        let mode = PageCache::for_allocation(cache, wc_supported);
        (*raw).cache = mode as u32;
        if mode != PageCache::Cached {
            #[cfg(nv_rs_unified)]
            let status = crate::rmapi_node::memory_os::sysmem_make_noncached(
                allocation.pages().cast(), count, mode == PageCache::WriteCombined,
            );
            #[cfg(nv_rs_rmapi_edu)]
            let status = {
                unsafe extern "Rust" {
                    fn edu_sysmem_make_noncached(pages: *mut c_void, count: u64, wc: bool) -> i32;
                }
                edu_sysmem_make_noncached(
                    allocation.pages().cast(), count, mode == PageCache::WriteCombined,
                )
            };
            #[cfg(not(any(nv_rs_unified, nv_rs_rmapi_edu)))]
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
        reservation.registered();
        #[cfg(nv_rs_unified)]
        kernel::pr_debug!("os_alloc_pages count={} cache={} contig={} ho_pooled={} o0_pooled={} fresh={}\n",
            count, cache, contiguous, high, low, pages - high - low);
        (*raw).token = token;
        out.write(token);
        mem::forget(allocation);
        Ok(())
    })();
    result.err().unwrap_or(0)
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_rmapi_os_free_pages(token: u64) {
    free_pages(token)
}

// Only the single channel-sampling work item may collect a batch. AllocLock
// serializes these two fields against frees from unrelated RM callers.
static mut LATE_TASK: *mut b::task_struct = ptr::null_mut();
static mut LATE_HEAD: *mut Allocation = ptr::null_mut();

pub(super) struct DeferredGtt(core::marker::PhantomData<*mut ()>);

pub(super) fn defer_gtt() -> DeferredGtt {
    let _lock = AllocLock::lock();
    // SAFETY: the channel sampler cannot run concurrently with itself.
    unsafe { LATE_TASK = kernel::task::Task::current_raw() };
    DeferredGtt(core::marker::PhantomData)
}

impl Drop for DeferredGtt {
    fn drop(&mut self) {
        let mut allocation = {
            let _lock = AllocLock::lock();
            // SAFETY: only this task can own a deferred batch.
            unsafe {
                LATE_TASK = ptr::null_mut();
                ptr::replace(&raw mut LATE_HEAD, ptr::null_mut())
            }
        };
        while !allocation.is_null() {
            // SAFETY: the registry relinquished each allocation's last reference
            // to this list. Destruction releases the associated ledger charge.
            unsafe {
                let next = (*allocation).late_next;
                nv_rs_rmapi_alloc_destroy(allocation, (*allocation).late_charge);
                allocation = next;
            }
        }
    }
}

fn free_pages(token: u64) {
    let mut allocation: *mut Allocation = ptr::null_mut();
    let mut charge = 0;
    {
        let _lock = AllocLock::lock();
        // SAFETY: the registry lock pins a still-retained allocation through
        // unmap, or transfers its final reference to us for destruction.
        unsafe {
            let destroy = nv_rs_alloc_reg_mark_freed_and_put(
                token, (&mut allocation as *mut *mut Allocation).cast(), &mut charge,
            );
            if allocation.is_null() { return; }
            if !destroy {
                nv_rs_rmapi_alloc_unmap(allocation);
                return;
            }
            if (*allocation).gtt && LATE_TASK == kernel::task::Task::current_raw() {
                (*allocation).late_charge = charge;
                (*allocation).late_next = LATE_HEAD;
                LATE_HEAD = allocation;
                return;
            }
        }
    }
    // SAFETY: the last reference was transferred above.
    unsafe { nv_rs_rmapi_alloc_destroy(allocation, charge) };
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


/// RUSD telemetry storage stays DMA coherent for its entire visible lifetime.
#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_os_alloc_rusd(
    gpu_id: u32, count: u64, token_out: *mut u64, dma_out: *mut u64,
) -> u32 {
    if token_out.is_null() || dma_out.is_null() || count == 0 || count > 16 {
        return INVALID_ARGUMENT;
    }
    unsafe { token_out.write(0); dma_out.write(0) };
    let device = nv_rs_rmapi_gpu_device_get(gpu_id);
    if device.is_null() { return INVALID_ARGUMENT; }
    nv_rs_rmapi_gpu_negotiate_dma(gpu_id, 47);
    let result = (|| unsafe {
        let (reservation, _) = Reservation::acquire(count, false, None)?;
        let bytes = (count as usize) << b::PAGE_SHIFT;
        let mut dma: b::dma_addr_t = 0;
        let cpu = b::dma_alloc_attrs(device, bytes, &mut dma, ALLOC_FLAGS, 0);
        if cpu.is_null() {
            return Err(NO_MEMORY);
        }
        let mut allocation = NewAllocation::new(count as usize);
        if let Ok(ref mut a) = allocation {
            for index in 0..count as usize {
                let at = cpu.cast::<u8>().add(index << b::PAGE_SHIFT);
                let page = if b::is_vmalloc_addr(at.cast()) {
                    b::vmalloc_to_page(at.cast())
                } else {
                    super::page_layout::page_for_direct(at.cast())
                };
                a.push(page);
            }
            (*a.raw).count = count;
            (*a.raw).kernel = cpu;
            (*a.raw).coherent_cpu = cpu;
            (*a.raw).coherent_dma = dma;
            (*a.raw).coherent_dev = b::get_device(device);
            (*a.raw).coherent_bytes = bytes;
            let mut token = 0u64;
            let mut charge = 0u64;
            let inserted = {
                let _lock = AllocLock::lock();
                if !nv_rs_rmapi_gpu_device_live(gpu_id, device) {
                    false
                } else {
                    let ok = nv_rs_alloc_reg_insert(a.raw.cast(), count, count, 0, false, &mut token);
                    if ok && insert_coherent(a.raw, gpu_id, device, dma).is_err() {
                        let mut out: *mut Allocation = ptr::null_mut();
                        nv_rs_alloc_reg_mark_freed_and_put(token, (&mut out as *mut *mut Allocation).cast(), &mut charge);
                        false
                    } else { ok }
                }
            };
            if inserted {
                reservation.registered();
                (*a.raw).token = token;
                token_out.write(token);
                dma_out.write(dma);
                a.leak_pages();
                mem::forget(allocation);
                return Ok(());
            }
            b::put_device((*a.raw).coherent_dev);
            a.leak_pages();
            if charge != 0 {
                reservation.registered();
                let _lock = AllocLock::lock();
                nv_rs_alloc_reg_release_charge(charge, false);
            }
        }
        b::dma_free_attrs(device, bytes, cpu, dma, 0);
        Err(NO_MEMORY)
    })();
    unsafe { b::put_device(device) };
    result.err().unwrap_or(0)
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_rmapi_os_abandon_pages(token: u64) {
    let (allocation, maps) = {
        let _lock = AllocLock::lock();
        let allocation = unsafe { nv_rs_alloc_reg_abandon(token) }.cast::<Allocation>();
        let maps = if allocation.is_null() { 0 } else { unsafe { abandon_maps(allocation) } };
        (allocation, maps)
    };
    if !allocation.is_null() {
        unsafe {
            b::_printk(c"\x014nvidia_rs: pages a GPU may still write are left allocated and mapped until reboot (token %llx, %llu DMA maps)\n".as_ptr().cast(), token, maps);
        }
    }
}

// Standalone FFI declarations for individually compiled oracle and guest modules.
#[cfg(not(nv_rs_unified))]
unsafe extern "C" {
    fn nv_rs_alloc_reg_pool_trim_target_fresh(count: u64, pinned: bool, pool: u64, total: u64, scoped: u64, target: *mut u64) -> bool;
    fn nv_rs_alloc_reg_reserve(count: u64, pinned: bool, pool_reuse: bool, pool: u64, total: u64, scoped: u64) -> bool;
    fn nv_rs_alloc_reg_unreserve(count: u64, pinned: bool);
    fn nv_rs_alloc_reg_abandon(token: u64) -> *mut c_void;
    fn nv_rs_alloc_reg_release_charge(charge: u64, pinned: bool);
    fn nv_rs_alloc_reg_can_admit(count: u64, pinned: bool, pool_reuse: bool, pool: u64, total: u64, scoped: u64) -> bool;
    fn nv_rs_alloc_reg_insert(allocation: *mut Allocation, count: u64, charge: u64, map_charge: u64, pinned: bool, token: *mut u64) -> bool;
    fn nv_rs_alloc_reg_mark_freed_and_put(token: u64, allocation: *mut *mut Allocation, charge: *mut u64) -> bool;
    fn nv_rs_alloc_reg_retain(token: u64) -> *mut Allocation;
    fn nv_rs_alloc_reg_put_token(token: u64, allocation: *mut *mut Allocation, charge: *mut u64) -> bool;
}
