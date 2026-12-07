// SPDX-License-Identifier: MIT

//! Contiguous system-memory backing for ROM firmware, with retryable cache cleanup.

use core::{
    ffi::c_void,
    pin::Pin,
    ptr,
    sync::atomic::{AtomicU64, Ordering},
};
#[cfg(not(nv_rs_rom_fw_host))]
use kernel::{
    alloc::{flags::GFP_KERNEL, KBox},
    bindings,
    prelude::*,
    sync::{new_mutex, Mutex},
};

#[cfg(nv_rs_rom_fw_host)]
use crate::backend::{bindings, KBox, GFP_KERNEL};
#[cfg(nv_rs_rom_fw_host)]
use std::sync::Mutex;

const PAGE_SIZE: usize = bindings::PAGE_SIZE as usize;
const MAX_BYTES: usize = 0x80000;
const TO_DEVICE: bindings::dma_data_direction = bindings::dma_data_direction::DMA_TO_DEVICE;
static NEXT_TOKEN: AtomicU64 = AtomicU64::new(1);

type RomResult<T = ()> = core::result::Result<T, i32>;
const EBUSY: i32 = -(bindings::EBUSY as i32);
const EINVAL: i32 = -(bindings::EINVAL as i32);
const EIO: i32 = -(bindings::EIO as i32);
const ENODEV: i32 = -(bindings::ENODEV as i32);
const ENOMEM: i32 = -(bindings::ENOMEM as i32);
const ENOSPC: i32 = -(bindings::ENOSPC as i32);
const EOPNOTSUPP: i32 = -(bindings::EOPNOTSUPP as i32);
const ERANGE: i32 = -(bindings::ERANGE as i32);

unsafe extern "C" {












}

#[cfg(all(CONFIG_X86, nv_rs_rom_fw_host))]
use core::ffi::c_ulong;
#[cfg(all(CONFIG_X86, not(nv_rs_rom_fw_host)))]
use kernel::ffi::c_ulong;

#[cfg(CONFIG_X86)]
unsafe extern "C" {
    fn set_memory_uc(address: c_ulong, pages: i32) -> i32;
    fn set_memory_wb(address: c_ulong, pages: i32) -> i32;
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Spec {
    pub(crate) bytes: u64,
    pub(crate) alignment: u64,
    pub(crate) address_space: u32,
    pub(crate) cpu_cache: u32,
    pub(crate) physically_contiguous: u32,
    pub(crate) reserved: u32,
    pub(crate) flags: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Info {
    pub(crate) bytes: u64,
    pub(crate) allocated_bytes: u64,
    pub(crate) dma_address: u64,
    pub(crate) cpu_cache: u32,
    pub(crate) address_space: u32,
    pub(crate) physically_contiguous: u32,
    pub(crate) tag: u32,
    pub(crate) copied: u32,
    pub(crate) reserved: u32,
}

const _: () = assert!(core::mem::size_of::<Spec>() == 40 && core::mem::size_of::<Info>() == 48);

struct Allocation {
    cpu: *mut c_void,
    phys: u64,
    order: u32,
    len: usize,
    restore_wb: bool,
    dma: Option<bindings::dma_addr_t>,
    verified: bool,
    cookie: Option<u64>,
    copied: bool,
}

impl Allocation {
    fn set_cache(&self, _uncached: bool) -> RomResult {
        #[cfg(CONFIG_X86)]
        {
            let address = self.cpu as _;
            let pages = (self.len / PAGE_SIZE) as i32;
            // SAFETY: The descriptor owns the entire page-aligned direct mapping.
            return kernel_status(unsafe {
                if _uncached {
                    set_memory_uc(address, pages)
                } else {
                    #[cfg(nv_rs_rom_fw_vm_fixture)]
                    if fixture::fail_wb() {
                        return Err(EIO);
                    }
                    set_memory_wb(address, pages)
                }
            });
        }
        #[cfg(not(CONFIG_X86))]
        Ok(())
    }

    #[cfg(CONFIG_X86)]
    fn page_entry(&self, index: usize) -> RomResult<(u64, bindings::pteval_t, u32)> {
        let address = unsafe { self.cpu.cast::<u8>().add(index * PAGE_SIZE) };
        let mut level = 0;
        // SAFETY: The backing remains allocated and this owner serializes changes
        // to its cache mode. Read the entry once, like the kernel's PTE accessors.
        let entry = unsafe { bindings::lookup_address(address as _, &mut level) };
        if entry.is_null() {
            return Err(EIO);
        }
        let value = unsafe { ptr::read_volatile(&raw const (*entry).pte) };
        let pfn = unsafe { nv_rs_uvm_cpu_to_phys(address.cast()) } / PAGE_SIZE as u64;
        Ok((pfn, value, level))
    }

    fn verify_cache(&self, _uncached: bool) -> RomResult {
        #[cfg(CONFIG_X86)]
        {
            const PRESENT: bindings::pteval_t = 1 << bindings::_PAGE_BIT_PRESENT;
            const PAT: bindings::pteval_t = 1 << bindings::_PAGE_BIT_PAT;
            const PAT_LARGE: bindings::pteval_t = 1 << bindings::_PAGE_BIT_PAT_LARGE;
            const CACHE_MASK: bindings::pteval_t =
                PAT | (1 << bindings::_PAGE_BIT_PWT) | (1 << bindings::_PAGE_BIT_PCD);
            let mode = if _uncached {
                bindings::page_cache_mode__PAGE_CACHE_MODE_UC_MINUS
            } else {
                bindings::page_cache_mode__PAGE_CACHE_MODE_WB
            };
            let expected =
                unsafe { bindings::cachemode2protval(mode) } as bindings::pteval_t & CACHE_MASK;
            let first_pfn = self.phys / PAGE_SIZE as u64;
            for index in 0..self.len / PAGE_SIZE {
                let (pfn, mut value, level) = self.page_entry(index)?;
                if first_pfn.checked_add(index as u64) != Some(pfn) || value & PRESENT == 0 {
                    return Err(EIO);
                }
                if level > bindings::pg_level_PG_LEVEL_4K {
                    value = (value & !(PAT | PAT_LARGE))
                        | ((value & PAT_LARGE)
                            >> (bindings::_PAGE_BIT_PAT_LARGE - bindings::_PAGE_BIT_PAT));
                }
                if value & CACHE_MASK != expected {
                    return Err(EIO);
                }
            }
        }
        Ok(())
    }
}

struct Descriptor {
    spec: Spec,
    token: u64,
    tag: u32,
    allocation: Option<Allocation>,
}

struct Lease {
    pci: *mut c_void,
    dma_acquired: bool,
}

impl Drop for Lease {
    fn drop(&mut self) {
        unsafe {
            if self.dma_acquired {
                nv_rs_pci_dma_release(self.pci);
            }
            nv_rs_pci_put(self.pci);
        }
    }
}

#[cfg(not(nv_rs_rom_fw_host))]
#[pin_data]
struct Context {
    lease: Lease,
    dev: *mut bindings::device,
    mask: u64,
    alignment: u64,
    #[pin]
    descriptor: Mutex<Option<KBox<Descriptor>>>,
}

#[cfg(nv_rs_rom_fw_host)]
struct Context {
    lease: Lease,
    dev: *mut bindings::device,
    mask: u64,
    alignment: u64,
    descriptor: Mutex<Option<KBox<Descriptor>>>,
}

impl Context {
    fn lock_descriptor(&self) -> impl core::ops::DerefMut<Target = Option<KBox<Descriptor>>> + '_ {
        #[cfg(not(nv_rs_rom_fw_host))]
        return self.descriptor.lock();
        #[cfg(nv_rs_rom_fw_host)]
        return self.descriptor.lock().expect("ROM fixture descriptor lock");
    }

    fn check_live(&self) -> RomResult {
        if unsafe { nv_rs_pci_is_removed(self.lease.pci) } {
            return Err(ENODEV);
        }
        Ok(())
    }
}

fn next_token() -> RomResult<u64> {
    NEXT_TOKEN
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |current| {
            (current < i64::MAX as u64).then(|| current + 1)
        })
        .map_err(|_| ENOSPC)
}

fn kernel_status(code: i32) -> RomResult {
    if code < 0 {
        return Err(code);
    }
    Ok(())
}

fn status(result: RomResult) -> i32 {
    result.err().unwrap_or(0)
}

fn descriptor(slot: &mut Option<KBox<Descriptor>>, token: u64) -> Option<&mut Descriptor> {
    slot.as_deref_mut().filter(|d| d.token == token)
}

// Every entry point shares the lifetime contract in rom_fw_adapter.h. Calls
// borrow a live context and the sole owner serializes close against all calls.
unsafe fn context<'a>(raw: *mut c_void) -> RomResult<&'a Context> {
    unsafe { raw.cast::<Context>().as_ref() }.ok_or(EINVAL)
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_rom_fw_create(
    pci: *mut c_void,
    bits: u32,
    alignment: u64,
    out: *mut *mut c_void,
) -> i32 {
    status((|| {
        if out.is_null() {
            return Err(EINVAL);
        }
        unsafe { out.write(ptr::null_mut()) };
        if !(32..=64).contains(&bits)
            || !(PAGE_SIZE as u64..=MAX_BYTES as u64).contains(&alignment)
            || !alignment.is_power_of_two()
        {
            return Err(EINVAL);
        }
        if pci.is_null() || !unsafe { nv_rs_pci_get(pci) } {
            return Err(ENODEV);
        }
        let mut lease = Lease {
            pci,
            dma_acquired: false,
        };
        kernel_status(unsafe { nv_rs_pci_dma_acquire(pci, bits) })?;
        lease.dma_acquired = true;
        let dev = unsafe { nv_rs_pci_device(pci) }.cast::<bindings::device>();
        let mask = u64::MAX >> (64 - bits);
        let device_mask = unsafe { dev.as_ref().and_then(|dev| dev.dma_mask.as_ref()) };
        if device_mask.is_none_or(|device_mask| mask > *device_mask)
            || unsafe { nv_rs_pci_is_removed(pci) }
        {
            return Err(ENODEV);
        }

        #[cfg(not(nv_rs_rom_fw_host))]
        let ctx = KBox::pin_init(
            pin_init!(Context {
                lease,
                dev,
                mask,
                alignment,
                descriptor <- new_mutex!(None),
            }),
            GFP_KERNEL,
        )
        .map_err(|_| ENOMEM)?;
        #[cfg(nv_rs_rom_fw_host)]
        let ctx = Pin::new(
            KBox::new(
                Context {
                    lease,
                    dev,
                    mask,
                    alignment,
                    descriptor: Mutex::new(None),
                },
                GFP_KERNEL,
            )
            .map_err(|_| ENOMEM)?,
        );
        // SAFETY: The context remains at this address until close drops it.
        let raw = KBox::into_raw(unsafe { Pin::into_inner_unchecked(ctx) });
        unsafe { out.write(raw.cast()) };
        Ok(())
    })())
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_rom_fw_close(raw: *mut c_void) -> i32 {
    status((|| {
        let ctx = unsafe { context(raw) }?;
        if ctx.lock_descriptor().is_some() {
            return Err(EBUSY);
        }
        // SAFETY: The ABI requires the caller to exclude other users of ctx.
        unsafe { drop(KBox::from_raw(raw.cast::<Context>())) };
        Ok(())
    })())
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_rom_fw_desc_create(
    raw: *mut c_void,
    spec: *const Spec,
    token: *mut u64,
) -> i32 {
    status((|| {
        let ctx = unsafe { context(raw) }?;
        let spec = *unsafe { spec.as_ref() }.ok_or(EINVAL)?;
        if token.is_null() {
            return Err(EINVAL);
        }
        unsafe { token.write(0) };
        if spec.bytes == 0
            || spec.bytes > MAX_BYTES as u64
            || spec.alignment != 0
            || spec.physically_contiguous != 1
            || spec.reserved != 0
            || spec.flags != 0
        {
            return Err(EINVAL);
        }
        if spec.address_space != 1 || spec.cpu_cache > 1 {
            return Err(EOPNOTSUPP);
        }
        let mut slot = ctx.lock_descriptor();
        ctx.check_live()?;
        if slot.is_some() {
            return Err(EBUSY);
        }
        let identity = next_token()?;
        *slot = Some(
            KBox::new(
                Descriptor {
                    spec,
                    token: identity,
                    tag: 0,
                    allocation: None,
                },
                GFP_KERNEL,
            )
            .map_err(|_| ENOMEM)?,
        );
        unsafe { token.write(identity) };
        Ok(())
    })())
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_rom_fw_tag(raw: *mut c_void, token: u64, tag: u32) -> i32 {
    status((|| {
        let ctx = unsafe { context(raw) }?;
        let mut slot = ctx.lock_descriptor();
        descriptor(&mut slot, token).ok_or(EINVAL)?.tag = tag;
        Ok(())
    })())
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_rom_fw_allocate(raw: *mut c_void, token: u64) -> i32 {
    status((|| {
        let ctx = unsafe { context(raw) }?;
        let mut slot = ctx.lock_descriptor();
        let d = descriptor(&mut slot, token)
            .filter(|d| d.allocation.is_none())
            .ok_or(EINVAL)?;
        ctx.check_live()?;

        let bytes = (d.spec.bytes.max(ctx.alignment) as usize)
            .checked_next_power_of_two()
            .ok_or(ENOMEM)?;
        // Alignment was validated to be at least one page.
        let order = bytes
            .trailing_zeros()
            .wrapping_sub(PAGE_SIZE.trailing_zeros());
        if order > bindings::MAX_PAGE_ORDER {
            return Err(ENOMEM);
        }
        // get_free_pages uses the buddy allocator and guarantees a direct CPU
        // mapping. Pair it with free_pages at the original allocation order.
        let cpu = unsafe {
            bindings::get_free_pages_noprof(bindings::GFP_KERNEL | bindings::__GFP_ZERO, order)
        } as *mut c_void;
        if cpu.is_null() {
            return Err(ENOMEM);
        }

        let uncached = d.spec.cpu_cache == 1;
        // Record ownership before changing even the first page's cache mode.
        let backing = d.allocation.insert(Allocation {
            cpu,
            phys: unsafe { nv_rs_uvm_cpu_to_phys(cpu) },
            order,
            len: bytes,
            restore_wb: uncached,
            dma: None,
            verified: false,
            cookie: None,
            copied: false,
        });
        if uncached {
            backing.set_cache(true)?;
        }
        if let Err(error) = backing.verify_cache(uncached) {
            backing.restore_wb = true;
            return Err(error);
        }

        // The temporary page reference is only needed to identify the first
        // page for dma_map_page_attrs. The allocation owns all pages until free.
        let dma = unsafe {
            let page = nv_rs_uvm_dma_page_get(cpu);
            let address =
                bindings::dma_map_page_attrs(ctx.dev, page.cast(), 0, bytes, TO_DEVICE, 0);
            nv_rs_uvm_dma_page_put(page);
            #[cfg(CONFIG_DMA_API_DEBUG)]
            bindings::debug_dma_mapping_error(ctx.dev, address);
            address
        };
        if dma == bindings::dma_addr_t::MAX {
            return Err(EIO);
        }
        backing.dma = Some(dma);
        if (dma as u64)
            .checked_add((bytes as u64).saturating_sub(1))
            .is_none_or(|end| end > ctx.mask)
            || (dma as u64 & ctx.alignment.wrapping_sub(1)) != 0
            || ctx.check_live().is_err()
        {
            return Err(ERANGE);
        }
        backing.verified = true;
        Ok(())
    })())
}

fn sync_dma(_dev: *mut bindings::device, _dma: bindings::dma_addr_t, _len: usize, _for_cpu: bool) {
    #[cfg(nv_rs_rom_fw_host)]
    crate::backend::sync_dma(_dma, _len, _for_cpu);
    #[cfg(all(not(nv_rs_rom_fw_host), CONFIG_HAS_DMA, CONFIG_DMA_NEED_SYNC))]
    {
        use core::sync::atomic::AtomicUsize;

        // Mirrors dma_dev_need_sync(). The device flag bitmap is shared with
        // Linux's atomic bit operations. The fixed bit is in the first word.
        let word = unsafe { &raw mut (*_dev).flags }.cast::<usize>();
        let flags = unsafe { AtomicUsize::from_ptr(word) }.load(Ordering::Relaxed);
        let skip_sync = 1 << bindings::struct_device_flags_DEV_FLAG_DMA_SKIP_SYNC;
        if cfg!(CONFIG_DMA_API_DEBUG) || flags & skip_sync == 0 {
            unsafe {
                if _for_cpu {
                    bindings::__dma_sync_single_for_cpu(_dev, _dma, _len, TO_DEVICE);
                } else {
                    bindings::__dma_sync_single_for_device(_dev, _dma, _len, TO_DEVICE);
                }
            }
        }
    }
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_rom_fw_map(
    raw: *mut c_void,
    token: u64,
    offset: u64,
    bytes: u64,
    map_type: u32,
    flags: u32,
    cookie: *mut u64,
) -> i32 {
    status((|| {
        let ctx = unsafe { context(raw) }?;
        if cookie.is_null() {
            return Err(EINVAL);
        }
        unsafe { cookie.write(0) };
        let mut slot = ctx.lock_descriptor();
        let d = descriptor(&mut slot, token).ok_or(EINVAL)?;
        let backing = d.allocation.as_mut().ok_or(EINVAL)?;
        if !backing.verified
            || backing.cookie.is_some()
            || offset != 0
            || bytes != d.spec.bytes
            || map_type != 1
            || flags != 3
        {
            return Err(EINVAL);
        }
        let dma = backing.dma.ok_or(EINVAL)?;
        ctx.check_live()?;
        let identity = next_token()?;
        sync_dma(ctx.dev, dma, backing.len, true);
        backing.cookie = Some(identity);
        backing.copied = false;
        unsafe { cookie.write(identity) };
        Ok(())
    })())
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_rom_fw_copy(
    raw: *mut c_void,
    token: u64,
    cookie: u64,
    source: *const u8,
    bytes: u64,
) -> i32 {
    status((|| {
        let ctx = unsafe { context(raw) }?;
        if source.is_null() {
            return Err(EINVAL);
        }
        let mut slot = ctx.lock_descriptor();
        let d = descriptor(&mut slot, token).ok_or(EINVAL)?;
        let backing = d.allocation.as_mut().ok_or(EINVAL)?;
        if backing.cookie != Some(cookie) || bytes != d.spec.bytes {
            return Err(EINVAL);
        }
        ctx.check_live()?;
        // SAFETY: The caller supplies bytes readable and disjoint from the
        // private backing, which is in its CPU ownership interval.
        // The module gate excludes compiler-generated bulk-copy calls. Use
        // explicit stores here, including when the backing is uncached.
        for index in 0..bytes as usize {
            unsafe {
                backing
                    .cpu
                    .cast::<u8>()
                    .add(index)
                    .write_volatile(source.add(index).read());
            }
        }
        backing.copied = true;
        Ok(())
    })())
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_rom_fw_unmap(raw: *mut c_void, token: u64, cookie: u64) -> i32 {
    status((|| {
        let ctx = unsafe { context(raw) }?;
        let mut slot = ctx.lock_descriptor();
        let backing = descriptor(&mut slot, token)
            .and_then(|d| d.allocation.as_mut())
            .filter(|backing| backing.cookie == Some(cookie))
            .ok_or(EINVAL)?;
        sync_dma(ctx.dev, backing.dma.ok_or(EINVAL)?, backing.len, false);
        unsafe { bindings::dma_wmb() };
        backing.cookie = None;
        Ok(())
    })())
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_rom_fw_free(raw: *mut c_void, token: u64) -> i32 {
    status((|| {
        let ctx = unsafe { context(raw) }?;
        let mut slot = ctx.lock_descriptor();
        let d = descriptor(&mut slot, token).ok_or(EBUSY)?;
        let Some(backing) = d.allocation.as_mut() else {
            return Ok(());
        };
        if backing.cookie.is_some() {
            return Err(EBUSY);
        }
        backing.copied = false;
        backing.verified = false;
        if let Some(dma) = backing.dma.take() {
            unsafe { bindings::dma_unmap_page_attrs(ctx.dev, dma, backing.len, TO_DEVICE, 0) };
        }

        // If UC was attempted, a prefix may have changed even on error.
        // Keep the allocation pinned until its full range is proved WB.
        if backing.restore_wb {
            backing.set_cache(false)?;
            backing.verify_cache(false)?;
            backing.restore_wb = false;
        }
        if let Err(error) = backing.verify_cache(false) {
            backing.restore_wb = true;
            return Err(error);
        }
        #[cfg(nv_rs_rom_fw_vm_fixture)]
        fixture::record_before_free(d)?;
        let backing = d.allocation.take().ok_or(EBUSY)?;
        unsafe { bindings::free_pages(backing.cpu as _, backing.order) };
        Ok(())
    })())
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_rom_fw_destroy(raw: *mut c_void, token: u64) -> i32 {
    status((|| {
        let ctx = unsafe { context(raw) }?;
        let mut slot = ctx.lock_descriptor();
        if descriptor(&mut slot, token)
            .ok_or(EINVAL)?
            .allocation
            .is_some()
        {
            return Err(EBUSY);
        }
        *slot = None;
        Ok(())
    })())
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_rom_fw_info(raw: *mut c_void, token: u64, out: *mut Info) -> i32 {
    status((|| {
        let ctx = unsafe { context(raw) }?;
        if out.is_null() {
            return Err(EINVAL);
        }
        let mut slot = ctx.lock_descriptor();
        let d = descriptor(&mut slot, token).ok_or(EINVAL)?;
        let backing = d.allocation.as_ref().ok_or(EINVAL)?;
        if !backing.verified || backing.cookie.is_some() || !backing.copied {
            return Err(EINVAL);
        }
        let dma = backing.dma.ok_or(EINVAL)?;
        ctx.check_live()?;
        let info = Info {
            bytes: d.spec.bytes,
            allocated_bytes: backing.len as u64,
            dma_address: dma as u64,
            cpu_cache: d.spec.cpu_cache,
            address_space: d.spec.address_space,
            physically_contiguous: 1,
            tag: d.tag,
            copied: 1,
            reserved: 0,
        };
        unsafe { out.write(info) };
        Ok(())
    })())
}

#[cfg(nv_rs_rom_fw_vm_fixture)]
mod rom_fw_test;

#[cfg(nv_rs_rom_fw_vm_fixture)]
mod fixture {
    use super::*;
    use core::sync::atomic::AtomicU32;

    const MAX_PAGES: usize = 128;
    static WB_FAILURES: AtomicU32 = AtomicU32::new(0);

    #[repr(C)]
    pub(super) struct Audit {
        bytes: u64,
        pub(super) allocated: u64,
        pub(super) hash: u64,
        pub(super) pages: u32,
        reserved: u32,
        pub(super) pfn: [u64; MAX_PAGES],
        pub(super) pte: [u64; MAX_PAGES],
        pub(super) level: [u32; MAX_PAGES],
    }

    // The EDU fixture serializes all ROM operations and reads of this audit.
    static mut LAST_FREE: Audit = Audit {
        bytes: 0,
        allocated: 0,
        hash: 0,
        pages: 0,
        reserved: 0,
        pfn: [0; MAX_PAGES],
        pte: [0; MAX_PAGES],
        level: [0; MAX_PAGES],
    };

    pub(super) fn fail_wb() -> bool {
        WB_FAILURES
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |count| {
                count.checked_sub(1)
            })
            .is_ok()
    }

    #[unsafe(no_mangle)]
    pub(super) extern "C" fn nv_rs_rom_fw_vm_fail_wb(count: u32) {
        WB_FAILURES.store(count, Ordering::Relaxed);
    }

    #[unsafe(no_mangle)]
    pub(super) unsafe extern "C" fn nv_rs_rom_fw_vm_last_free(out: *mut Audit) {
        unsafe { ptr::copy_nonoverlapping(&raw const LAST_FREE, out, 1) };
    }

    fn audit(d: &Descriptor, out: *mut Audit) -> RomResult {
        let backing = d.allocation.as_ref().ok_or(EINVAL)?;
        let pages = backing.len / PAGE_SIZE;
        if pages > MAX_PAGES || (backing.dma.is_some() && backing.cookie.is_none()) {
            return Err(EINVAL);
        }

        // Initialize caller-provided storage before forming a Rust reference.
        let out = unsafe {
            out.write_bytes(0, 1);
            &mut *out
        };
        out.bytes = d.spec.bytes;
        out.allocated = backing.len as u64;
        out.hash = 14695981039346656037;
        out.pages = pages as u32;
        // DMA has either been synced for the CPU or unmapped.
        let bytes =
            unsafe { core::slice::from_raw_parts(backing.cpu.cast::<u8>(), d.spec.bytes as usize) };
        for byte in bytes {
            out.hash = (out.hash ^ u64::from(*byte)).wrapping_mul(1099511628211);
        }
        for index in 0..pages {
            let (pfn, pte, level) = backing.page_entry(index)?;
            out.pfn[index] = pfn;
            out.pte[index] = pte as u64;
            out.level[index] = level;
        }
        Ok(())
    }

    pub(super) fn record_before_free(d: &Descriptor) -> RomResult {
        // The single EDU test thread is the sole accessor.
        audit(d, &raw mut LAST_FREE)
    }

    #[unsafe(no_mangle)]
    pub(super) unsafe extern "C" fn nv_rs_rom_fw_vm_audit(
        raw: *mut c_void,
        token: u64,
        out: *mut Audit,
    ) -> i32 {
        status((|| {
            let ctx = unsafe { context(raw) }?;
            if out.is_null() {
                return Err(EINVAL);
            }
            let mut slot = ctx.lock_descriptor();
            audit(descriptor(&mut slot, token).ok_or(EINVAL)?, out)
        })())
    }
}

#[cfg(nv_rs_rom_fw_host)]
#[path = "../../tests/rom-fw-mock/firmware_contract.rs"]
mod firmware_contract;

#[cfg(nv_rs_rom_fw_host)]
pub(crate) use firmware_contract::check as check_contract;

// Direct same-crate calls to native Rust modules.
#[cfg(nv_rs_unified)]
use crate::pci_adapter_native::nv_rs_pci_dma_release;
#[cfg(nv_rs_unified)]
use crate::pci_adapter_native::nv_rs_pci_get;
#[cfg(nv_rs_unified)]
use crate::pci_adapter_native::nv_rs_pci_is_removed;
#[cfg(nv_rs_unified)]
use crate::uvm_page_native::nv_rs_uvm_cpu_to_phys;
#[cfg(nv_rs_unified)]
use crate::uvm_page_native::nv_rs_uvm_dma_page_put;

// Direct same-crate calls to native Rust modules.
#[cfg(nv_rs_unified)]
use crate::pci_adapter_native::nv_rs_pci_device;
#[cfg(nv_rs_unified)]
use crate::pci_adapter_native::nv_rs_pci_dma_acquire;
#[cfg(nv_rs_unified)]
use crate::pci_adapter_native::nv_rs_pci_put;
#[cfg(nv_rs_unified)]
use crate::uvm_page_native::nv_rs_uvm_dma_page_get;

// Standalone FFI declarations for individually compiled oracle and guest modules.
#[cfg(not(nv_rs_unified))]
unsafe extern "C" {
    fn nv_rs_pci_dma_release(pci: *mut c_void);
    fn nv_rs_pci_get(pci: *mut c_void) -> bool;
    fn nv_rs_pci_is_removed(pci: *mut c_void) -> bool;
    fn nv_rs_uvm_cpu_to_phys(cpu: *mut c_void) -> u64;
    fn nv_rs_uvm_dma_page_put(page: *mut c_void);
    fn nv_rs_pci_device(pci: *mut c_void) -> *mut c_void;
    fn nv_rs_pci_dma_acquire(pci: *mut c_void, bits: u32) -> i32;
    fn nv_rs_pci_put(pci: *mut c_void);
    fn nv_rs_uvm_dma_page_get(cpu: *mut c_void) -> *mut c_void;
}
