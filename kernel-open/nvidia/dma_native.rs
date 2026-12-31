// SPDX-License-Identifier: MIT

//! Coherent device DMA allocations, backing identity, and mapping lifetime.

use core::{
    alloc::Layout,
    cell::UnsafeCell,
    ffi::c_void,
    mem::size_of,
    ptr,
    sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
};
#[cfg(not(nv_rs_dma_host))]
use kernel::{
    alloc::{
        allocator::Kmalloc,
        flags::{__GFP_ZERO, GFP_KERNEL},
        Allocator, NumaNode,
    },
    bindings, static_lock_class,
    types::Opaque,
};

#[cfg(nv_rs_dma_host)]
#[path = "../../tests/dma-mock/native_backend.rs"]
mod host;
#[cfg(nv_rs_dma_host)]
use host::{bindings, Lock};
#[cfg(not(nv_rs_dma_host))]
type Lock = Opaque<bindings::mutex>;

#[cfg(all(nv_rs_dma_host, test))]
#[path = "../../tests/dma-mock/native_adapter.rs"]
mod native_adapter;

#[cfg(nv_rs_dma_guest)]
mod edu_irq_fixture;

#[cfg(nv_rs_dma_guest)]
mod edu_probe;

#[cfg(nv_rs_dma_guest)]
const __LOG_PREFIX: &[u8] = b"nv_rs_edu_test\0";

#[cfg(nv_rs_dma_guest)]
mod fault_word_test;

const SLOTS: usize = 64;
// GB20B ZERO_FB requires a contiguous 133 MiB GSP heap.
const MAX_BYTES: u64 = 256 * 1024 * 1024;

const MAX_PCI_CONTEXTS: u32 = 160;
static PCI_CONTEXTS: AtomicU32 = AtomicU32::new(0);

struct RetentionSlot;

impl RetentionSlot {
    fn acquire() -> Result<Self, i32> {
        PCI_CONTEXTS.try_update(Ordering::Relaxed, Ordering::Relaxed, |count| {
            (count < MAX_PCI_CONTEXTS).then(|| count + 1)
        }).map_err(|_| err(bindings::EBUSY))?;
        Ok(Self)
    }
}

impl Drop for RetentionSlot {
    fn drop(&mut self) {
        PCI_CONTEXTS.fetch_sub(1, Ordering::Relaxed);
    }
}

#[cfg(nv_rs_unified)]
pub(crate) fn retained_context_count() -> u32 {
    PCI_CONTEXTS.load(Ordering::Relaxed)
}

static NEXT_TOKEN: AtomicU64 = AtomicU64::new(1);

unsafe extern "C" {








}

#[repr(C)]
/// Stable token describing the allocation and its CPU-side limits.
#[derive(Clone, Copy, Default)]
pub struct Backing {
    pub(crate) token: u64,
    pub(crate) cpu_token: u64,
    pub(crate) bytes: u64,
    pub(crate) alignment: u64,
    pub(crate) coherent: u32,
    pub(crate) reserved: u32,
}

#[repr(C)]
/// Stable token describing one live logical DMA mapping.
#[derive(Clone, Copy, Default)]
pub struct Mapping {
    pub(crate) token: u64,
    pub(crate) address: u64,
    pub(crate) bytes: u64,
}

const _: () = assert!(size_of::<Backing>() == 40 && size_of::<Mapping>() == 24);

#[derive(Default)]
struct Slot {
    token: u64,
    bytes: u64,
    alignment: u64,
    allocated: usize,
    cpu: *mut c_void,
    dma: bindings::dma_addr_t,
    mapped: bool,
}

impl Slot {
    fn live(&self) -> bool {
        !self.cpu.is_null()
    }

    fn matches(&self, backing: &Backing) -> bool {
        self.live()
            && self.token == backing.token
            && self.token == backing.cpu_token
            && self.bytes == backing.bytes
            && self.alignment == backing.alignment
    }

    fn mapped_as(&self, mapping: Option<&Mapping>) -> bool {
        self.mapped
            && mapping.is_some_and(|mapping| {
                self.token == mapping.token
                    && self.dma as u64 == mapping.address
                    && self.bytes == mapping.bytes
            })
    }

    fn free(&mut self, dev: *mut bindings::device) {
        // The caller owns this live slot and has proven that its DMA is idle.
        unsafe { bindings::dma_free_attrs(dev, self.allocated, self.cpu, self.dma, 0) };
        *self = Slot::default();
    }
}

struct Lease {
    device: *mut bindings::device,
    pci: *mut c_void,
    acquired: bool,
}

impl Drop for Lease {
    fn drop(&mut self) {
        unsafe {
            if self.pci.is_null() {
                bindings::put_device(self.device);
            } else {
                if self.acquired {
                    nv_rs_pci_dma_release(self.pci);
                }
                nv_rs_pci_put(self.pci);
            }
        }
    }
}

pub(crate) struct Context {
    #[cfg(nv_rs_unified)]
    retained: crate::retained_native::Link,
    device: *mut bindings::device,
    pci: *mut c_void,
    pci_abandoned: AtomicBool,
    retention_slot: UnsafeCell<Option<RetentionSlot>>,
    #[cfg(not(nv_rs_dma_host))]
    module_pinned: AtomicBool,
    lock: Lock,
    mask: u64,
    slots: UnsafeCell<[Slot; SLOTS]>,
}

struct Locked<'a>(&'a Context);

impl Drop for Locked<'_> {
    fn drop(&mut self) {
        #[cfg(not(nv_rs_dma_host))]
        unsafe {
            bindings::mutex_unlock(self.0.lock.get())
        };
        #[cfg(nv_rs_dma_host)]
        self.0.lock.unlock();
    }
}

impl Locked<'_> {
    fn slots(&mut self) -> &mut [Slot; SLOTS] {
        // The context mutex serializes access to every slot.
        unsafe { &mut *self.0.slots.get() }
    }

    fn lookup(&mut self, backing: Option<&Backing>) -> Option<&mut Slot> {
        let backing = backing?;
        if backing.token == 0 || backing.reserved != 0 || backing.coherent != 1 {
            return None;
        }
        self.slots().iter_mut().find(|slot| slot.matches(backing))
    }
}

impl Context {
    fn lock(&self) -> Locked<'_> {
        #[cfg(not(nv_rs_dma_host))]
        unsafe {
            bindings::mutex_lock(self.lock.get())
        };
        #[cfg(nv_rs_dma_host)]
        self.lock.lock();
        Locked(self)
    }

    fn removed(&self) -> bool {
        self.pci_abandoned.load(Ordering::Acquire)
            || (!self.pci.is_null() && unsafe { nv_rs_pci_is_removed(self.pci) })
    }
}

#[inline]
fn err(code: u32) -> i32 {
    -(code as i32)
}

unsafe fn destroy(ctx: *mut Context) {
    // Close is serialized against every operation and has emptied the ledger.
    let abandoned = unsafe { (*ctx).pci_abandoned.load(Ordering::Acquire) };
    let lease = Lease {
        device: unsafe { (*ctx).device },
        pci: unsafe { (*ctx).pci },
        acquired: true,
    };
    unsafe {
        #[cfg(not(nv_rs_dma_host))]
        bindings::mutex_destroy((*ctx).lock.get());
        #[cfg(nv_rs_dma_host)]
        ptr::drop_in_place(&raw mut (*ctx).lock);
        if abandoned { core::mem::forget(lease); } else { drop(lease); }
        ptr::drop_in_place(&raw mut (*ctx).retention_slot);
        #[cfg(not(nv_rs_dma_host))]
        let pinned = (*ctx).module_pinned.load(Ordering::Relaxed);
        #[cfg(not(nv_rs_dma_host))]
        bindings::kfree(ctx.cast());
        #[cfg(not(nv_rs_dma_host))]
        if pinned {
            bindings::module_put(&raw mut bindings::__this_module);
        }
        #[cfg(nv_rs_dma_host)]
        std::alloc::dealloc(ctx.cast(), Layout::new::<Context>());
    }
}

/// Acquire a PCI DMA lease and create an empty coherent slot table.
/// # Safety
/// A non-null PCI lease must be live and a non-null output must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nv_rs_dma_context_create(
    pci: *mut c_void,
    bits: u32,
    out: *mut *mut c_void,
) -> i32 {
    if out.is_null() {
        return err(bindings::EINVAL);
    }
    unsafe { out.write(ptr::null_mut()) };
    if pci.is_null() || !unsafe { nv_rs_pci_get(pci) } {
        return err(bindings::ENODEV);
    }
    let mut lease = Lease {
        device: ptr::null_mut(),
        pci,
        acquired: false,
    };
    let result = unsafe { nv_rs_pci_dma_acquire(pci, bits) };
    if result != 0 {
        return result;
    }
    lease.acquired = true;
    lease.device = unsafe { nv_rs_pci_device(pci) }.cast::<bindings::device>();
    let retention_slot = match RetentionSlot::acquire() {
        Ok(slot) => slot,
        Err(error) => return error,
    };
    unsafe { create_context(lease, bits, out, Some(retention_slot)) }
}

/// Create a context owned by a platform device with an already-negotiated mask.
/// The caller must supply a live device reference and a writable output.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nv_rs_dma_context_create_dev(
    dev: *mut bindings::device,
    bits: u32,
    out: *mut *mut c_void,
) -> i32 {
    if out.is_null() {
        return err(bindings::EINVAL);
    }
    unsafe { out.write(ptr::null_mut()) };
    if dev.is_null() {
        return err(bindings::ENODEV);
    }
    let lease = Lease {
        device: unsafe { bindings::get_device(dev) },
        pci: ptr::null_mut(),
        acquired: false,
    };
    unsafe { create_context(lease, bits, out, None) }
}

unsafe fn create_context(
    lease: Lease, bits: u32, out: *mut *mut c_void, retention_slot: Option<RetentionSlot>,
) -> i32 {
    let dev = lease.device;
    let pci = lease.pci;
    if dev.is_null() || bits == 0 || bits > 64 || unsafe { (*dev).dma_mask.is_null() } {
        return err(bindings::EINVAL);
    }
    if !pci.is_null() && unsafe { nv_rs_pci_is_removed(pci) } {
        return err(bindings::ENODEV);
    }
    let mask = u64::MAX >> (64u32.wrapping_sub(bits));
    if unsafe { mask > *(*dev).dma_mask || mask > (*dev).coherent_dma_mask } {
        return err(bindings::ERANGE);
    }
    // The slot table is larger than the kernel stack budget. Allocate zeroed
    // storage directly: null pointers, zero integers, false bools, and the
    // uninitialized Opaque mutex are valid before explicit lock setup.
    #[cfg(not(nv_rs_dma_host))]
    let ctx = Kmalloc::alloc(
        Layout::new::<Context>(),
        GFP_KERNEL | __GFP_ZERO,
        NumaNode::NO_NODE,
    )
    .ok()
    .map_or(ptr::null_mut(), |allocation| {
        allocation.as_ptr().cast::<Context>()
    });
    #[cfg(nv_rs_dma_host)]
    let ctx = unsafe { std::alloc::alloc_zeroed(Layout::new::<Context>()) }.cast::<Context>();
    if ctx.is_null() {
        return err(bindings::ENOMEM);
    }
    unsafe {
        (*ctx).device = dev;
        (*ctx).pci = pci;
        (&raw mut (*ctx).pci_abandoned).write(AtomicBool::new(false));
        (&raw mut (*ctx).retention_slot).write(UnsafeCell::new(retention_slot));
        #[cfg(not(nv_rs_dma_host))]
        (&raw mut (*ctx).module_pinned).write(AtomicBool::new(false));
        (*ctx).mask = mask;
        #[cfg(not(nv_rs_dma_host))]
        bindings::__mutex_init(
            (*ctx).lock.get(),
            c"nv_rs_dma_context_lock".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
        #[cfg(nv_rs_dma_host)]
        (&raw mut (*ctx).lock).write(Lock::new());
        out.write(ctx.cast());
    }
    core::mem::forget(lease);
    0
}

/// Active leases require a verified drain. A removed function may transfer
/// its claim to the unified registry, which retains both BAR0 and DMA pages.
/// # Safety
/// The caller owns the context and serializes teardown against its other APIs.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nv_rs_dma_context_abandon_pci(raw: *mut c_void) -> i32 {
    let Some(ctx) = (unsafe { raw.cast::<Context>().as_ref() }) else {
        return err(bindings::EINVAL);
    };
    let mut locked = ctx.lock();
    if ctx.pci_abandoned.load(Ordering::Acquire) || ctx.pci.is_null() {
        return 0;
    }
    let live = locked.slots().iter().filter(|slot| slot.live()).count() as u32;
    let quiesce = unsafe { nv_rs_pci_quiesce_retained_dma(ctx.pci) };
    if quiesce != 0 && !(cfg!(nv_rs_unified) && unsafe { nv_rs_pci_is_removed(ctx.pci) }) {
        #[cfg(not(nv_rs_dma_host))]
        unsafe { bindings::_dev_warn(ctx.device,
            c"nvidia_rs: quarantined DMA context retaining %u allocations; PCIe DMA quiesce failed, keeping PCI lease; unbind alone did not drain DMA\n".as_ptr().cast(), live) };
        return quiesce;
    }
    // The context owns its retention token until a verified reset.
    #[cfg(not(any(nv_rs_dma_host, nv_rs_unified)))]
    ctx.module_pinned.store(
        unsafe { bindings::try_module_get(&raw mut bindings::__this_module) },
        Ordering::Relaxed,
    );
    ctx.pci_abandoned.store(true, Ordering::Release);
    drop(locked);
    #[cfg(not(nv_rs_dma_host))]
    unsafe { bindings::_dev_warn(ctx.device,
        c"nvidia_rs: quarantined DMA context retaining %u allocations; backing held until verified reset or disconnect\n".as_ptr().cast(), live) };
    let pci = ctx.pci;
    // Drop the DMA mask lease before transferring the still-owned PCI
    // reference. The registry may dispose the owner as soon as retain returns.
    unsafe { nv_rs_pci_dma_release(pci) };
    #[cfg(nv_rs_unified)]
    unsafe {
        let owner = raw.cast::<Context>();
        crate::retained_native::retain(&raw mut (*owner).retained, ctx.device,
            crate::retained_native::Owner::Dma(owner));
    }
    #[cfg(not(nv_rs_unified))]
    unsafe { nv_rs_pci_put(pci) };
    0
}

/// # Safety
/// Called once for a detached, abandoned context after PCI and GSP quiescence.
#[cfg(nv_rs_unified)]
pub(crate) unsafe fn release_retained(raw: *mut Context) {
    unsafe {
        let ctx = &*raw;
        for slot in ctx.lock().slots().iter_mut().filter(|slot| slot.live()) {
            slot.free(ctx.device);
        }
        let pci = ctx.pci;
        destroy(raw);
        nv_rs_pci_put(pci);
    }
}

/// Close an empty context, retaining a busy context for later cleanup.
/// # Safety
/// Caller must serialize close against all other context operations.
#[cfg_attr(not(any(nv_rs_dma_guest, nv_rs_dma_host)), unsafe(no_mangle))]
#[cfg_attr(nv_rs_dma_guest, unsafe(export_name = "nv_rs_dma_context_close_inner"))]
pub unsafe extern "C" fn nv_rs_dma_context_close(ctx: *mut c_void) -> i32 {
    let raw = ctx.cast::<Context>();
    let Some(ctx) = (unsafe { raw.as_ref() }) else {
        return err(bindings::EINVAL);
    };
    if ctx.pci_abandoned.load(Ordering::Acquire) { return err(bindings::ENODEV); }
    if ctx.lock().slots().iter().any(Slot::live) {
        return err(bindings::EBUSY);
    }
    unsafe { destroy(raw) };
    0
}

/// Free all allocations and close. The device must already be DMA-quiesced.
/// # Safety
/// The caller owns and serializes final teardown; non-null freed is writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nv_rs_dma_context_force_close(ctx: *mut c_void, freed: *mut u32) -> i32 {
    #[cfg(nv_rs_dma_guest)]
    {
        unsafe extern "Rust" {
            safe fn vm_gp100_dma_closed(count: u32);
        }
        // SAFETY: the caller holds the context until force-close completes.
        vm_gp100_dma_closed(unsafe { nv_rs_dma_context_live(ctx) });
    }
    let raw = ctx.cast::<Context>();
    let Some(ctx) = (unsafe { raw.as_ref() }) else {
        return err(bindings::EINVAL);
    };
    let mut count = 0u32;
    {
        let mut locked = ctx.lock();
        if ctx.pci_abandoned.load(Ordering::Acquire) { return err(bindings::ENODEV); }
        for slot in locked.slots().iter_mut().filter(|slot| slot.live()) {
            slot.free(ctx.device);
            count = count.wrapping_add(1);
        }
    }
    if !freed.is_null() {
        unsafe { freed.write(count) };
    }
    unsafe { destroy(raw) };
    0
}

/// Count live allocations.
/// # Safety
/// A non-null context must be live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nv_rs_dma_context_live(ctx: *mut c_void) -> u32 {
    unsafe { ctx.cast::<Context>().as_ref() }.map_or(0, |ctx| {
        let mut locked = ctx.lock();
        // At most SLOTS live entries fit in this context.
        locked.slots().iter().fold(0u32, |count, slot| {
            count.wrapping_add(u32::from(slot.live()))
        })
    })
}

/// Warn about an open context without releasing its leases or memory.
/// # Safety
/// A non-null context must be live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nv_rs_dma_context_leaked(ctx: *mut c_void) {
    if let Some(context) = unsafe { ctx.cast::<Context>().as_ref() } {
        if context.pci_abandoned.load(Ordering::Acquire) { return; }
        #[cfg(not(nv_rs_dma_host))]
        unsafe {
            bindings::_dev_warn(context.device,
                c"nvidia_rs: a DMA context was dropped open with %u allocations; its memory and its device reference are kept\n".as_ptr().cast(),
                nv_rs_dma_context_live(ctx))
        };
        #[cfg(nv_rs_dma_host)]
        unsafe {
            host::note_leak(context.device, nv_rs_dma_context_live(ctx))
        };
    }
}

/// A firmware mailbox containing 0xbadXXXXX can look like a failed PRI read.
/// Keep rejected allocations live during retry so the allocator cannot return
/// the same buffer. Each private, page-aligned buffer stores its own link.
fn allocate_coherent(ctx: &Context, bytes: usize) -> Result<(*mut c_void, bindings::dma_addr_t), i32> {
    struct Held {
        next: *mut Held,
        dma: bindings::dma_addr_t,
    }
    if bytes < size_of::<Held>() {
        return Err(err(bindings::EINVAL));
    }
    let mut held = ptr::null_mut::<Held>();
    // A 32-bit DMA aperture can contain at most this many disjoint starts
    // in the 1 MiB window. Bound retries even on a wider host aperture.
    let mut remaining = (1usize << 20).div_ceil(bytes);
    let result = loop {
        let mut dma = 0;
        // SAFETY: The caller holds the live context lock and device reference.
        let cpu = unsafe {
            bindings::dma_alloc_attrs(ctx.device, bytes, &mut dma, bindings::GFP_KERNEL, 0)
        };
        if cpu.is_null() {
            break Err(err(bindings::ENOMEM));
        }
        if (dma as u32) & 0xfff0_0000 != 0xbad0_0000 {
            break Ok((cpu, dma));
        }
        // SAFETY: No GPU has seen this buffer. DMA allocation alignment is
        // at least a page and the size check above covers the link.
        unsafe { cpu.cast::<Held>().write(Held { next: held, dma }) };
        held = cpu.cast();
        if ctx.removed() {
            break Err(err(bindings::ENODEV));
        }
        let Some(left) = remaining.checked_sub(1) else {
            break Err(err(bindings::ENOMEM));
        };
        remaining = left;
    };
    while !held.is_null() {
        // SAFETY: The list contains only owned allocations of this size.
        unsafe {
            let Held { next, dma } = held.read();
            bindings::dma_free_attrs(ctx.device, bytes, held.cast(), dma, 0);
            held = next;
        }
    }
    result
}

/// Allocate and clear coherent backing within the negotiated address mask.
/// # Safety
/// A non-null context must be live and a non-null output writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nv_rs_dma_allocate(
    ctx: *mut c_void,
    bytes: u64,
    alignment: u64,
    out: *mut Backing,
) -> i32 {
    let Some(ctx) = (unsafe { ctx.cast::<Context>().as_ref() }) else {
        return err(bindings::EINVAL);
    };
    if out.is_null()
        || bytes == 0
        || bytes > MAX_BYTES
        || alignment < bindings::PAGE_SIZE as u64
        || alignment > MAX_BYTES
        || !alignment.is_power_of_two()
    {
        return err(bindings::EINVAL);
    }
    let mut locked = ctx.lock();
    if ctx.removed() {
        return err(bindings::ENODEV);
    }
    let Ok(token) = NEXT_TOKEN.try_update(Ordering::Relaxed, Ordering::Relaxed, |old| {
        (old > 0 && old < i64::MAX as u64).then(|| old.wrapping_add(1))
    }) else {
        return err(bindings::ENOSPC);
    };
    let Some(slot) = locked.slots().iter_mut().find(|slot| !slot.live()) else {
        return err(bindings::ENOSPC);
    };
    let allocated = bytes.max(alignment) as usize;
    let (cpu, dma) = match allocate_coherent(ctx, allocated) {
        Ok(pair) => pair,
        Err(status) => return status,
    };
    *slot = Slot {
        token,
        bytes,
        alignment,
        allocated,
        cpu,
        dma,
        mapped: false,
    };
    if ctx.removed() {
        slot.free(ctx.device);
        return err(bindings::ENODEV);
    }
    let address = dma as u64;
    if address & alignment.wrapping_sub(1) != 0
        || address
            .checked_add(bytes.wrapping_sub(1))
            .is_none_or(|last| last > ctx.mask)
    {
        slot.free(ctx.device);
        return err(bindings::ERANGE);
    }
    unsafe {
        #[cfg(nv_rs_unified)]
        crate::mem_ops_native::fill_bytes(cpu.cast(), 0, allocated);
        #[cfg(not(nv_rs_unified))]
        ptr::write_bytes(cpu.cast::<u8>(), 0, allocated);
        out.write(Backing {
            token,
            cpu_token: token,
            bytes,
            alignment,
            coherent: 1,
            reserved: 0,
        });
    }
    0
}

/// Publish the logical mapping for coherent backing.
/// # Safety
/// Any non-null pointers must be live, and the output writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nv_rs_dma_map(
    ctx: *mut c_void,
    backing: *const Backing,
    out: *mut Mapping,
) -> i32 {
    let Some(ctx) = (unsafe { ctx.cast::<Context>().as_ref() }) else {
        return err(bindings::EINVAL);
    };
    if out.is_null() {
        return err(bindings::EINVAL);
    }
    let mut locked = ctx.lock();
    if ctx.removed() {
        return err(bindings::ENODEV);
    }
    let Some(slot) = locked.lookup(unsafe { backing.as_ref() }) else {
        return err(bindings::EINVAL);
    };
    if slot.mapped {
        return err(bindings::EBUSY);
    }
    unsafe { bindings::dma_wmb() };
    slot.mapped = true;
    unsafe {
        out.write(Mapping {
            token: slot.token,
            address: slot.dma as u64,
            bytes: slot.bytes,
        })
    };
    0
}

unsafe fn sync(
    ctx: *mut c_void,
    backing: *const Backing,
    mapping: *const Mapping,
    offset: u64,
    bytes: u64,
    device: bool,
) -> i32 {
    let Some(ctx) = (unsafe { ctx.cast::<Context>().as_ref() }) else {
        return err(bindings::EINVAL);
    };
    let Some(end) = offset.checked_add(bytes).filter(|_| bytes != 0) else {
        return err(bindings::EINVAL);
    };
    let mut locked = ctx.lock();
    let Some(slot) = locked.lookup(unsafe { backing.as_ref() }) else {
        return err(bindings::EINVAL);
    };
    if end > slot.bytes || !slot.mapped_as(unsafe { mapping.as_ref() }) {
        return err(bindings::EINVAL);
    }
    // Coherent memory needs ordering rather than streaming DMA cache sync.
    unsafe {
        if device {
            bindings::dma_wmb()
        } else {
            bindings::dma_rmb()
        }
    }
    0
}

/// Publish writes to the device for a valid mapped range.
/// # Safety
/// Any non-null pointers must be live and the caller must retain backing pins.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nv_rs_dma_sync_device(
    ctx: *mut c_void,
    b: *const Backing,
    m: *const Mapping,
    offset: u64,
    size: u64,
) -> i32 {
    unsafe { sync(ctx, b, m, offset, size, true) }
}

/// Order CPU reads of a valid mapped range.
/// # Safety
/// Any non-null pointers must be live and the caller must retain backing pins.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nv_rs_dma_sync_cpu(
    ctx: *mut c_void,
    b: *const Backing,
    m: *const Mapping,
    offset: u64,
    size: u64,
) -> i32 {
    #[cfg(nv_rs_dma_host)]
    host::sync_cpu();
    unsafe { sync(ctx, b, m, offset, size, false) }
}

/// Retire the logical mapping. The coherent allocation survives until release.
/// # Safety
/// Any non-null pointers must be live and the caller must have drained GPU work.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nv_rs_dma_unmap(
    ctx: *mut c_void,
    b: *const Backing,
    m: *const Mapping,
) -> i32 {
    #[cfg(nv_rs_dma_host)]
    if host::unmap_fails() {
        return err(bindings::EBUSY);
    }
    let Some(ctx) = (unsafe { ctx.cast::<Context>().as_ref() }) else {
        return err(bindings::EINVAL);
    };
    let mut locked = ctx.lock();
    if ctx.pci_abandoned.load(Ordering::Acquire) { return err(bindings::ENODEV); }
    let Some(slot) = locked.lookup(unsafe { b.as_ref() }) else {
        return err(bindings::EINVAL);
    };
    if !slot.mapped_as(unsafe { m.as_ref() }) {
        return err(bindings::EINVAL);
    }
    slot.mapped = false;
    0
}

/// Release a coherent allocation after its logical mapping has retired.
/// # Safety
/// Any non-null pointers must be live and the caller must have removed GPU access.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nv_rs_dma_release(ctx: *mut c_void, b: *const Backing) -> i32 {
    #[cfg(nv_rs_dma_host)]
    host::release();
    let Some(ctx) = (unsafe { ctx.cast::<Context>().as_ref() }) else {
        return err(bindings::EINVAL);
    };
    let mut locked = ctx.lock();
    if ctx.pci_abandoned.load(Ordering::Acquire) { return err(bindings::ENODEV); }
    let Some(slot) = locked.lookup(unsafe { b.as_ref() }) else {
        return err(bindings::EINVAL);
    };
    if slot.mapped {
        return err(bindings::EBUSY);
    }
    slot.free(ctx.device);
    0
}

unsafe fn transfer(
    ctx: *mut c_void,
    b: *const Backing,
    offset: u64,
    buffer: *mut c_void,
    size: u64,
    write: bool,
) -> i32 {
    let Some(ctx) = (unsafe { ctx.cast::<Context>().as_ref() }) else {
        return err(bindings::EINVAL);
    };
    if buffer.is_null() && size != 0 {
        return err(bindings::EINVAL);
    }
    let Some(end) = offset.checked_add(size) else {
        return err(bindings::EINVAL);
    };
    let mut locked = ctx.lock();
    let Some(slot) = locked.lookup(unsafe { b.as_ref() }) else {
        return err(bindings::EINVAL);
    };
    if end > slot.bytes {
        return err(bindings::EINVAL);
    }
    if size != 0 {
        let dma_buffer = unsafe { slot.cpu.cast::<u8>().add(offset as usize) };
        unsafe {
            if write {
                #[cfg(nv_rs_unified)]
                crate::mem_ops_native::copy_bytes(dma_buffer, buffer.cast(), size as usize);
                #[cfg(not(nv_rs_unified))]
                ptr::copy_nonoverlapping(buffer.cast::<u8>(), dma_buffer, size as usize);
                bindings::dma_wmb();
            } else {
                bindings::dma_rmb();
                #[cfg(nv_rs_unified)]
                crate::mem_ops_native::copy_bytes(buffer.cast(), dma_buffer, size as usize);
                #[cfg(not(nv_rs_unified))]
                ptr::copy_nonoverlapping(dma_buffer, buffer.cast::<u8>(), size as usize);
            }
        }
    }
    0
}

/// Read coherent backing into a nonoverlapping kernel destination.
/// # Safety
/// Any non-null pointers must be live, and destination writable for size bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nv_rs_dma_read(
    ctx: *mut c_void,
    b: *const Backing,
    offset: u64,
    destination: *mut c_void,
    size: u64,
) -> i32 {
    unsafe { transfer(ctx, b, offset, destination, size, false) }
}

/// Write coherent backing from nonoverlapping kernel memory.
/// # Safety
/// Any non-null pointers must be live, and source readable for size bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nv_rs_dma_write(
    ctx: *mut c_void,
    b: *const Backing,
    offset: u64,
    source: *const c_void,
    size: u64,
) -> i32 {
    unsafe { transfer(ctx, b, offset, source.cast_mut(), size, true) }
}

unsafe fn shared_word(
    ctx: *mut c_void,
    b: *const Backing,
    m: *const Mapping,
    offset: u64,
    word: *mut u32,
    write: bool,
) -> i32 {
    let Some(ctx) = (unsafe { ctx.cast::<Context>().as_ref() }) else {
        return err(bindings::EINVAL);
    };
    if word.is_null() || offset & 3 != 0 {
        return err(bindings::EINVAL);
    }
    let Some(end) = offset.checked_add(4) else {
        return err(bindings::EINVAL);
    };
    let mut locked = ctx.lock();
    if ctx.removed() {
        return err(bindings::ENODEV);
    }
    let Some(slot) = locked.lookup(unsafe { b.as_ref() }) else {
        return err(bindings::EINVAL);
    };
    if end > slot.bytes || !slot.mapped_as(unsafe { m.as_ref() }) {
        return err(bindings::EINVAL);
    }
    let address = unsafe { slot.cpu.cast::<u8>().add(offset as usize).cast::<u32>() };
    // The owner orders ring polling via sync at the protocol boundaries.
    unsafe {
        if write {
            address.write_volatile(word.read())
        } else {
            word.write(address.read_volatile())
        }
    }
    0
}

/// Read an aligned device-shared word without an implicit DMA barrier.
/// # Safety
/// Pointers must be live when non-null. Output is writable and CPU/GPU access
/// must obey the device protocol.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nv_rs_dma_read_word(
    ctx: *mut c_void,
    b: *const Backing,
    m: *const Mapping,
    offset: u64,
    value: *mut u32,
) -> i32 {
    unsafe { shared_word(ctx, b, m, offset, value, false) }
}

/// Write an aligned device-shared word without an implicit DMA barrier.
/// # Safety
/// Pointers must be live when non-null and CPU/GPU access must obey the protocol.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nv_rs_dma_write_word(
    ctx: *mut c_void,
    b: *const Backing,
    m: *const Mapping,
    offset: u64,
    mut value: u32,
) -> i32 {
    unsafe { shared_word(ctx, b, m, offset, &mut value, true) }
}

/// Borrow a mapped kernel address until unmap or release.
/// # Safety
/// Non-null pointers must be live and outputs writable. Caller serializes use
/// of the returned pointer against unmap and release.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nv_rs_dma_cpu_ptr(
    ctx: *mut c_void,
    b: *const Backing,
    m: *const Mapping,
    cpu: *mut *mut c_void,
    bytes: *mut u64,
) -> i32 {
    let Some(ctx) = (unsafe { ctx.cast::<Context>().as_ref() }) else {
        return err(bindings::EINVAL);
    };
    if cpu.is_null() || bytes.is_null() {
        return err(bindings::EINVAL);
    }
    unsafe {
        cpu.write(ptr::null_mut());
        bytes.write(0)
    };
    let mut locked = ctx.lock();
    if ctx.removed() {
        return err(bindings::ENODEV);
    }
    let Some(slot) = locked.lookup(unsafe { b.as_ref() }) else {
        return err(bindings::EINVAL);
    };
    if !slot.mapped_as(unsafe { m.as_ref() }) {
        return err(bindings::EINVAL);
    }
    unsafe {
        cpu.write(slot.cpu);
        bytes.write(slot.bytes)
    };
    0
}

/// Publish coherent system memory with a full CPU barrier.
/// # Safety
/// Non-null pointers must be live and backing retained.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nv_rs_dma_flush_sysmem(ctx: *mut c_void, b: *const Backing) -> i32 {
    let Some(ctx) = (unsafe { ctx.cast::<Context>().as_ref() }) else {
        return err(bindings::EINVAL);
    };
    let mut locked = ctx.lock();
    let Some(slot) = locked.lookup(unsafe { b.as_ref() }) else {
        return err(bindings::EINVAL);
    };
    if !slot.mapped {
        return err(bindings::EINVAL);
    }
    unsafe { bindings::mb() };
    0
}

// Direct same-crate calls to native Rust modules.
#[cfg(nv_rs_unified)]
use crate::pci_adapter_native::nv_rs_pci_dma_release;
#[cfg(nv_rs_unified)]
use crate::pci_adapter_native::nv_rs_pci_get;
#[cfg(nv_rs_unified)]
use crate::pci_adapter_native::nv_rs_pci_is_removed;

// Direct same-crate calls to native Rust modules.
#[cfg(nv_rs_unified)]
use crate::pci_adapter_native::nv_rs_pci_device;
#[cfg(nv_rs_unified)]
use crate::pci_adapter_native::nv_rs_pci_dma_acquire;
#[cfg(nv_rs_unified)]
use crate::pci_adapter_native::nv_rs_pci_put;
#[cfg(nv_rs_unified)]
use crate::pci_adapter_native::nv_rs_pci_quiesce_retained_dma;

// Standalone FFI declarations for individually compiled oracle and guest modules.
#[cfg(not(nv_rs_unified))]
unsafe extern "C" {
    fn nv_rs_pci_dma_release(pci: *mut c_void);
    fn nv_rs_pci_get(pci: *mut c_void) -> bool;
    fn nv_rs_pci_is_removed(pci: *mut c_void) -> bool;
    fn nv_rs_pci_device(pci: *mut c_void) -> *mut c_void;
    fn nv_rs_pci_dma_acquire(pci: *mut c_void, bits: u32) -> i32;
    fn nv_rs_pci_put(pci: *mut c_void);
    fn nv_rs_pci_quiesce_retained_dma(pci: *mut c_void) -> i32;
}
