// SPDX-License-Identifier: MIT

//! Kernel views and physical addresses of RMAPI system-memory allocations.

use core::{ffi::c_void, ptr, sync::atomic::{AtomicU32, AtomicU64, Ordering}};
use kernel::bindings as b;

use super::rmapi_pins::nv_rs_rmapi_alloc_put;

const INVALID_ARGUMENT: u32 = 0x1f;
const NO_MEMORY: u32 = 0x51;
const OBJECT_NOT_FOUND: u32 = 0x57;
const PAGE_SIZE: u64 = 1 << b::PAGE_SHIFT;
const NOT_SUPPORTED: u32 = 0x56;
static mut TOTAL_ATOMIC_PINS: u64 = 0;

struct PinAliasScan {
    allocation: *mut Allocation,
    start: u64,
    count: u64,
    budget: usize,
    found: bool,
    exhausted: bool,
}

unsafe extern "C" fn scan_pinned_allocation(raw: *mut c_void, context: *mut c_void) {
    unsafe {
        let scan = &mut *context.cast::<PinAliasScan>();
        let other = raw.cast::<Allocation>();
        if scan.found || scan.exhausted || other == scan.allocation ||
            (*other).atomic_pin_count == 0 || !(*other).external.is_null() { return; }
        for page in scan.start..scan.start + scan.count {
            let candidate = physical(page_at(scan.allocation, page));
            for other_page in 0..(*other).count {
                if scan.budget == 0 { scan.exhausted = true; return; }
                scan.budget -= 1;
                if candidate == physical(page_at(other, other_page)) {
                    scan.found = true;
                    return;
                }
            }
        }
    }
}

/// The caller holds the allocation mutex while admitting a DMA mapping.
pub(super) unsafe fn pinned_alias(allocation: *mut Allocation, start: u64, count: u64) -> Result<bool, u32> {
    unsafe {
        if TOTAL_ATOMIC_PINS == 0 { return Ok(false); }
        if (*allocation).atomic_pin_count != 0 { return Ok(true); }
        let mut scan = PinAliasScan { allocation, start, count, budget: 1_000_000,
            found: false, exhausted: false };
        nv_rs_alloc_reg_for_each(Some(scan_pinned_allocation), (&raw mut scan).cast());
        if scan.exhausted { Err(NO_MEMORY) } else { Ok(scan.found) }
    }
}

pub(super) unsafe fn clear_atomic_pins(allocation: *mut Allocation) {
    let _lock = AllocLock::lock();
    unsafe {
        TOTAL_ATOMIC_PINS = TOTAL_ATOMIC_PINS.saturating_sub((*allocation).atomic_pin_count);
        (*allocation).atomic_pin_count = 0;
    }
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_rmapi_os_sleep_us(us: u32) {
    unsafe {
        if us < 10 {
            b::udelay(us as _);
        } else if us <= 20_000 {
            b::usleep_range_state(us as _, (us + us / 4) as _, b::TASK_UNINTERRUPTIBLE);
        } else {
            b::msleep((us + 999) / 1000);
        }
    }
}

#[repr(C)]
pub(crate) struct Allocation {
    pub(super) token: u64,
    pub(super) count: u64,
    pub(super) cache: u32,
    pub(super) contiguous: bool,
    pub(super) user_pinned: bool,
    // KMS contributes ordinary page references rather than FOLL_PIN pins.
    #[cfg(nv_rs_unified)]
    pub(super) kms_pages: bool,
    pub(super) writable: bool,
    pub(super) kernel_uc: bool,
    pub(super) sources: *mut *mut Allocation,
    pub(super) source_count: u64,
    pub(super) kernel: *mut c_void,
    pub(super) coherent_cpu: *mut c_void,
    pub(super) coherent_dma: b::dma_addr_t,
    pub(super) coherent_dev: *mut b::device,
    pub(super) coherent_bytes: usize,
    pub(super) atomic_pin_count: u64,
    pub(super) external: *mut super::rmapi_external::External,
    // Protected by AllocLock. Ledger retirement unlinks every mapping before its backing is freed.
    pub(super) gtt: bool,
    pub(super) gtt_gpu: u32,
    pub(super) late_next: *mut Allocation,
    pub(super) late_charge: u64,
    pub(super) dma_head: *mut super::rmapi_host_dma::Mapping,
    pub(super) pages: [*mut b::page; 0],
}

#[allow(improper_ctypes)]
unsafe extern "C" {
    static mut nv_rs_rmapi_alloc_lock: b::mutex;
    #[cfg(not(any(nv_rs_unified, nv_rs_rmapi_edu)))]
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

/// Copies borrowed page pointers while the allocation is locked.
///
/// # Safety
/// A destination must be writable for max entries. The caller keeps the
/// allocation alive while using any returned pointers.
pub(crate) unsafe fn surface_pages(
    token: u64,
    destination: Option<core::ptr::NonNull<*mut b::page>>,
    max: u32,
) -> Result<u32, u32> {
    const INVALID_STATE: u32 = 0x40;
    let lock = AllocLock::lock();
    let allocation = lock.find(token).map_err(|_| INVALID_STATE)?;
    unsafe {
        // An external DMA mapping has device addresses, not struct pages.
        if !(*allocation).external.is_null() {
            return Err(INVALID_STATE);
        }
        let count = (*allocation).count.min(u64::from(max)) as u32;
        if let Some(out) = destination {
            for index in 0..count {
                out.as_ptr().add(index as usize).write(page_at(allocation, u64::from(index)));
            }
        }
        Ok(count)
    }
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
        let combine = (*allocation).page_cache() == PageCache::WriteCombined;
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

unsafe fn atomic_range(token: u64, offset: u64, length: u64) -> Result<*mut Allocation, u32> {
    unsafe {
        if length == 0 { return Err(INVALID_ARGUMENT); }
        let allocation = nv_rs_alloc_reg_find(token).cast::<Allocation>();
        if allocation.is_null() || !(*allocation).external.is_null() || !(*allocation).writable {
            return Err(INVALID_ARGUMENT);
        }
        let total = (*allocation).count.checked_mul(PAGE_SIZE).ok_or(INVALID_ARGUMENT)?;
        if offset > total || length > total - offset { return Err(INVALID_ARGUMENT); }
        if super::rmapi_host_dma::bounced_alias(allocation, offset, length)? {
            return Err(NOT_SUPPORTED);
        }
        Ok(allocation)
    }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_os_mem_check_atomic(
    _gpu_id: u32, token: u64, offset: u64, length: u64,
) -> u32 {
    let _lock = AllocLock::lock();
    unsafe { atomic_range(token, offset, length).err().unwrap_or(0) }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_os_mem_pin_atomic(
    _gpu_id: u32, token: u64, offset: u64, length: u64,
) -> u32 {
    pin_atomic(token, offset, length).err().unwrap_or(0)
}

pub(super) fn pin_atomic(token: u64, offset: u64, length: u64) -> Result<(), u32> {
    let _lock = AllocLock::lock();
    // SAFETY: The allocation registry and all alias and pin counts are locked.
    unsafe {
        let allocation = atomic_range(token, offset, length)?;
        if (*allocation).atomic_pin_count == u64::MAX || TOTAL_ATOMIC_PINS == u64::MAX {
            return Err(NO_MEMORY);
        }
        (*allocation).atomic_pin_count += 1;
        TOTAL_ATOMIC_PINS += 1;
        Ok(())
    }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_os_mem_unpin_atomic(token: u64) {
    let mut charge = 0;
    let (allocation, destroy) = {
        let _lock = AllocLock::lock();
        unsafe {
            let allocation = nv_rs_alloc_reg_retain_any(token).cast::<Allocation>();
            if allocation.is_null() { return; }
            if (*allocation).atomic_pin_count > 0 {
                (*allocation).atomic_pin_count -= 1;
                TOTAL_ATOMIC_PINS = TOTAL_ATOMIC_PINS.saturating_sub(1);
            }
            let destroy = nv_rs_alloc_reg_put_ptr(allocation.cast(), &mut charge);
            (allocation, destroy)
        }
    };
    if destroy {
        unsafe { super::rmapi_pins::nv_rs_rmapi_alloc_destroy(allocation, charge) };
    }
}

use super::{kms_pages::KmsPages, page_cache::PageCache};

impl Allocation {
    pub(super) fn page_cache(&self) -> PageCache {
        if self.kernel_uc {
            PageCache::for_allocation(self.cache, true)
        } else {
            PageCache::Cached
        }
    }
}

#[cfg(nv_rs_unified)]
pub(crate) fn acquire_kms_pages(token: u64, bytes: u64) -> Result<KmsPages, i32> {
    if bytes == 0 || bytes % PAGE_SIZE != 0 {
        return Err(-(b::EINVAL as i32));
    }
    let count = u32::try_from(bytes / PAGE_SIZE).map_err(|_| -(b::EINVAL as i32))?;
    let lock = AllocLock::lock();
    let allocation = lock.find(token).map_err(|_| -(b::ENOENT as i32))?;
    unsafe {
        if !(*allocation).external.is_null() || !(*allocation).coherent_cpu.is_null()
            || !(*allocation).writable
        {
            return Err(-(b::EOPNOTSUPP as i32));
        }
        if u64::from(count) > (*allocation).count {
            return Err(-(b::EINVAL as i32));
        }
        if let Err(status) = atomic_range(token, 0, bytes) {
            return Err(if status == NO_MEMORY { -(b::ENOMEM as i32) } else { -(b::EOPNOTSUPP as i32) });
        }
        if (*allocation).atomic_pin_count == u64::MAX || TOTAL_ATOMIC_PINS == u64::MAX {
            return Err(-(b::ENOMEM as i32));
        }
        let size = (count as usize).checked_mul(core::mem::size_of::<*mut b::page>())
            .ok_or(-(b::ENOMEM as i32))?;
        let pages = b::__kvmalloc_node_noprof(
            size, ptr::null_mut(), core::mem::align_of::<*mut b::page>(), b::GFP_KERNEL, b::NUMA_NO_NODE,
        ).cast::<*mut b::page>();
        if pages.is_null() {
            return Err(-(b::ENOMEM as i32));
        }
        if !crate::rmapi_node::memory_os::nv_rs_alloc_reg_retain_ptr(allocation.cast()) {
            b::kvfree(pages.cast());
            return Err(-(b::ENOMEM as i32));
        }
        (*allocation).atomic_pin_count += 1;
        TOTAL_ATOMIC_PINS += 1;
        for i in 0..count as usize {
            let page = page_at(allocation, i as u64);
            crate::uvm_page_native::get_page_reference(page);
            pages.add(i).write(page);
        }
        Ok(KmsPages { pages, count, token, cache: (*allocation).page_cache() })
    }
}

#[cfg(nv_rs_unified)]
#[no_mangle]
pub(crate) unsafe fn nv_rs_modeset_unpin_system_pages(pin: &KmsPages) {
    // Drop the duplicate page references before releasing their retained owner.
    unsafe {
        for index in 0..pin.count as usize {
            crate::uvm_page_native::put_page_reference(pin.pages.add(index).read());
        }
        b::kvfree(pin.pages.cast());
    }
    let token = pin.token;
    let mut charge = 0;
    let (allocation, destroy) = {
        let _lock = AllocLock::lock();
        unsafe {
            let allocation = nv_rs_alloc_reg_retain_any(token).cast::<Allocation>();
            if allocation.is_null() { return; }
            if (*allocation).atomic_pin_count != 0 {
                (*allocation).atomic_pin_count -= 1;
                TOTAL_ATOMIC_PINS = TOTAL_ATOMIC_PINS.saturating_sub(1);
            }
            let _ = nv_rs_alloc_reg_put_ptr(allocation.cast(), &mut charge);
            let destroy = nv_rs_alloc_reg_put_ptr(allocation.cast(), &mut charge);
            (allocation, destroy)
        }
    };
    if destroy {
        unsafe { super::rmapi_pins::nv_rs_rmapi_alloc_destroy(allocation, charge) };
    }
}

unsafe fn compare_exchange<T>(token: u64, offset: u64, width: u64, expected: T, desired: T,
    out: *mut T, operation: impl FnOnce(*mut u8, T, T) -> T) -> u32 {
    if out.is_null() || offset & (width - 1) != 0 { return INVALID_ARGUMENT; }
    let _lock = AllocLock::lock();
    status((|| unsafe {
        let allocation = atomic_range(token, offset, width)?;
        let address = ensure_mapped(allocation)?.add(offset as usize);
        out.write(operation(address, expected, desired));
        Ok(())
    })())
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_os_kernel_cmpxchg_u64(
    _gpu_id: u32, token: u64, offset: u64, expected: u64, desired: u64, out: *mut u64,
) -> u32 {
    unsafe { compare_exchange(token, offset, 8, expected, desired, out, |address, old, new| {
        let atomic = &*address.cast::<AtomicU64>();
        atomic.compare_exchange(old, new, Ordering::SeqCst, Ordering::SeqCst).unwrap_or_else(|seen| seen)
    }) }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_os_kernel_cmpxchg_u32(
    _gpu_id: u32, token: u64, offset: u64, expected: u32, desired: u32, out: *mut u32,
) -> u32 {
    unsafe { compare_exchange(token, offset, 4, expected, desired, out, |address, old, new| {
        let atomic = &*address.cast::<AtomicU32>();
        atomic.compare_exchange(old, new, Ordering::SeqCst, Ordering::SeqCst).unwrap_or_else(|seen| seen)
    }) }
}

unsafe fn region(token: u64, offset: u64, length: u64, write: bool, action: impl FnOnce(*mut u8)) -> u32 {
    status((|| unsafe {
        let lock = AllocLock::lock();
        let allocation = lock.find(token)?;
        if write && (!(*allocation).external.is_null() || ((*allocation).user_pinned && !(*allocation).writable)) {
            return Err(0x40); // NV_ERR_INVALID_STATE
        }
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
    unsafe { region(token, 0, size, false, |_| {}) }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_os_kernel_map_va(token: u64, offset: u64, size: u64, out: *mut u64) -> u32 {
    if out.is_null() || size == 0 {
        return INVALID_ARGUMENT;
    }
    unsafe { region(token, offset, size, false, |address| out.write(address.expose_provenance() as u64)) }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_os_kernel_read_u64(token: u64, offset: u64, out: *mut u64) -> u32 {
    unsafe { nv_rs_rmapi_os_kernel_read_u64_status(0, token, offset, out) }
}

unsafe fn read_status(gpu_id: u32, token: u64, offset: u64, width: u64, out: *mut u8) -> u32 {
    if out.is_null() || offset & (width - 1) != 0 {
        return INVALID_ARGUMENT;
    }
    status((|| unsafe {
        let _lock = AllocLock::lock();
        let allocation = nv_rs_alloc_reg_find(token).cast::<Allocation>();
        if allocation.is_null() {
            return Err(OBJECT_NOT_FOUND);
        }
        if !(*allocation).external.is_null() {
            return Err(INVALID_ARGUMENT);
        }
        let size = (*allocation).count.checked_mul(PAGE_SIZE).ok_or(INVALID_ARGUMENT)?;
        if offset > size || width > size - offset {
            return Err(INVALID_ARGUMENT);
        }
        let address = ensure_mapped(allocation)?.add(offset as usize);
        super::rmapi_host_dma::sync_range(allocation, gpu_id, offset, width as usize, false);
        super::rmapi_host_dma::sync_bounced_alias(allocation, offset, width as usize, false);
        if width == 8 {
            out.cast::<u64>().write(address.cast::<u64>().read_volatile());
        } else {
            out.cast::<u32>().write(address.cast::<u32>().read_volatile());
        }
        Ok(())
    })())
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_os_kernel_read_u64_status(
    gpu_id: u32, token: u64, offset: u64, out: *mut u64,
) -> u32 {
    unsafe { read_status(gpu_id, token, offset, 8, out.cast()) }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_os_kernel_read_u32_status(
    gpu_id: u32, token: u64, offset: u64, out: *mut u32,
) -> u32 {
    unsafe { read_status(gpu_id, token, offset, 4, out.cast()) }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_os_kernel_write(
    gpu_id: u32, token: u64, offset: u64, bytes: *const u8, len: usize,
) -> u32 {
    if bytes.is_null() {
        return INVALID_ARGUMENT;
    }
    unsafe {
        region(token, offset, len as u64, true, |address| {
            super::rmapi_host_dma::sync_range(
                nv_rs_alloc_reg_find(token).cast(), gpu_id, offset, len, false,
            );
            super::rmapi_host_dma::sync_bounced_alias(
                nv_rs_alloc_reg_find(token).cast(), offset, len, false,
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
            super::rmapi_host_dma::sync_bounced_alias(
                nv_rs_alloc_reg_find(token).cast(), offset, len, true,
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
        region(token, offset, len as u64, false, |address| {
            super::rmapi_host_dma::sync_range(
                nv_rs_alloc_reg_find(token).cast(), gpu_id, offset, len, false,
            );
            super::rmapi_host_dma::sync_bounced_alias(
                nv_rs_alloc_reg_find(token).cast(), offset, len, false,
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

#[cfg(nv_rs_unified)]
pub(crate) fn add_context(request: &crate::nv_rs_core::rmapi::memory::MappingContext) -> crate::nv_rs_abi::NvStatus {
    crate::nv_rs_abi::NvStatus(publish_context(request.descriptor, request.pages, request.page_index, request))
}

#[cfg(not(nv_rs_unified))]
#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_os_add_context(
    descriptor: i32, protection: u32, token: u64, page: u64, caching: u32,
) -> u32 {
    publish_context(descriptor, token, page, (protection, caching, 0))
}

#[cfg(nv_rs_rmapi_edu)]
#[no_mangle]
pub extern "Rust" fn nv_rs_rmapi_os_add_context_edu(
    descriptor: i32, protection: u32, token: u64, page: u64, caching: u32, size: u64,
) -> u32 {
    publish_context(descriptor, token, page, (protection, caching, size))
}

fn publish_context(
    descriptor: i32, token: u64, page: u64,
    #[cfg(nv_rs_unified)] request: &crate::nv_rs_core::rmapi::memory::MappingContext,
    #[cfg(not(nv_rs_unified))] request: (u32, u32, u64),
) -> u32 {
    const STATE_IN_USE: u32 = 0x63;
    let Some((_reference, context)) = super::rmapi_file::mapping_reference(descriptor) else {
        return INVALID_ARGUMENT;
    };
    // SAFETY: mapping_reference retains this context. A revoked USERD
    // mapping still owns its mmap dispatch, as does a dynamic BAR1 map.
    if unsafe { (*context).gpu >= 0 } {
        {
            let _guard = super::rmapi_userd::UserdLock::lock();
            if unsafe { (*context).userd_file } {
                return STATE_IN_USE;
            }
        }
        #[cfg(all(nv_rs_unified, not(nv_rs_rmapi_edu)))]
        if super::rmapi_bar1_dynamic::occupied(_reference.0) {
            return STATE_IN_USE;
        }
    }
    let (status, retained) = unsafe {
        let lock = AllocLock::lock();
        let Ok(allocation) = lock.find(token) else {
            return INVALID_ARGUMENT;
        };
        if !(*allocation).external.is_null() || page >= (*allocation).count {
            return INVALID_ARGUMENT;
        }
        if (*allocation).gtt {
            let minor = (*context).gpu as usize;
            #[cfg(nv_rs_unified)]
            let live = crate::rmapi_node::memory_os::slot_live(minor as u32, (*context).generation);
            #[cfg(not(nv_rs_unified))]
            let live = super::nv_rs_gpu_slot_is_live_gen(minor as u32, (*context).generation);
            let guard = super::rmapi_device_state::DeviceLock::lock();
            if minor >= super::MAX_GPUS || !live || !guard.node((*allocation).gtt_gpu).is_some_and(|node|
                node == super::gpu_node(minor) && (*node).generation == (*context).generation)
            {
                return INVALID_ARGUMENT;
            }
        } else if (*context).gpu >= 0 {
            return INVALID_ARGUMENT;
        }
        let retained = nv_rs_alloc_reg_retain(token).cast::<Allocation>();
        let Some(allocation) = core::ptr::NonNull::new(retained) else {
            return INVALID_ARGUMENT;
        };
        #[cfg(nv_rs_unified)]
        let rc = crate::rmapi_node::memory_os::insert_mapping((*context).owner, allocation, request);
        #[cfg(nv_rs_rmapi_edu)]
        let rc = {
            unsafe extern "Rust" {
                #[link_name = "nv_rs_file_map_insert_alloc_edu"]
                fn edu_file_map_insert_alloc(
                    owner: u64, allocation: usize, page: u64, protection: u32, caching: u32, size: u64,
                ) -> i32;
            }
            edu_file_map_insert_alloc(
                (*context).owner, allocation.as_ptr().addr(), page, request.0, request.1, request.2,
            )
        };
        #[cfg(not(any(nv_rs_unified, nv_rs_rmapi_edu)))]
        let rc = nv_rs_file_map_insert_alloc((*context).owner, allocation.as_ptr(), page, request.0, request.1);
        (rc, retained)
    };
    match status {
        1 => {
            unsafe { nv_rs_rmapi_alloc_put(retained) };
            STATE_IN_USE
        }
        status if status < 0 => {
            unsafe { nv_rs_rmapi_alloc_put(retained) };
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
use crate::rmapi_node::memory_os::{nv_rs_alloc_reg_find, nv_rs_alloc_reg_retain,
    nv_rs_alloc_reg_retain_any, nv_rs_alloc_reg_put_ptr, nv_rs_alloc_reg_for_each};

// Standalone FFI declarations for individually compiled oracle and guest modules.
#[cfg(not(nv_rs_unified))]
unsafe extern "C" {
    fn nv_rs_alloc_reg_find(token: u64) -> *mut Allocation;
    fn nv_rs_alloc_reg_retain(token: u64) -> *mut Allocation;
    fn nv_rs_alloc_reg_retain_any(token: u64) -> *mut Allocation;
    fn nv_rs_alloc_reg_put_ptr(allocation: *mut c_void, charge: *mut u64) -> bool;
    fn nv_rs_alloc_reg_for_each(callback: Option<unsafe extern "C" fn(*mut c_void, *mut c_void)>,
        context: *mut c_void);
}
