// SPDX-License-Identifier: MIT

//! RMAPI long-term user pins and the system-memory allocation lifetime.

use core::{ffi::c_void, mem, ptr};
use kernel::{bindings as b, task::Task};

use super::{
    rmapi_host_dma::nv_rs_rmapi_alloc_unmap_dma,
    rmapi_mmap::nv_rs_rmapi_vm_operations,
    rmapi_pages::{allocation_bytes, allocate_zeroed, log_uncached_leak, nv_rs_sysmem_pool_push_page},
    rmapi_system_view::{nv_rs_rmapi_alloc_unmap, AllocLock, Allocation},
};

const INSUFFICIENT_RESOURCES: u32 = 0x1a;
const INVALID_ADDRESS: u32 = 0x1e;
const INVALID_ARGUMENT: u32 = 0x1f;
const NO_MEMORY: u32 = 0x51;
const PAGE_SIZE: usize = 1 << b::PAGE_SHIFT;
const MAX_SOURCES: usize = 1024;

#[allow(improper_ctypes)]
unsafe extern "C" {
    static mut nv_rs_rmapi_pool_retain: i32;
    fn nv_rs_sysmem_may_release(pages: *mut *mut b::page, count: u64, uncached: bool) -> bool;
    fn nv_rs_pinned_area_bytes(start: u64, end: u64, vma_start: u64, vma_end: u64) -> u64;
    fn nv_rs_pinned_range_cache(bytes: u64, uncached: u64, write_combined: u64) -> u32;
    fn nv_rs_pinned_sources_add(
        owners: *mut *mut c_void, owner_count: *mut u64, sources: *mut *mut c_void,
        source_count: *mut u64, capacity: u64, owner: *mut c_void,
        held: *const *mut c_void, held_count: u64,
    ) -> bool;
}

/// Snapshot names before RM locks. The mmap read lock pins each VMA and
/// file, while the snapshot protects the name against concurrent rename.
#[cfg(nv_rs_unified)]
#[inline(never)]
pub(crate) fn mapped_version() -> crate::caller_version::CallerVersion {
    let mut version = crate::caller_version::CallerVersion::default();
    // SAFETY: current owns its mm throughout this syscall. Snapshots stay in
    // place (the name may point inside them) and are released before advancing.
    unsafe {
        let mm = (*Task::current_raw()).mm;
        if mm.is_null() {
            return version;
        }
        let lock = MapReadLock::lock(mm);
        let mut start = 0;
        loop {
            let vma = b::find_vma(lock.0, start);
            if vma.is_null() {
                break;
            }
            start = (*vma).__bindgen_anon_1.__bindgen_anon_1.vm_end;
            let file = (*vma).vm_file;
            if (*vma).__bindgen_anon_2.vm_flags & b::VM_EXEC == 0 || file.is_null() {
                continue;
            }
            let dentry = (*file).__bindgen_anon_1.f_path.dentry;
            if dentry.is_null() || (*(*file).f_inode).i_mode as u32 & b::S_IFMT != b::S_IFREG {
                continue;
            }
            let mut snapshot = core::mem::MaybeUninit::<b::name_snapshot>::uninit();
            let ptr = snapshot.as_mut_ptr();
            b::take_dentry_name_snapshot(ptr, dentry);
            let name = (*ptr).name;
            let len = name.__bindgen_anon_1.__bindgen_anon_1.len as usize;
            let keep = version.observe(core::slice::from_raw_parts(name.name, len));
            b::release_dentry_name_snapshot(ptr);
            if !keep {
                break;
            }
        }
    }
    version
}

struct MapReadLock(*mut b::mm_struct);

impl MapReadLock {
    fn lock(mm: *mut b::mm_struct) -> Self {
        unsafe { b::mmap_read_lock(mm) };
        Self(mm)
    }
}

impl Drop for MapReadLock {
    fn drop(&mut self) {
        unsafe { b::mmap_read_unlock(self.0) };
    }
}

unsafe fn pages(allocation: *mut Allocation) -> *mut *mut b::page {
    unsafe { (&raw mut (*allocation).pages).cast() }
}

/// Writable NVOS32 output pins. A fixed reply can cross one page boundary.
/// The transport already read the same range with copy_from_user.
pub(super) struct DescriptorReply {
    pages: [*mut b::page; 2],
    count: usize,
    address: usize,
    size: usize,
    pub(super) created_id: u64,
}

impl DescriptorReply {
    fn empty(address: usize, size: usize) -> Self {
        Self { pages: [ptr::null_mut(); 2], count: 0, address, size, created_id: 0 }
    }

    fn pin(&mut self, _lock: &MapReadLock) -> bool {
        let offset = self.address & (PAGE_SIZE - 1);
        let required = (offset + self.size).div_ceil(PAGE_SIZE);
        // SAFETY: size is in 1..=PAGE_SIZE, so the array covers every page.
        // The caller holds current's mmap lock. Drop releases even a short pin.
        let got = unsafe {
            b::pin_user_pages(self.address - offset, required, b::FOLL_WRITE, self.pages.as_mut_ptr())
        };
        self.count = got.max(0) as usize;
        self.count == required
    }

    /// Failed imports still report their status by ordinary copyout, even to
    /// I/O mappings that cannot be pinned. Successful ones must pin before RM.
    pub(super) fn admit(command: u32, address: u64, size: usize, status: &mut u32) -> Option<Self> {
        if command != 0x4a || *status != 0 {
            return None;
        }
        *status = INVALID_ADDRESS;
        let address = usize::try_from(address).ok()?;
        if address == 0 || size == 0 || size > PAGE_SIZE || address.checked_add(size).is_none() {
            return None;
        }
        // SAFETY: the ioctl runs in the calling task throughout admission and copyout.
        let mm = unsafe { (*Task::current_raw()).mm };
        if mm.is_null() {
            return None;
        }
        let mut reply = Self::empty(address, size);
        if !reply.pin(&MapReadLock::lock(mm)) {
            return None;
        }
        *status = 0;
        Some(reply)
    }

    #[inline(never)]
    pub(super) fn copy(self, source: &[u8]) -> bool {
        if source.len() != self.size {
            return false;
        }
        // SAFETY: same task and syscall as admission, with the same live mm.
        let mm = unsafe { (*Task::current_raw()).mm };
        let mut mapped = Self::empty(self.address, self.size);
        // Declare the lock last so every unpin happens after mmap_read_unlock.
        let lock = MapReadLock::lock(mm);
        if !mapped.pin(&lock) || mapped.pages != self.pages {
            return false;
        }
        // SAFETY: pins protect pages, not their VAs. Check both identities
        // before copying and do not fault a discarded PTE back into existence.
        unsafe {
            b::copy_to_user_nofault(
                ptr::without_provenance_mut(self.address), source.as_ptr().cast(), source.len(),
            ) == 0
        }
    }
}

impl Drop for DescriptorReply {
    fn drop(&mut self) {
        if self.count != 0 {
            // SAFETY: exactly count entries were pinned by GUP and remain owned.
            unsafe { b::unpin_user_pages(self.pages.as_mut_ptr(), self.count) };
        }
    }
}

struct PinAttempt {
    allocation: *mut Allocation,
    pinned: usize,
}

impl PinAttempt {
    fn new(count: usize) -> Result<Self, u32> {
        let allocation = allocate_zeroed(allocation_bytes(count)?, mem::align_of::<Allocation>())
            .cast::<Allocation>();
        if allocation.is_null() {
            return Err(NO_MEMORY);
        }
        Ok(Self { allocation, pinned: 0 })
    }

    fn pin(&mut self, _lock: &MapReadLock, start: usize, count: usize, flags: u32) -> Result<(), u32> {
        unsafe {
            let pages = pages(self.allocation);
            while self.pinned < count {
                let chunk = count.wrapping_sub(self.pinned).min(1024);
                let next = start.wrapping_add(self.pinned << b::PAGE_SHIFT);
                let got = b::pin_user_pages(next, chunk, flags, pages.add(self.pinned));
                if got <= 0 {
                    return Err(INVALID_ADDRESS);
                }
                self.pinned = self.pinned.wrapping_add(got as usize);
            }
        }
        Ok(())
    }

    fn retain_sources(&mut self, scan: &Scan) -> Result<(), u32> {
        let count = scan.source_count;
        if count == 0 {
            return Ok(());
        }
        let kept = allocate_zeroed(
            (count as usize).wrapping_mul(mem::size_of::<*mut Allocation>()),
            mem::align_of::<*mut Allocation>(),
        ).cast::<*mut Allocation>();
        if kept.is_null() {
            return Err(NO_MEMORY);
        }
        let _lock = AllocLock::lock();
        unsafe {
            (*self.allocation).sources = kept;
            for index in 0..count as usize {
                let source = scan.set.add(index).read();
                if !nv_rs_alloc_reg_retain_ptr(source) {
                    return Err(INVALID_ADDRESS);
                }
                kept.add(index).write(source.cast());
                (*self.allocation).source_count = (index as u64).wrapping_add(1);
            }
        }
        Ok(())
    }
}

impl Drop for PinAttempt {
    fn drop(&mut self) {
        unsafe {
            if self.pinned != 0 {
                b::unpin_user_pages(pages(self.allocation), self.pinned);
            }
            put_sources(self.allocation);
            b::kvfree(self.allocation.cast());
        }
    }
}

struct Scan {
    set: *mut *mut c_void,
    owner_count: u64,
    source_count: u64,
    uncached: u64,
    write_combined: u64,
    error: Option<u32>,
}

impl Scan {
    fn new() -> Self {
        Self {
            set: ptr::null_mut(),
            owner_count: 0,
            source_count: 0,
            uncached: 0,
            write_combined: 0,
            error: None,
        }
    }

    unsafe fn collect(&mut self, owner: *mut Allocation, overlap: u64) {
        unsafe {
            if (*owner).kernel_uc {
                if (*owner).page_cache() == super::page_cache::PageCache::WriteCombined {
                    self.write_combined = self.write_combined.wrapping_add(overlap);
                } else {
                    self.uncached = self.uncached.wrapping_add(overlap);
                }
            }
            if self.error.is_some() {
                return;
            }
            if self.set.is_null() {
                self.set = allocate_zeroed(
                    2 * MAX_SOURCES * mem::size_of::<*mut c_void>(),
                    mem::align_of::<*mut c_void>(),
                ).cast();
                if self.set.is_null() {
                    self.error = Some(NO_MEMORY);
                    return;
                }
            }
            let owner_ptr: *mut c_void = owner.cast();
            let (held, count) = if (*owner).user_pinned {
                ((*owner).sources.cast::<*mut c_void>().cast_const(), (*owner).source_count)
            } else {
                (&raw const owner_ptr, 1)
            };
            if !nv_rs_pinned_sources_add(
                self.set.add(MAX_SOURCES), &mut self.owner_count, self.set, &mut self.source_count,
                MAX_SOURCES as u64, owner_ptr, held, count,
            ) {
                self.error = Some(INSUFFICIENT_RESOURCES);
            }
        }
    }

    fn range(lock: &MapReadLock, start: usize, end: usize) -> Self {
        let mut scan = Self::new();
        unsafe {
            let mut vma = b::find_vma(lock.0, start);
            while !vma.is_null() {
                let bounds = (*vma).__bindgen_anon_1.__bindgen_anon_1;
                if bounds.vm_start >= end {
                    break;
                }
                if (*vma).vm_ops == &raw const nv_rs_rmapi_vm_operations {
                    let owner = (*vma).vm_private_data.cast::<Allocation>();
                    if !owner.is_null() {
                        let overlap = nv_rs_pinned_area_bytes(
                            start as u64, end as u64, bounds.vm_start as u64, bounds.vm_end as u64,
                        );
                        scan.collect(owner, overlap);
                    }
                }
                vma = b::find_vma(lock.0, bounds.vm_end);
            }
        }
        scan
    }
}

impl Drop for Scan {
    fn drop(&mut self) {
        unsafe { b::kvfree(self.set.cast()) };
    }
}

unsafe fn put_sources(allocation: *mut Allocation) {
    unsafe {
        let sources = (*allocation).sources;
        for index in (0..(*allocation).source_count as usize).rev() {
            nv_rs_rmapi_alloc_put(sources.add(index).read());
        }
        b::kvfree(sources.cast());
    }
}

#[no_mangle]
pub(super) unsafe extern "C" fn nv_rs_rmapi_alloc_destroy(allocation: *mut Allocation, charge: u64) {
    unsafe {
        if (*allocation).gtt {
            super::rmapi_pages::release_gtt((*allocation).count);
        }
        super::rmapi_system_view::clear_atomic_pins(allocation);
        let user_pinned = (*allocation).user_pinned;
        let external = (*allocation).external;
        if !external.is_null() {
            b::kvfree(allocation.cast());
            super::rmapi_external::destroy(external);
            let _lock = AllocLock::lock();
            nv_rs_alloc_reg_release_charge(charge, user_pinned);
            return;
        }
        nv_rs_rmapi_alloc_unmap_dma(allocation.cast());
        nv_rs_rmapi_alloc_unmap(allocation);
        if !(*allocation).coherent_cpu.is_null() {
            b::dma_free_attrs(
                (*allocation).coherent_dev, (*allocation).coherent_bytes,
                (*allocation).coherent_cpu, (*allocation).coherent_dma, 0,
            );
            b::put_device((*allocation).coherent_dev);
            b::kvfree(allocation.cast());
            let _lock = AllocLock::lock();
            nv_rs_alloc_reg_release_charge(charge, false);
            return;
        }
        let pages = pages(allocation);
        let count = (*allocation).count;
        if (*allocation).user_pinned {
            #[cfg(nv_rs_unified)]
            if (*allocation).kms_pages {
                for i in 0..count as usize {
                    crate::uvm_page_native::put_page_reference(pages.add(i).read());
                }
            } else {
                b::unpin_user_pages_dirty_lock(pages, count as usize, (*allocation).writable);
            }
            #[cfg(not(nv_rs_unified))]
            b::unpin_user_pages_dirty_lock(pages, count as usize, (*allocation).writable);
            // Only then may owners of pages pinned through their VMAs restore write-back.
            put_sources(allocation);
        } else if nv_rs_sysmem_may_release(pages.cast(), count, (*allocation).kernel_uc) {
            #[cfg(all(nv_rs_unified, not(nv_rs_rmapi_edu)))]
            let count = if (*allocation).cache == 0 && !(*allocation).contiguous && !(*allocation).kernel_uc {
                super::rmapi_pages::wb::retain(core::slice::from_raw_parts_mut(pages, count as usize)) as u64
            } else { count };
            let retain = ptr::read_volatile(&raw const nv_rs_rmapi_pool_retain);
            for index in 0..count as usize {
                let page = pages.add(index).read();
                if retain == 0 {
                    b::__free_pages(page, 0);
                } else {
                    nv_rs_sysmem_pool_push_page(page);
                }
            }
        } else {
            log_uncached_leak(count);
        }
        b::kvfree(allocation.cast());
        let _lock = AllocLock::lock();
        nv_rs_alloc_reg_release_charge(charge, user_pinned);
    }
}

/// # Safety
/// The caller transfers one registered allocation reference and must not hold
/// the allocation lock. A final put may block while destroying the backing.
pub(super) unsafe fn nv_rs_rmapi_alloc_put(allocation: *mut Allocation) {
    let mut charge = 0;
    let destroy = {
        let _lock = AllocLock::lock();
        unsafe { nv_rs_alloc_reg_put_ptr(allocation.cast(), &mut charge) }
    };
    if destroy {
        unsafe { nv_rs_rmapi_alloc_destroy(allocation, charge) };
    }
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_rmapi_os_unlock_user_pages(token: u64) {
    release_token(token);
}

fn release_token(token: u64) {
    let mut allocation: *mut Allocation = ptr::null_mut();
    let mut charge = 0;
    let destroy = {
        let _lock = AllocLock::lock();
        unsafe { nv_rs_alloc_reg_mark_freed_and_put(token, (&mut allocation as *mut *mut Allocation).cast(), &mut charge) }
    };
    if destroy && !allocation.is_null() {
        unsafe { nv_rs_rmapi_alloc_destroy(allocation, charge) };
    }
}

/// Register pinned KMS memory as a writable OS descriptor and return its
/// coherent linear DMA base. A successful registration transfers the token
/// to RM, which releases the mapping and page references together.
///
/// # Safety
/// The caller owns all referenced pages until this returns and must hold
/// neither the RM node mutex nor the allocation mutex.
#[cfg(nv_rs_unified)]
#[no_mangle]
pub unsafe fn nv_rs_rmapi_register_kms_pages(
    client: u32, device: u32, handle: u32, gpu: u32, source: &[*mut b::page],
) -> Result<u64, i32> {
    // SAFETY: The caller supplies a live page list and no RM locks.
    unsafe { register_kms_pages(client, device, handle, gpu, source, true) }
}

/// Register coherent, potentially scattered pages for an offscreen RM
/// export. The RM descriptor takes independent page and DMA references.
///
/// # Safety
/// The caller owns the source pages and holds neither RM mutex.
#[cfg(nv_rs_unified)]
#[no_mangle]
pub unsafe fn nv_rs_rmapi_register_offscreen_pages(
    client: u32, device: u32, handle: u32, gpu: u32, source: &[*mut b::page],
) -> Result<(), i32> {
    // SAFETY: Same ownership as the scanout registration above.
    unsafe { register_kms_pages(client, device, handle, gpu, source, false) }.map(|_| ())
}

#[cfg(nv_rs_unified)]
unsafe fn register_kms_pages(
    client: u32, device: u32, handle: u32, gpu: u32, source: &[*mut b::page], linear: bool,
) -> Result<u64, i32> {
    if source.is_empty() || source.len() > u32::MAX as usize || source.iter().any(|p| p.is_null()) {
        return Err(-22);
    }
    let count = source.len() as u64;
    let bytes = count.checked_mul(PAGE_SIZE as u64).ok_or(-22)?;
    let reservation = super::rmapi_pages::Reservation::pinned(count).map_err(|_| -12)?;
    let pin = PinAttempt::new(source.len()).map_err(|_| -12)?;
    let allocation = pin.allocation;
    let mut token = 0;
    // SAFETY: the unpublished allocation has room for all page pointers.
    // Finish acquiring the references before releasing the registry lock.
    unsafe {
        (*allocation).count = count;
        (*allocation).user_pinned = true;
        (*allocation).kms_pages = true;
        (*allocation).writable = true;
        let _lock = AllocLock::lock();
        if !nv_rs_alloc_reg_insert(allocation.cast(), count, count, 0, true, &mut token) {
            return Err(-12);
        }
        (*allocation).token = token;
        for (i, &page) in source.iter().enumerate() {
            crate::uvm_page_native::get_page_reference(page);
            pages(allocation).add(i).write(page);
        }
        reservation.registered();
        mem::forget(pin);
    }
    let result = (|| {
        super::rmapi_system_view::pin_atomic(token, 0, bytes)?;
        let base = super::rmapi_host_dma::kms_span(gpu, token, count, linear)?;
        let lock = super::NodeLock::uninterruptible();
        // SAFETY: the node guard excludes mutation and teardown until registration returns.
        let node = unsafe { lock.state().cast::<crate::rmapi_node::Node>().as_mut() }
            .ok_or(INVALID_ARGUMENT)?;
        let status = node.register_external_user_pages(client, device, handle, gpu, token, bytes);
        if status.0 == 0 { Ok(base) } else { Err(status.0) }
    })();
    result.map_err(|status| {
        // No RM handle was published. This also unwinds any atomic pin and DMA mapping.
        release_token(token);
        match status {
            NO_MEMORY | INSUFFICIENT_RESOURCES => -12,
            0x56 => -95,
            _ => -22,
        }
    })
}

/// Classify failed NV_ESC_RM_ALLOC_MEMORY imports before taking RM.
/// Only a whole range inside one I/O VMA is an unsupported descriptor.
pub(super) fn descriptor_status(command: u32, status: u32, address: u64, count: u64) -> u32 {
    const ALLOC_MEMORY: u32 = 0x27;
    const NOT_SUPPORTED: u32 = 0x56;
    if command != ALLOC_MEMORY || status != INVALID_ADDRESS || count == 0 {
        return status;
    }
    let Ok(start) = usize::try_from(address) else { return status };
    let task = kernel::current!();
    let Some(mm) = task.mm() else { return status };
    let guard = mm.mmap_read_lock();
    let Some(vma) = guard.vma_lookup(start) else { return status };
    if vma.flags() & (b::VM_IO | b::VM_PFNMAP) != 0
        && count <= ((vma.end() - start) / PAGE_SIZE) as u64
    {
        NOT_SUPPORTED
    } else {
        status
    }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_os_lock_user_pages(
    address: u64, count: u64, writable: bool, out: *mut u64,
) -> u32 {
    let result = (|| unsafe {
        let mm = (*Task::current_raw()).mm;
        let start = usize::try_from(address).map_err(|_| INVALID_ARGUMENT)?;
        if count == 0 || out.is_null() || mm.is_null() || start & (PAGE_SIZE - 1) != 0 {
            return Err(INVALID_ARGUMENT);
        }
        let reservation = super::rmapi_pages::Reservation::pinned(count)?;
        let pages = usize::try_from(count).map_err(|_| NO_MEMORY)?;
        let bytes = pages.checked_mul(PAGE_SIZE).ok_or(INVALID_ADDRESS)?;
        let end = start.checked_add(bytes).ok_or(INVALID_ADDRESS)?;
        let mut pin = PinAttempt::new(pages)?;
        let cache = {
            // The VMAs and their owners remain stable until the source references are held.
            let lock = MapReadLock::lock(mm);
            let flags = b::FOLL_LONGTERM | if writable { b::FOLL_WRITE } else { 0 };
            pin.pin(&lock, start, pages, flags)?;
            let scan = Scan::range(&lock, start, end);
            let cache = nv_rs_pinned_range_cache(bytes as u64, scan.uncached, scan.write_combined);
            if cache == u32::MAX {
                return Err(INVALID_ADDRESS);
            }
            if let Some(error) = scan.error {
                return Err(error);
            }
            pin.retain_sources(&scan)?;
            cache
        };
        let allocation = pin.allocation;
        (*allocation).count = count;
        (*allocation).cache = cache;
        (*allocation).kernel_uc = cache != 0;
        (*allocation).user_pinned = true;
        (*allocation).writable = writable;
        let mut token = 0;
        let inserted = {
            let _lock = AllocLock::lock();
            nv_rs_alloc_reg_insert(allocation.cast(), count, count, 0, true, &mut token)
        };
        if !inserted {
            return Err(NO_MEMORY);
        }
        reservation.registered();
        (*allocation).token = token;
        out.write(token);
        mem::forget(pin);
        Ok(())
    })();
    result.err().unwrap_or(0)
}

// Internal allocation registry calls use the Rust definition in this crate.
#[cfg(nv_rs_unified)]
use crate::rmapi_node::memory_os::{nv_rs_alloc_reg_insert, nv_rs_alloc_reg_mark_freed_and_put, nv_rs_alloc_reg_put_ptr, nv_rs_alloc_reg_release_charge, nv_rs_alloc_reg_retain_ptr};

// Standalone FFI declarations for individually compiled oracle and guest modules.
#[cfg(not(nv_rs_unified))]
unsafe extern "C" {
    fn nv_rs_alloc_reg_insert(allocation: *mut Allocation, count: u64, charge: u64, map_charge: u64, pinned: bool, token: *mut u64) -> bool;
    fn nv_rs_alloc_reg_mark_freed_and_put(token: u64, allocation: *mut *mut Allocation, charge: *mut u64) -> bool;
    fn nv_rs_alloc_reg_put_ptr(allocation: *mut c_void, charge: *mut u64) -> bool;
    fn nv_rs_alloc_reg_release_charge(charge: u64, pinned: bool);
    fn nv_rs_alloc_reg_retain_ptr(allocation: *mut c_void) -> bool;
}
