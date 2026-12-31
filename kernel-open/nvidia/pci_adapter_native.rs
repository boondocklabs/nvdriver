// SPDX-License-Identifier: MIT

//! PCI lease ownership and configuration access on x86-64.

use core::{
    cell::UnsafeCell,
    ffi::c_void,
    mem::size_of,
    ptr,
    sync::atomic::{AtomicBool, AtomicI32, AtomicPtr, AtomicU32, Ordering},
};
#[cfg(CONFIG_PM)]
use core::mem::offset_of;
#[cfg(nv_rs_pci_host)]
use core::ffi::c_ulong;
#[cfg(not(nv_rs_pci_host))]
use kernel::{bindings, ffi::c_ulong, static_lock_class, types::Opaque};

#[cfg(nv_rs_pci_host)]
use crate::host::{Opaque, bindings};

#[cfg(nv_rs_pci_host)]
macro_rules! static_lock_class {
    () => {
        core::ptr::NonNull::<u8>::dangling()
    };
}

#[cfg(all(test, nv_rs_pci_host))]
#[path = "../../tests/pci-mock/lifetime.rs"]
mod lifetime;

#[path = "pci_bar_native.rs"]
pub(crate) mod bars;
use bars::{Mapping, Windows};

#[path = "pci_rebar_native.rs"]
mod rebar;
#[cfg(all(nv_rs_unified, not(nv_rs_pci_edu)))]
pub(crate) use rebar::resize_enabled;

#[cfg(any(nv_rs_unified, nv_rs_pci_host))]
#[path = "pci_ordering.rs"]
pub(crate) mod ordering;

#[cfg(nv_rs_unified)]
pub(crate) unsafe fn relaxed_ordering(raw: *mut c_void) -> bool {
    unsafe { lease(raw) }.is_ok_and(|pci| pci.ordering.active)
}

#[cfg(nv_rs_pci_edu)]
mod edu_pci_config;

const EINVAL: i32 = -(bindings::EINVAL as i32);
const ENODEV: i32 = -(bindings::ENODEV as i32);
const EBUSY: i32 = -(bindings::EBUSY as i32);
const ENXIO: i32 = -(bindings::ENXIO as i32);
const EIO: i32 = -(bindings::EIO as i32);
const EACCES: i32 = -(bindings::EACCES as i32);
type Status<T = ()> = Result<T, i32>;

#[cfg(nv_rs_unified)]
#[path = "rtd3.rs"]
pub(crate) mod rtd3;

pub(crate) struct Lease {
    #[cfg(nv_rs_unified)]
    ordering: ordering::State,
    pdev: *mut bindings::pci_dev,
    // The BAR0 mapping is immutable once the PCI lease is published.
    bar0: Mapping,
    access: Opaque<bindings::mutex>,
    // Independent of BAR access. HMM callbacks do not own the RM node lock.
    invalidate: Opaque<bindings::mutex>,
    #[cfg(nv_rs_unified)]
    irq_admission: Opaque<bindings::mutex>,
    #[cfg(nv_rs_unified)]
    irq_unbinding: AtomicBool,
    timer_irq: Opaque<bindings::raw_spinlock_t>,
    fifo_irq: Opaque<bindings::raw_spinlock_t>,
    disp_irq: Opaque<bindings::raw_spinlock_t>,
    context_irq: Opaque<bindings::raw_spinlock_t>,
    pmu_mutex_irq: Opaque<bindings::raw_spinlock_t>,
    pmu_dmem_irq: Opaque<bindings::raw_spinlock_t>,
    refs: Opaque<bindings::refcount_t>,
    removed: AtomicBool,
    suspend_dma_revoked: AtomicBool,
    aer_recovering: AtomicBool,
    #[cfg(nv_rs_unified)]
    aer_publish: Opaque<bindings::raw_spinlock_t>,
    retained: AtomicBool,
    module_pinned: AtomicBool,
    drained: AtomicBool,
    retained_next: UnsafeCell<*mut Lease>,
    pm_resume_task: AtomicPtr<c_void>,
    pm_resume_rt_task: AtomicPtr<c_void>,
    #[cfg(CONFIG_PM)]
    pm_err_work: Opaque<bindings::work_struct>,
    #[cfg(CONFIG_PM)]
    pm_err_lock: Opaque<bindings::mutex>,
    #[cfg(CONFIG_PM)]
    pm_err_stopping: AtomicBool,
    #[cfg(CONFIG_PM)]
    pm_err_seq: AtomicU32,
    #[cfg(CONFIG_PM)]
    pm_err_done_seq: AtomicU32,
    #[cfg(CONFIG_PM)]
    pm_err_can_retry: UnsafeCell<Option<unsafe extern "C" fn(*mut bindings::pci_dev) -> bool>>,
    state: UnsafeCell<State>,
}

static mut RETAINED_LOCK: Opaque<bindings::mutex> = Opaque::uninit();
static mut RETAINED: *mut Lease = ptr::null_mut();

#[unsafe(no_mangle)]
pub(crate) extern "C" fn nv_rs_pci_init_retained() {
    unsafe {
        bindings::__mutex_init(
            Opaque::cast_into(&raw const RETAINED_LOCK),
            c"nv_rs_pci_retained".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
    }
}

struct RetainedGuard;

impl RetainedGuard {
    fn lock() -> Self {
        unsafe { bindings::mutex_lock(Opaque::cast_into(&raw const RETAINED_LOCK)) };
        Self
    }
}

impl Drop for RetainedGuard {
    fn drop(&mut self) {
        unsafe { bindings::mutex_unlock(Opaque::cast_into(&raw const RETAINED_LOCK)) };
    }
}

fn remove_retained(pci: &Lease) {
    let _guard = RetainedGuard::lock();
    let mut link = &raw mut RETAINED;
    unsafe {
        while !(*link).is_null() {
            let entry = *link;
            if ptr::eq(entry, pci) {
                *link = *pci.retained_next.get();
                break;
            }
            link = (*entry).retained_next.get();
        }
    }
}

// Called under the device lock before changing BARs or enabling the function.
fn recover_retained(pdev: *mut bindings::pci_dev) -> Status {
    const EAGAIN: i32 = -(bindings::EAGAIN as i32);
    let old = {
        let _guard = RetainedGuard::lock();
        unsafe {
            let mut old = RETAINED;
            while !old.is_null() && (*old).pdev != pdev {
                old = *(*old).retained_next.get();
            }
            if old.is_null() { return Ok(()); }
            if !nv_rs_pci_get(old.cast()) { return Err(EAGAIN); }
            old
        }
    };
    let result = {
        let pci = unsafe { &*old };
        let _locked = pci.lock();
        if pci.removed.load(Ordering::Relaxed) { drain_retained_locked(pci) } else { Err(EBUSY) }
    };
    unsafe { nv_rs_pci_put(old.cast()) };
    result.and(Err(EAGAIN))
}

struct State {
    windows: Windows,
    dma_bits: u32,
    dma_users: u32,
    dma_widen_warned: bool,
    suspend_dma_gen: u64,
}

struct Locked<'a>(&'a Lease);

impl Locked<'_> {
    fn state(&mut self) -> &mut State {
        unsafe { &mut *self.0.state.get() }
    }

    fn alive(&self) -> Status {
        if self.0.removed() {
            Err(ENODEV)
        } else {
            Ok(())
        }
    }
}

impl Drop for Locked<'_> {
    fn drop(&mut self) {
        unsafe { bindings::mutex_unlock(self.0.access.get()) };
    }
}

/// Serialize a complete register transaction, including both waits. Never
/// acquire RM or UVM inside the transaction.
///
/// # Safety
/// The caller pins the PCI lease for this call and can sleep.
pub(crate) unsafe fn with_mmu_invalidate<T>(raw: *mut c_void, issue: impl FnOnce() -> T) -> T {
    struct Guard<'a>(&'a Lease);
    impl Drop for Guard<'_> {
        fn drop(&mut self) {
            // SAFETY: Constructed immediately after acquiring this mutex.
            unsafe { bindings::mutex_unlock(self.0.invalidate.get()) };
        }
    }
    // SAFETY: The device lease outlives this transaction.
    let pci = unsafe { &*raw.cast::<Lease>() };
    unsafe { bindings::mutex_lock(pci.invalidate.get()) };
    let _guard = Guard(pci);
    issue()
}

impl Lease {
    fn dev(&self) -> *mut bindings::device {
        unsafe { &raw mut (*self.pdev).dev }
    }

    fn removed(&self) -> bool {
        self.removed.load(Ordering::Relaxed) || disconnected(self.pdev)
    }

    #[cfg(nv_rs_unified)]
    fn with_aer_lock<T>(&self, action: impl FnOnce() -> T) -> T {
        // SAFETY: this lease pins the initialized lock. Callers cannot sleep.
        let flags = unsafe { bindings::_raw_spin_lock_irqsave(self.aer_publish.get()) };
        let value = action();
        // SAFETY: release the same lock with this invocation's IRQ flags.
        unsafe { bindings::_raw_spin_unlock_irqrestore(self.aer_publish.get(), flags) };
        value
    }

    fn lock(&self) -> Locked<'_> {
        unsafe { bindings::mutex_lock(self.access.get()) };
        Locked(self)
    }
}

// The PCI remove callback closes admission before draining runtime operations.
// This mutex is separate from MMIO access and is never taken by an IRQ handler.
#[cfg(nv_rs_unified)]
struct IrqAdmission<'a>(&'a Lease);

#[cfg(nv_rs_unified)]
impl<'a> IrqAdmission<'a> {
    fn lock(pci: &'a Lease) -> Self {
        unsafe { bindings::mutex_lock(pci.irq_admission.get()) };
        Self(pci)
    }
}

#[cfg(nv_rs_unified)]
impl Drop for IrqAdmission<'_> {
    fn drop(&mut self) {
        unsafe { bindings::mutex_unlock(self.0.irq_admission.get()) };
    }
}

#[cfg(nv_rs_unified)]
pub(crate) unsafe fn stop_irq_admission(raw: *mut c_void) {
    if let Ok(pci) = unsafe { lease(raw) } {
        let _gate = IrqAdmission::lock(pci);
        pci.irq_unbinding.store(true, Ordering::Relaxed);
    }
}

#[cfg(nv_rs_unified)]
pub(crate) unsafe fn with_bound_irq_device<T>(
    raw: *mut c_void,
    operation: impl FnOnce(&kernel::pci::Device<kernel::device::Bound>) -> Status<T>,
) -> Status<T> {
    let pci = unsafe { lease(raw) }?;
    let _gate = IrqAdmission::lock(pci);
    if pci.irq_unbinding.load(Ordering::Relaxed) || pci.removed() {
        return Err(ENODEV);
    }
    // Probe validated the driver and holds a PCI reference. Removal cannot
    // finish, or enter device-managed cleanup, until admission is closed.
    let dev = unsafe { kernel::device::Device::<kernel::device::Bound>::from_raw(pci.dev()) };
    let dev = <&kernel::pci::Device<kernel::device::Bound>>::try_from(dev)
        .map_err(|error| error.to_errno())?;
    operation(dev)
}

/// Direct IRQ-side access to the PCI lease's live removal and error state.
/// The caller retaining the PCI lease also keeps both pointees alive.
#[cfg(nv_rs_unified)]
pub(crate) struct IrqPresence {
    removed: *const AtomicBool,
    pdev: *mut bindings::pci_dev,
}

#[cfg(nv_rs_unified)]
impl IrqPresence {
    #[inline]
    pub(crate) fn removed(&self) -> bool {
        (unsafe { (*self.removed).load(Ordering::Relaxed) }) || disconnected(self.pdev)
    }
}

#[cfg(nv_rs_unified)]
pub(crate) unsafe fn irq_presence(raw: *mut c_void) -> IrqPresence {
    // The IRQ owner has successfully taken a reference on this lease.
    let pci = unsafe { &*raw.cast::<Lease>() };
    IrqPresence {
        removed: &raw const pci.removed,
        pdev: pci.pdev,
    }
}

pub(crate) fn disconnected(dev: *mut bindings::pci_dev) -> bool {
    let state = unsafe { ptr::read_volatile(&raw const (*dev).error_state) };
    state == bindings::pci_channel_io_perm_failure
}

unsafe fn lease<'a>(raw: *mut c_void) -> Status<&'a Lease> {
    unsafe { raw.cast::<Lease>().as_ref() }.ok_or(EINVAL)
}

fn status(rc: i32) -> Status {
    if rc == 0 {
        Ok(())
    } else {
        Err(rc)
    }
}

fn errno(result: Status) -> i32 {
    result.err().unwrap_or(0)
}

pub(crate) use rebar::GpuBar;

fn resource(dev: *mut bindings::pci_dev, bar: usize) -> *mut bindings::resource {
    // Callers use only constant BAR resource indices 0, 1 and 3.
    unsafe {
        (&raw mut (*dev).resource)
            .cast::<bindings::resource>()
            .add(bar)
    }
}

fn resource_start(dev: *mut bindings::pci_dev, bar: usize) -> u64 {
    unsafe { (*resource(dev, bar)).start }
}

fn resource_flags(dev: *mut bindings::pci_dev, bar: usize) -> c_ulong {
    unsafe { (*resource(dev, bar)).flags }
}

fn resource_len(dev: *mut bindings::pci_dev, bar: usize) -> u64 {
    let entry = resource(dev, bar);
    let end = unsafe { (*entry).end };
    if end == 0 {
        return 0;
    }
    end.wrapping_sub(unsafe { (*entry).start }).wrapping_add(1)
}

fn memory_bar(dev: *mut bindings::pci_dev, bar: usize) -> bool {
    resource_flags(dev, bar) & bindings::IORESOURCE_MEM as c_ulong != 0
        && resource_start(dev, bar) != 0
}

// The x86 raw spinlock's unlocked word is zero. Debug kernels also need the
// same spinlock magic and lock class that raw_spin_lock_init() installs.
#[cfg(CONFIG_DEBUG_SPINLOCK)]
unsafe fn init_raw_lock(
    lock: *mut bindings::raw_spinlock_t,
    name: *const kernel::ffi::c_char,
    key: *mut bindings::lock_class_key,
) {
    unsafe extern "C" {
        fn __raw_spin_lock_init(
            lock: *mut c_void,
            name: *const kernel::ffi::c_char,
            key: *mut c_void,
            inner: i16,
        );
    }
    unsafe {
        __raw_spin_lock_init(
            lock.cast(),
            name,
            key.cast(),
            bindings::lockdep_wait_type_LD_WAIT_SPIN as i16,
        );
    }
}

struct Opening {
    ptr: *mut Lease,
    enabled: bool,
    claimed: bool,
}

impl Drop for Opening {
    fn drop(&mut self) {
        unsafe {
            let pci = &*self.ptr;
            if !pci.bar0.base.is_null() {
                bindings::pci_iounmap(pci.pdev, pci.bar0.base);
            }
            if self.claimed {
                bindings::pci_release_region(pci.pdev, 0);
            }
            if self.enabled {
                bindings::pci_disable_device(pci.pdev);
            }
            bindings::pci_dev_put(pci.pdev);
            bindings::kfree(self.ptr.cast());
        }
    }
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_pci_open(pdev: *mut c_void, out: *mut *mut c_void) -> i32 {
    errno((|| {
        if out.is_null() {
            return Err(EINVAL);
        }
        unsafe { out.write(ptr::null_mut()) };
        let pdev = pdev.cast::<bindings::pci_dev>();
        if pdev.is_null() {
            return Err(-(bindings::EPERM as i32));
        }
        let driver = unsafe { (*pdev).driver };
        if driver.is_null()
            || unsafe { bindings::strcmp((*driver).name, c"nvidia_rs".as_ptr().cast()) } != 0
        {
            return Err(-(bindings::EPERM as i32));
        }

        let (vendor, device, class) = unsafe { ((*pdev).vendor, (*pdev).device, (*pdev).class) };
        if cfg!(nv_rs_pci_edu) {
            if vendor != 0x1234 || device != 0x11e8 {
                return Err(ENODEV);
            }
        } else if vendor != 0x10de
            || class >> 16 != bindings::PCI_BASE_CLASS_DISPLAY
            || !matches!((class >> 8) & 0xff, 0 | 2)
        {
            return Err(ENODEV);
        }
        if !memory_bar(pdev, 0) || resource_len(pdev, 0) < 0xa04 {
            return Err(ENXIO);
        }
        if !cfg!(nv_rs_pci_edu) {
            recover_retained(pdev)?;
        }
        #[cfg(not(nv_rs_pci_edu))]
        rebar::resize_bar1(pdev)?;

        // Locks are initialized in place. All other fields accept their
        // zeroed representations until set or published below.
        let raw = unsafe {
            bindings::__kmalloc_noprof(
                size_of::<Lease>(),
                bindings::GFP_KERNEL | bindings::__GFP_ZERO,
            )
        }
        .cast::<Lease>();
        if raw.is_null() {
            return Err(-(bindings::ENOMEM as i32));
        }
        unsafe { (*raw).pdev = bindings::pci_dev_get(pdev) };
        let mut opening = Opening {
            ptr: raw,
            enabled: false,
            claimed: false,
        };
        status(unsafe { bindings::pci_enable_device_mem(pdev) })?;
        opening.enabled = true;
        status(unsafe { bindings::pci_request_region(pdev, 0, c"nvidia_rs".as_ptr().cast()) })?;
        opening.claimed = true;

        let bar0 = unsafe { bindings::pci_iomap(pdev, 0, 0) };
        if bar0.is_null() {
            return Err(-(bindings::ENOMEM as i32));
        }
        unsafe {
            (*raw).bar0 = Mapping {
                base: bar0,
                len: resource_len(pdev, 0),
            }
        };
        let pci = unsafe { &*raw };
        status(unsafe { bindings::dma_set_mask_and_coherent(pci.dev(), dma_mask(32)) })?;
        unsafe {
            (*pci.state.get()).dma_bits = 32;
            bindings::dma_set_max_seg_size(pci.dev(), u32::MAX);
            bindings::__mutex_init(
                pci.invalidate.get(),
                c"nv_rs_pci_mmu_invalidate".as_ptr().cast(),
                static_lock_class!().as_ptr(),
            );
            bindings::__mutex_init(
                pci.access.get(),
                c"nv_rs_pci_access".as_ptr().cast(),
                static_lock_class!().as_ptr(),
            );
            #[cfg(nv_rs_unified)]
            bindings::__mutex_init(
                pci.irq_admission.get(),
                c"nv_rs_pci_irq_admission".as_ptr().cast(),
                static_lock_class!().as_ptr(),
            );
            #[cfg(CONFIG_PM)]
            {
                bindings::__mutex_init(pci.pm_err_lock.get(), c"nv_rs_pci_pm_err".as_ptr().cast(), static_lock_class!().as_ptr());
                bindings::init_work_with_key(pci.pm_err_work.get(), Some(pm_err_worker), false,
                    c"nv_rs_pci_pm_err_work".as_ptr().cast(), static_lock_class!().as_ptr());
            }
            #[cfg(CONFIG_DEBUG_SPINLOCK)]
            {
                #[cfg(nv_rs_unified)]
                init_raw_lock(
                    pci.aer_publish.get(),
                    c"nv_rs_pci_aer_publish".as_ptr().cast(),
                    static_lock_class!().as_ptr(),
                );
                init_raw_lock(
                    pci.timer_irq.get(),
                    c"nv_rs_pci_timer_irq".as_ptr().cast(),
                    static_lock_class!().as_ptr(),
                );
                init_raw_lock(
                    pci.disp_irq.get(),
                    c"nv_rs_pci_disp_irq".as_ptr().cast(),
                    static_lock_class!().as_ptr(),
                );
                init_raw_lock(
                    pci.fifo_irq.get(),
                    c"nv_rs_pci_fifo_irq".as_ptr().cast(),
                    static_lock_class!().as_ptr(),
                );
                init_raw_lock(
                    pci.context_irq.get(),
                    c"nv_rs_pci_context_irq".as_ptr().cast(),
                    static_lock_class!().as_ptr(),
                );
                init_raw_lock(
                    pci.pmu_mutex_irq.get(),
                    c"nv_rs_pci_pmu_mutex_irq".as_ptr().cast(),
                    static_lock_class!().as_ptr(),
                );
                init_raw_lock(
                    pci.pmu_dmem_irq.get(),
                    c"nv_rs_pci_pmu_dmem_irq".as_ptr().cast(),
                    static_lock_class!().as_ptr(),
                );
            }
            bindings::refcount_set(pci.refs.get(), 1);
            #[cfg(nv_rs_unified)]
            { (*raw).ordering = ordering::open(pdev); }
            out.write(raw.cast());
        }
        core::mem::forget(opening);
        Ok(())
    })())
}

/// Process-context owner for a device-private pagemap. The map drains
/// Linux page callbacks before this reference can run PCI teardown.
#[cfg(nv_rs_unified)]
pub(crate) struct PageMapLease(core::ptr::NonNull<Lease>);

#[cfg(nv_rs_unified)]
impl PageMapLease {
    /// # Safety
    /// The live GPU record must hold the original reference through acquisition.
    pub(crate) unsafe fn acquire(raw: *mut c_void) -> Option<Self> {
        let lease = core::ptr::NonNull::new(raw.cast::<Lease>())?;
        // SAFETY: The caller pins the original lease during the increment.
        unsafe { lease_get(raw) }.then(|| Self(lease))
    }

    pub(crate) fn identity(&self) -> *mut c_void {
        self.0.as_ptr().cast()
    }

    pub(crate) fn device(&self) -> *mut bindings::device {
        // SAFETY: This reference keeps the PCI device alive.
        unsafe { self.0.as_ref() }.dev()
    }
}

#[cfg(nv_rs_unified)]
impl Drop for PageMapLease {
    fn drop(&mut self) {
        // SAFETY: Release exactly the reference acquired above.
        unsafe { lease_put(self.identity()) };
    }
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_pci_get(raw: *mut c_void) -> bool {
    unsafe { lease_get(raw) }
}

/// # Safety
/// A non-null lease must remain valid throughout the refcount acquisition.
pub(crate) unsafe fn lease_get(raw: *mut c_void) -> bool {
    let Ok(pci) = (unsafe { lease(raw) }) else {
        return false;
    };
    let refs = pci.refs.get();
    let counter = unsafe { AtomicI32::from_ptr(&raw mut (*refs).refs.counter) };
    // Mirror refcount_inc_not_zero(), including its overflow saturation.
    let old = counter.try_update(Ordering::Relaxed, Ordering::Relaxed, |old| {
        (old != 0).then(|| old.wrapping_add(1))
    });
    if old.is_ok_and(|old| old < 0 || old == i32::MAX) {
        unsafe {
            bindings::refcount_warn_saturate(
                refs,
                bindings::refcount_saturation_type_REFCOUNT_ADD_NOT_ZERO_OVF,
            );
        }
    }
    old.is_ok()
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_pci_put(raw: *mut c_void) {
    unsafe { lease_put(raw) }
}

/// # Safety
/// The caller transfers one retained PCI reference, or passes null.
pub(crate) unsafe fn lease_put(raw: *mut c_void) {
    let Ok(pci) = (unsafe { lease(raw) }) else {
        return;
    };
    if unsafe { bindings::refcount_dec_and_test(pci.refs.get()) } {
        #[cfg(CONFIG_PM)]
        stop_pm_err_work(pci);
        let retained = pci.retained.load(Ordering::Relaxed);
        let pinned = pci.module_pinned.load(Ordering::Relaxed);
        unsafe {
            if !pci.drained.load(Ordering::Acquire) && !disconnected(pci.pdev) && !retained {
                bindings::pci_clear_master(pci.pdev);
            }
            #[cfg(nv_rs_unified)]
            ordering::release(pci.pdev, &pci.ordering);
            bars::release_all(pci);
            bindings::pci_iounmap(pci.pdev, pci.bar0.base);
            bindings::pci_release_region(pci.pdev, 0);
            #[cfg(not(nv_rs_pci_host))]
            let enabled = AtomicI32::from_ptr(&raw mut (*pci.pdev).enable_cnt.counter).load(Ordering::Acquire) > 0;
            #[cfg(nv_rs_pci_host)]
            let enabled = (*pci.pdev).enables > 0;
            if enabled { bindings::pci_disable_device(pci.pdev); }
            if retained {
                remove_retained(pci);
            }
            bindings::pci_dev_put(pci.pdev);
            bindings::mutex_destroy(pci.invalidate.get());
            bindings::mutex_destroy(pci.access.get());
            #[cfg(nv_rs_unified)]
            bindings::mutex_destroy(pci.irq_admission.get());
            #[cfg(CONFIG_PM)]
            bindings::mutex_destroy(pci.pm_err_lock.get());
            bindings::kfree(raw);
            if pinned {
                bindings::module_put(&raw mut bindings::__this_module);
            }
        }
    }
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_pci_device(raw: *mut c_void) -> *mut c_void {
    unsafe { lease(raw) }.map_or(ptr::null_mut(), |pci| pci.dev().cast())
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_pci_pdev(raw: *mut c_void) -> *mut c_void {
    unsafe { lease(raw) }.map_or(ptr::null_mut(), |pci| pci.pdev.cast())
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_pci_is_removed(raw: *mut c_void) -> bool {
    unsafe { lease(raw) }.map_or(true, Lease::removed)
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_pci_is_suspended(raw: *mut c_void) -> bool {
    unsafe { sampling_suspended(raw) }
}

pub(crate) unsafe fn sampling_suspended(raw: *mut c_void) -> bool {
    let Ok(pci) = (unsafe { lease(raw) }) else { return true };
    if pci.removed() || unsafe { ptr::read_volatile(&raw const (*pci.pdev).current_state) } != 0 { return true; }
    #[cfg(nv_rs_pci_host)]
    { unsafe { (*pci.pdev).enables == 0 } }
    #[cfg(not(nv_rs_pci_host))]
    { unsafe { AtomicI32::from_ptr(&raw mut (*pci.pdev).enable_cnt.counter).load(Ordering::Acquire) == 0 } }
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_pci_mark_removed(raw: *mut c_void) {
    #[cfg(nv_rs_unified)]
    unsafe { stop_irq_admission(raw) };
    if let Ok(pci) = unsafe { lease(raw) } {
        {
            let _locked = pci.lock();
            pci.removed.store(true, Ordering::Release);
            if pci.retained.load(Ordering::Acquire) {
                let _ = drain_retained_locked(pci);
            }
        }
        #[cfg(CONFIG_PM)]
        stop_pm_err_work(pci);
    }
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_pci_advance_suspend_dma_gen(raw: *mut c_void) {
    if let Ok(pci) = unsafe { lease(raw) } {
        let mut locked = pci.lock();
        let state = locked.state();
        state.suspend_dma_gen = state.suspend_dma_gen.wrapping_add(1);
    }
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_pci_revoke_bus_master_for_suspend(raw: *mut c_void) {
    if let Ok(pci) = unsafe { lease(raw) } {
        let mut locked = pci.lock();
        let state = locked.state();
        state.suspend_dma_gen = state.suspend_dma_gen.wrapping_add(1);
        pci.suspend_dma_revoked.store(true, Ordering::Release);
        if !pci.removed.load(Ordering::Relaxed) {
            unsafe { bindings::pci_clear_master(pci.pdev) };
        }
    }
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_pci_clear_suspend_dma_revoked(raw: *mut c_void) -> bool {
    let Ok(pci) = (unsafe { lease(raw) }) else { return false };
    let mut locked = pci.lock();
    let was_revoked = pci.suspend_dma_revoked.load(Ordering::Relaxed);
    let state = locked.state();
    state.suspend_dma_gen = state.suspend_dma_gen.wrapping_add(1);
    pci.suspend_dma_revoked.store(false, Ordering::Release);
    was_revoked
}

/// Whether the device can no longer answer a queued GSP request.
///
/// # Safety
/// The caller retains the PCI lease through both checks.
#[cfg(nv_rs_unified)]
pub(crate) unsafe fn dma_unavailable(raw: *mut c_void) -> bool {
    // SAFETY: The caller retains the lease. Neither check waits for the
    // device access mutex or accesses the card's register windows.
    unsafe { lease(raw) }.map_or(true, |pci| {
        pci.removed() || pci.suspend_dma_revoked.load(Ordering::Acquire)
    })
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_pci_is_suspend_dma_revoked(raw: *mut c_void) -> bool {
    unsafe { lease(raw) }.is_ok_and(|pci| pci.suspend_dma_revoked.load(Ordering::Acquire))
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_pci_suspend_dma_gen(raw: *mut c_void) -> u64 {
    let Ok(pci) = (unsafe { lease(raw) }) else { return 0 };
    let mut locked = pci.lock();
    locked.state().suspend_dma_gen
}

pub(crate) unsafe fn store_for_suspend_generation(
    raw: *mut c_void,
    dst: &AtomicU32,
    value: u32,
    generation: u64,
) -> Result<(), i32> {
    let pci = unsafe { lease(raw) }?;
    let mut locked = pci.lock();
    locked.alive()?;
    if pci.suspend_dma_revoked.load(Ordering::Relaxed) {
        return Err(EIO);
    }
    if locked.state().suspend_dma_gen != generation {
        return Err(-116);
    }
    dst.store(value, Ordering::Release);
    Ok(())
}

#[cfg(not(nv_rs_unified))]
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_pci_store_u32_release_for_gen(
    raw: *mut c_void,
    dst: *mut u32,
    value: u32,
    generation: u64,
) -> i32 {
    if dst.is_null() {
        return EINVAL;
    }
    errno(unsafe {
        store_for_suspend_generation(raw, AtomicU32::from_ptr(dst), value, generation)
    })
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_pci_store_u32_release_unless_suspend_revoked(
    raw: *mut c_void,
    dst: *mut u32,
    value: u32,
) -> i32 {
    errno((|| {
        let pci = unsafe { lease(raw) }?;
        if dst.is_null() { return Err(EINVAL) }
        let locked = pci.lock();
        locked.alive()?;
        if pci.suspend_dma_revoked.load(Ordering::Relaxed) { return Err(EIO) }
        unsafe { AtomicU32::from_ptr(dst).store(value, Ordering::Release) };
        Ok(())
    })())
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_pci_call_unless_suspend_revoked(
    raw: *mut c_void,
    callback: Option<unsafe extern "C" fn(*mut c_void)>,
    context: *mut c_void,
) -> i32 {
    errno((|| {
        let pci = unsafe { lease(raw) }?;
        let locked = pci.lock();
        locked.alive()?;
        if pci.suspend_dma_revoked.load(Ordering::Relaxed) { return Err(EIO) }
        if let Some(callback) = callback { unsafe { callback(context) } }
        Ok(())
    })())
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_pci_pm_resume_enter(raw: *mut c_void) {
    if let Ok(pci) = unsafe { lease(raw) } {
        pci.pm_resume_rt_task.store(ptr::null_mut(), Ordering::Release);
        pci.pm_resume_task.store(current_pm_task(), Ordering::Release);
    }
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_pci_pm_resume_leave(raw: *mut c_void) {
    if let Ok(pci) = unsafe { lease(raw) } {
        pci.pm_resume_rt_task.store(ptr::null_mut(), Ordering::Release);
        pci.pm_resume_task.store(ptr::null_mut(), Ordering::Release);
    }
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_pci_is_pm_resume_caller(raw: *mut c_void) -> bool {
    let Ok(pci) = (unsafe { lease(raw) }) else { return false };
    let current = current_pm_task();
    pci.pm_resume_task.load(Ordering::Acquire) == current
        || pci.pm_resume_rt_task.load(Ordering::Acquire) == current
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_pci_is_pm_resuming_current(raw: *mut c_void) -> bool {
    let Ok(pci) = (unsafe { lease(raw) }) else { return false };
    pci.pm_resume_task.load(Ordering::Acquire) == current_pm_task()
}

fn current_pm_task() -> *mut c_void {
    #[cfg(nv_rs_pci_host)]
    { ptr::without_provenance_mut(1) }
    #[cfg(not(nv_rs_pci_host))]
    { kernel::task::Task::current_raw().cast() }
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_pci_pm_resume_set_rt_task(raw: *mut c_void, task: *mut c_void) {
    if let Ok(pci) = unsafe { lease(raw) } {
        pci.pm_resume_rt_task.store(task, Ordering::Release);
    }
}

#[cfg(CONFIG_PM)]
fn usage_count(pci: &Lease) -> &AtomicI32 {
    unsafe { AtomicI32::from_ptr(&raw mut (*pci.dev()).power.usage_count.counter) }
}

#[cfg(CONFIG_PM)]
fn put_noidle(pci: &Lease) {
    // Matches pm_runtime_put_noidle(): never drop a zero reference.
    let _ = usage_count(pci).try_update(Ordering::SeqCst, Ordering::Relaxed, |old| {
        (old != 0).then(|| old.wrapping_sub(1))
    });
}

#[cfg(CONFIG_PM)]
fn pm_err_pending(pci: &Lease) -> bool {
    !pci.pm_err_stopping.load(Ordering::Acquire)
        && pci.pm_err_seq.load(Ordering::Acquire) != pci.pm_err_done_seq.load(Ordering::Acquire)
}

#[cfg(CONFIG_PM)]
unsafe extern "C" fn pm_err_worker(work: *mut bindings::work_struct) {
    let pci = unsafe { &*work.cast::<u8>().sub(offset_of!(Lease, pm_err_work)).cast::<Lease>() };
    let dev = pci.dev();
    unsafe { bindings::mutex_lock(pci.pm_err_lock.get()) };
    while !pci.pm_err_stopping.load(Ordering::Acquire) && !pci.removed() {
        let target = pci.pm_err_seq.load(Ordering::Acquire);
        if target == pci.pm_err_done_seq.load(Ordering::Acquire) { break; }
        unsafe {
            bindings::__pm_runtime_disable(dev, true);
            let can_retry = *pci.pm_err_can_retry.get();
            if !pci.pm_err_stopping.load(Ordering::Acquire) && !pci.removed()
                && can_retry.is_none_or(|callback| callback(pci.pdev)) {
                let _ = bindings::__pm_runtime_set_status(dev, bindings::rpm_status_RPM_SUSPENDED as u32);
            }
            bindings::pm_runtime_enable(dev);
        }
        pci.pm_err_done_seq.store(target, Ordering::Release);
    }
    unsafe { bindings::mutex_unlock(pci.pm_err_lock.get()) };
}

#[cfg(CONFIG_PM)]
fn stop_pm_err_work(pci: &Lease) {
    unsafe { bindings::mutex_lock(pci.pm_err_lock.get()) };
    pci.pm_err_stopping.store(true, Ordering::Release);
    unsafe { bindings::mutex_unlock(pci.pm_err_lock.get()) };
    unsafe { bindings::cancel_work_sync(pci.pm_err_work.get()) };
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_pci_pm_runtime_err_schedule(
    raw: *mut c_void,
    can_retry: Option<unsafe extern "C" fn(*mut bindings::pci_dev) -> bool>,
) {
    #[cfg(CONFIG_PM)]
    if let Ok(pci) = unsafe { lease(raw) } {
        if pci.pm_err_stopping.load(Ordering::Acquire) || pci.removed() { return; }
        unsafe { bindings::mutex_lock(pci.pm_err_lock.get()); *pci.pm_err_can_retry.get() = can_retry };
        pci.pm_err_seq.fetch_add(1, Ordering::AcqRel);
        unsafe { bindings::mutex_unlock(pci.pm_err_lock.get()) };
        if !pci.pm_err_stopping.load(Ordering::Acquire) && !pci.removed() {
            unsafe { bindings::queue_work_on(bindings::wq_misc_consts_WORK_CPU_UNBOUND as i32,
                bindings::system_percpu_wq, pci.pm_err_work.get()) };
        }
    }
    #[cfg(not(CONFIG_PM))]
    let _ = (raw, can_retry);
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_pci_pm_runtime_err_flush(raw: *mut c_void) {
    #[cfg(CONFIG_PM)]
    if let Ok(pci) = unsafe { lease(raw) } {
        unsafe { bindings::flush_work(pci.pm_err_work.get()) };
    }
    #[cfg(not(CONFIG_PM))]
    let _ = raw;
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_pci_pm_runtime_err_stop(raw: *mut c_void) {
    #[cfg(CONFIG_PM)]
    if let Ok(pci) = unsafe { lease(raw) } { stop_pm_err_work(pci); }
    #[cfg(not(CONFIG_PM))]
    let _ = raw;
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_pci_power_get(raw: *mut c_void) -> i32 {
    errno((|| {
        let pci = unsafe { lease(raw) }.map_err(|_| ENODEV)?;
        if pci.removed() {
            return Err(ENODEV);
        }
        #[cfg(CONFIG_PM)]
        {
            if !unsafe { nv_rs_pci_is_pm_resume_caller(raw) } {
                let mut retried = false;
                loop {
                    let seq = pci.pm_err_seq.load(Ordering::Acquire);
                    if pm_err_pending(pci) {
                        unsafe { bindings::flush_work(pci.pm_err_work.get()) };
                    }
                    let done = pci.pm_err_done_seq.load(Ordering::Acquire);
                    let enabled = unsafe {
                        bindings::dev_pm_info::disable_depth_raw(&raw const (*pci.dev()).power) == 0
                    };
                    if enabled {
                        let rc = unsafe { bindings::__pm_runtime_resume(pci.dev(), bindings::RPM_GET_PUT as i32) };
                        if rc < 0 {
                            put_noidle(pci);
                            if !retried && (rc == EACCES || rc == EINVAL)
                                && (pm_err_pending(pci) || pci.pm_err_seq.load(Ordering::Acquire) != seq) {
                                retried = true;
                                continue;
                            }
                            return Err(rc);
                        }
                    } else {
                        let recovery = pm_err_pending(pci)
                            || pci.pm_err_seq.load(Ordering::Acquire) != seq
                            || pci.pm_err_done_seq.load(Ordering::Acquire) != done;
                        if recovery {
                            if retried { return Err(-(bindings::EAGAIN as i32)); }
                            retried = true;
                            continue;
                        }
                        if pci.pm_err_stopping.load(Ordering::Acquire) { return Err(ENODEV); }
                        usage_count(pci).fetch_add(1, Ordering::Relaxed);
                    }
                    break;
                }
            } else {
                usage_count(pci).fetch_add(1, Ordering::Relaxed);
            }
        }

        let rc = {
            let locked = pci.lock();
            locked.alive().and_then(|()| {
                let power = unsafe { ptr::read_volatile(&raw const (*pci.pdev).current_state) };
                if power == 0 {
                    Ok(())
                } else {
                    Err(EIO)
                }
            })
        };
        #[cfg(CONFIG_PM)]
        if rc.is_err() {
            put_noidle(pci);
        }
        rc
    })())
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_pci_power_put(raw: *mut c_void) {
    #[cfg(CONFIG_PM)]
    if let Ok(pci) = unsafe { lease(raw) } {
        // The lifecycle owner controls idle scheduling. Do not invoke an
        // idle callback while the caller holds the GPU operation lock.
        put_noidle(pci);
    }
    #[cfg(not(CONFIG_PM))]
    let _ = raw;
}

fn dma_mask(bits: u32) -> u64 {
    u64::MAX.wrapping_shr(64u32.wrapping_sub(bits))
}

fn dma_width(bits: u32) -> Status {
    if (32..=64).contains(&bits) {
        Ok(())
    } else {
        Err(EINVAL)
    }
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_pci_negotiate_dma(raw: *mut c_void, bits: u32) -> i32 {
    errno((|| {
        let pci = unsafe { lease(raw) }?;
        dma_width(bits)?;
        let mut locked = pci.lock();
        locked.alive()?;
        let state = locked.state();
        if state.dma_users != 0 && state.dma_bits != bits {
            return Err(EBUSY);
        }
        status(unsafe { bindings::dma_set_mask_and_coherent(pci.dev(), dma_mask(bits)) })?;
        state.dma_bits = bits;
        Ok(())
    })())
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_pci_dma_acquire(raw: *mut c_void, bits: u32) -> i32 {
    errno((|| {
        let pci = unsafe { lease(raw) }?;
        dma_width(bits)?;
        let mut locked = pci.lock();
        locked.alive()?;
        let state = locked.state();
        let count = state
            .dma_users
            .checked_add(1)
            .ok_or(-(bindings::EOVERFLOW as i32))?;
        if state.dma_bits != bits {
            if state.dma_users != 0 {
                return Err(EBUSY);
            }
            status(unsafe { bindings::dma_set_mask_and_coherent(pci.dev(), dma_mask(bits)) })?;
            state.dma_bits = bits;
        }
        state.dma_users = count;
        Ok(())
    })())
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_pci_dma_release(raw: *mut c_void) {
    if let Ok(pci) = unsafe { lease(raw) } {
        let mut locked = pci.lock();
        let state = locked.state();
        if let Some(count) = state.dma_users.checked_sub(1) {
            state.dma_users = count;
        } else if !DMA_RELEASE_WARNED.swap(true, Ordering::Relaxed) {
            unsafe {
                bindings::_dev_warn(
                    pci.dev(),
                    c"releasing an unused DMA lease\n".as_ptr().cast(),
                )
            };
        }
    }
}

static DMA_RELEASE_WARNED: AtomicBool = AtomicBool::new(false);

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_pci_widen_dma(raw: *mut c_void, bits: u32) -> i32 {
    // SAFETY: the adapter caller holds the lease.
    errno(unsafe { widen_dma(raw, bits) })
}

/// Raise the streaming mask without changing existing coherent DMA leases.
///
/// # Safety
/// The caller pins the lease until the DMA mask update completes.
pub(crate) unsafe fn widen_dma(raw: *mut c_void, bits: u32) -> Result<(), i32> {
    // SAFETY: the caller retains the PCI lease and its device.
    let pci = unsafe { lease(raw) }?;
    dma_width(bits)?;
    let mut locked = pci.lock();
    locked.alive()?;
    let state = locked.state();
    // SAFETY: the PCI lease pins the device and its DMA mask storage.
    let mask_ptr = unsafe { (*pci.dev()).dma_mask };
    let current = if mask_ptr.is_null() {
        0
    } else {
        // SAFETY: this non-null mask belongs to the locked device.
        unsafe { ptr::read_volatile(mask_ptr) }
    };
    let current = if current == 0 { dma_mask(32) } else { current };
    let mask = dma_mask(bits);
    if current >= mask {
        return Ok(());
    }
    // Change streaming DMA only. Existing coherent leases keep their mask.
    // SAFETY: the access mutex serializes mask negotiation for this device.
    let rc = unsafe { bindings::dma_set_mask(pci.dev(), mask) };
    // SAFETY: the device remains pinned and the arguments match the log formats.
    unsafe {
        if rc == 0 {
            #[cfg(nv_rs_pci_host)]
            bindings::_dev_info(pci.dev(), core::ptr::null());
            #[cfg(not(nv_rs_pci_host))]
            bindings::_dev_info(pci.dev(),
                c"streaming DMA mask raised to %u bits (DMA leases and the coherent mask stay at %u)\n".as_ptr().cast(),
                bits, state.dma_bits);
        } else if !state.dma_widen_warned {
            state.dma_widen_warned = true;
            #[cfg(nv_rs_pci_host)]
            bindings::_dev_warn(pci.dev(), core::ptr::null());
            #[cfg(not(nv_rs_pci_host))]
            bindings::_dev_warn(pci.dev(),
                c"streaming DMA mask not raised to %u bits (error %d): client pages stay limited to the old mask (swiotlb bounce buffers, or a small IOVA space behind an IOMMU)\n".as_ptr().cast(),
                bits, rc);
        }
    }
    status(rc)
}

fn bus_master_locked(pci: &Lease, enable: bool) -> Status {
    if pci.removed() { return Err(ENODEV) }
    if enable && pci.suspend_dma_revoked.load(Ordering::Relaxed) { return Err(EACCES) }
    unsafe {
            if enable {
                #[cfg(not(nv_rs_pci_host))]
                if !pci.module_pinned.load(Ordering::Relaxed) {
                    if !bindings::try_module_get(&raw mut bindings::__this_module) {
                        return Err(ENODEV);
                    }
                    pci.module_pinned.store(true, Ordering::Relaxed);
                    bindings::_dev_info(pci.dev(), c"DMA ownership pins nvidia_rs; unbind this GPU before unloading\n".as_ptr().cast());
                }
                bindings::pci_set_master(pci.pdev);
                let mut command = 0u16;
                if bindings::pci_read_config_word(pci.pdev, bindings::PCI_COMMAND as i32, &mut command) != 0
                    || command == u16::MAX || command & bindings::PCI_COMMAND_MASTER as u16 == 0 {
                    return Err(EIO);
                }
            } else {
                bindings::pci_clear_master(pci.pdev);
                {
                    let mut command = 0u16;
                    if bindings::pci_read_config_word(
                        pci.pdev, bindings::PCI_COMMAND as i32, &mut command,
                    ) != 0 || command & bindings::PCI_COMMAND_MASTER as u16 != 0 {
                        return Err(EIO);
                    }
                    if (*pci.pdev).pcie_cap != 0 {
                        let mut devsta = 0u16;
                        for _ in 0..500 {
                            if bindings::pcie_capability_read_word(
                                pci.pdev, bindings::PCI_EXP_DEVSTA as i32, &mut devsta,
                            ) != 0 || devsta & bindings::PCI_EXP_DEVSTA_TRPND as u16 == 0 {
                                break;
                            }
                            bindings::__udelay(100);
                        }
                        if bindings::pcie_capability_read_word(
                            pci.pdev, bindings::PCI_EXP_DEVSTA as i32, &mut devsta,
                        ) != 0 {
                            return Err(EIO);
                        }
                        if devsta & bindings::PCI_EXP_DEVSTA_TRPND as u16 != 0 {
                            return Err(EBUSY);
                        }
                    }
                }
            }
    }
    Ok(())
}

/// Called with the owner's live PCI lease. The IRQ-safe phase stops new
/// publications. Repeat containment under access after any admitted enable.
#[cfg(nv_rs_unified)]
pub(crate) unsafe fn set_aer(raw: *mut c_void, recovering: bool) {
    // SAFETY: recovery owns the binding and the lease.
    let Ok(pci) = (unsafe { lease(raw) }) else { return };
    if recovering {
        pci.with_aer_lock(|| pci.aer_recovering.store(true, Ordering::Release));
        // SAFETY: AER owns this PCI device until the callback returns.
        unsafe { bindings::pci_clear_master(pci.pdev) };
    }
    let _lock = pci.lock();
    if recovering {
        // SAFETY: wait for a previously admitted enable before clearing again.
        unsafe { bindings::pci_clear_master(pci.pdev) };
    } else {
        pci.with_aer_lock(|| pci.aer_recovering.store(false, Ordering::Release));
    }
}

/// Only the AER slot-reset callback may re-enable bus mastering during AER.
#[cfg(nv_rs_unified)]
pub(crate) unsafe fn restore_bus_master(raw: *mut c_void) -> i32 {
    // SAFETY: slot-reset holds the PCI lease and verified the recovery drain.
    let Ok(pci) = (unsafe { lease(raw) }) else { return ENODEV };
    let _lock = pci.lock();
    errno(bus_master_locked(pci, true))
}

#[cfg(nv_rs_unified)]
pub(crate) unsafe fn while_operational(raw: *mut c_void, action: impl FnOnce()) -> i32 {
    // SAFETY: the owner retains this lease for the entire non-sleeping callback.
    let Ok(pci) = (unsafe { lease(raw) }) else { return EINVAL };
    let _lock = pci.lock();
    pci.with_aer_lock(|| {
        if pci.removed() { return ENODEV; }
        if pci.suspend_dma_revoked.load(Ordering::Acquire) || pci.aer_recovering.load(Ordering::Acquire) {
            return EIO;
        }
        action();
        0
    })
}

/// A failed AER stop is terminal. Do not join the worker from this failure path.
#[cfg(nv_rs_unified)]
pub(crate) unsafe fn close_access(raw: *mut c_void) {
    // SAFETY: AER holds a live PCI lease.
    if let Ok(pci) = unsafe { lease(raw) } {
        let _lock = pci.lock();
        pci.removed.store(true, Ordering::Release);
    }
}

/// The caller holds the PCI lease until the command completes.
pub(crate) unsafe fn bus_master(raw: *mut c_void, enable: bool) -> Status {
    // SAFETY: the caller keeps this lease live while its lock is held.
    let pci = unsafe { lease(raw) }?;
    let _locked = pci.lock();
    if enable && pci.aer_recovering.load(Ordering::Acquire) { return Err(EACCES); }
    bus_master_locked(pci, enable)
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_pci_bus_master(raw: *mut c_void, enable: bool) -> i32 {
    // SAFETY: the exported operation has the same lease requirement.
    errno(unsafe { bus_master(raw, enable) })
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_pci_bus_master_disable_for_gen(raw: *mut c_void, expected_gen: u64) -> i32 {
    errno((|| {
        let pci = unsafe { lease(raw) }?;
        let mut locked = pci.lock();
        if locked.state().suspend_dma_gen != expected_gen { return Err(-116) }
        bus_master_locked(pci, false)
    })())
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_pci_save_state_master_disabled(pdev: *mut bindings::pci_dev) -> i32 {
    if pdev.is_null() { return EINVAL; }
    let mut command = 0u16;
    if unsafe { bindings::pci_read_config_word(pdev, bindings::PCI_COMMAND as i32, &mut command) } != 0
        || command == u16::MAX || command & bindings::PCI_COMMAND_MASTER as u16 != 0 {
        return EIO;
    }
    let result = unsafe { bindings::pci_save_state(pdev) };
    if result != 0 { return result; }
    let saved = unsafe { (*pdev).saved_config_space[bindings::PCI_COMMAND as usize / 4] };
    if saved & bindings::PCI_COMMAND_MASTER as u32 != 0 {
        unsafe { (*pdev).set_state_saved(0) };
        return EIO;
    }
    0
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_pci_quiesce_dma(raw: *mut c_void) -> i32 {
    #[cfg(nv_rs_pci_edu)]
    if crate::gp100_profile::enabled() {
        // EDU lacks PCIe transactions. Exercise the real bus master switch,
        // then inject the outcome of the missing transaction drain.
        // SAFETY: the caller holds the lease for this operation.
        return match unsafe { bus_master(raw, false) } {
            Ok(()) => crate::gp100_profile::quiesce_error(),
            Err(error) => error,
        };
    }
    errno((|| {
        let pci = unsafe { lease(raw) }?;
        let locked = pci.lock();
        locked.alive()?;
        quiesce_dma_locked(pci)
    })())
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_pci_quiesce_retained_dma(raw: *mut c_void) -> i32 {
    let Ok(pci) = (unsafe { lease(raw) }) else { return EINVAL };
    let locked = pci.lock();
    if disconnected(pci.pdev) { return 0; }
    if pci.removed.load(Ordering::Acquire) {
        drop(locked);
        return unsafe { nv_rs_pci_drain_removed_dma(raw) };
    }
    let result = quiesce_dma_locked(pci);
    drop(locked);
    if result.is_err() {
        unsafe { nv_rs_pci_retain_devinit_dma(raw) };
    }
    errno(result)
}

fn quiesce_dma_locked(pci: &Lease) -> Status {
    unsafe { quiesce_function(pci.pdev) }
}

/// # Safety
/// Caller pins the PCI function and serializes changes to bus mastering.
pub(crate) unsafe fn quiesce_function(pdev: *mut bindings::pci_dev) -> Status {
    if unsafe { (*pdev).pcie_cap } == 0 { return Err(ENODEV); }
    let mut command = 0;
    let mut status_word = 0;
    unsafe {
        bindings::pci_clear_master(pdev);
        if bindings::pci_read_config_word(pdev, bindings::PCI_COMMAND as i32, &mut command) != 0
            || command == u16::MAX || command & bindings::PCI_COMMAND_MASTER as u16 != 0 {
            return Err(EIO);
        }
        if bindings::pci_wait_for_pending_transaction(pdev) == 0 {
            #[cfg(nv_rs_unified)]
            crate::trace_native::nv_rs_trace_failure(crate::trace::Failure::PciDma, -i64::from(bindings::ETIMEDOUT), 0);
            return Err(-(bindings::ETIMEDOUT as i32));
        }
        if bindings::pcie_capability_read_word(pdev, bindings::PCI_EXP_DEVSTA as i32, &mut status_word) != 0
            || status_word == u16::MAX || status_word & bindings::PCI_EXP_DEVSTA_TRPND as u16 != 0 {
            return Err(EIO);
        }
    }
    Ok(())
}

fn drain_retained_locked(pci: &Lease) -> Status {
    if pci.drained.load(Ordering::Acquire) || disconnected(pci.pdev) { return Ok(()); }
    quiesce_dma_locked(pci)?;
    pci.drained.store(true, Ordering::Release);
    Ok(())
}

fn track_retained_dma(pci: &Lease) {
    let _guard = RetainedGuard::lock();
    if pci.retained.load(Ordering::Relaxed) {
        return;
    }
    unsafe {
        *pci.retained_next.get() = RETAINED;
        RETAINED = ptr::from_ref(pci).cast_mut();
    }
    pci.retained.store(true, Ordering::Release);
}

#[cfg(nv_rs_unified)]
pub(crate) unsafe fn retain_removed_dma(raw: *mut c_void) {
    if let Ok(pci) = unsafe { lease(raw) } {
        let _access = pci.lock();
        track_retained_dma(pci);
    }
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_pci_retain_devinit_dma(raw: *mut c_void) {
    let Ok(pci) = (unsafe { lease(raw) }) else { return };
    let _access = pci.lock();
    if !pci.module_pinned.swap(true, Ordering::Relaxed) {
        unsafe { bindings::__module_get(&raw mut bindings::__this_module) };
    }
    track_retained_dma(pci);
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_pci_drain_removed_dma(raw: *mut c_void) -> i32 {
    errno((|| {
        let pci = unsafe { lease(raw) }?;
        if !pci.removed.load(Ordering::Acquire) { return Err(EBUSY); }
        if pci.drained.load(Ordering::Acquire) || disconnected(pci.pdev) { return Ok(()); }
        let dev = pci.dev();
        // PCI removal may hold this mutex while waiting on the worker.
        if unsafe { bindings::mutex_trylock(&raw mut (*dev).mutex) } == 0 {
            return Err(EBUSY);
        }
        let result = if unsafe { (*pci.pdev).driver.is_null() } {
            let _locked = pci.lock();
            drain_retained_locked(pci)
        } else {
            Err(EBUSY)
        };
        unsafe { bindings::mutex_unlock(&raw mut (*dev).mutex) };
        result
    })())
}

struct PciRef(*mut bindings::pci_dev);

impl PciRef {
    fn lookup(domain: i32, bus: u8, devfn: u32) -> Option<Self> {
        let dev = unsafe { bindings::pci_get_domain_bus_and_slot(domain, u32::from(bus), devfn) };
        (!dev.is_null()).then(|| Self(dev))
    }
}

impl Drop for PciRef {
    fn drop(&mut self) {
        unsafe { bindings::pci_dev_put(self.0) };
    }
}

fn bdf(domain: u32, bus: u32, slot: u32, function: u32) -> Status<(i32, u8, u32)> {
    if domain > i32::MAX as u32 || bus > 255 || slot > 31 || function > 7 {
        return Err(EINVAL);
    }
    Ok((domain as i32, bus as u8, (slot << 3) | function))
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_pci_function_present(
    raw: *mut c_void,
    domain: u32,
    bus: u32,
    slot: u32,
    function: u32,
    present: *mut bool,
) -> i32 {
    errno((|| {
        if present.is_null() {
            return Err(EINVAL);
        }
        unsafe { present.write(false) };
        let pci = unsafe { lease(raw) }?;
        let (domain, bus, devfn) = bdf(domain, bus, slot, function)?;
        let locked = pci.lock();
        locked.alive()?;
        if let Some(target) = PciRef::lookup(domain, bus, devfn) {
            unsafe { present.write(!disconnected(target.0)) };
        }
        Ok(())
    })())
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_pci_read_config32(
    raw: *mut c_void,
    domain: u32,
    bus: u32,
    slot: u32,
    function: u32,
    offset: u32,
    value: *mut u32,
) -> i32 {
    errno((|| {
        if value.is_null() {
            return Err(EINVAL);
        }
        unsafe { value.write(0) };
        let pci = unsafe { lease(raw) }?;
        let (domain, bus, devfn) = bdf(domain, bus, slot, function)?;
        if offset & 3 != 0 {
            return Err(EINVAL);
        }
        if offset > 0xffc {
            return Err(-(bindings::ERANGE as i32));
        }
        let locked = pci.lock();
        locked.alive()?;
        let target = PciRef::lookup(domain, bus, devfn).ok_or(-(bindings::ENOENT as i32))?;
        if disconnected(target.0) {
            return Err(ENODEV);
        }
        let mut readback = 0;
        if unsafe { bindings::pci_read_config_dword(target.0, offset as i32, &mut readback) } != 0 {
            return Err(EIO);
        }
        unsafe { value.write(readback) };
        Ok(())
    })())
}

#[cfg(all(target_arch = "x86_64", not(nv_rs_pci_host)))]
#[unsafe(no_mangle)]
pub(crate) extern "C" fn nv_rs_pci_gsp_task_size() -> u64 {
    let task = kernel::task::Task::current_raw();
    unsafe {
        let thread = &raw const (*task).thread_info;
        if ptr::read_volatile(&raw const (*thread).flags) & (1 << bindings::TIF_ADDR32) != 0 {
            return if ptr::read_volatile(&raw const (*task).personality) & bindings::ADDR_LIMIT_3GB
                != 0
            {
                0xc0000000
            } else {
                0xffffe000
            };
        }
        // Linux clears the effective LA57 capability when five-level paging
        // is disabled. This is the same capability used by task_size_max().
        let caps =
            (&raw const bindings::boot_cpu_data.__bindgen_anon_3.x86_capability).cast::<u32>();
        let la57 = bindings::X86_FEATURE_LA57;
        let enabled = ptr::read_volatile(caps.add((la57 / 32) as usize)) & (1 << (la57 % 32)) != 0;
        (1u64 << if enabled { 56 } else { 47 }) - bindings::PAGE_SIZE as u64
    }
}

#[cfg(all(target_arch = "aarch64", not(nv_rs_pci_host)))]
#[unsafe(no_mangle)]
pub(crate) extern "C" fn nv_rs_pci_gsp_task_size() -> u64 {
    #[cfg(CONFIG_COMPAT)]
    unsafe {
        let task = kernel::task::Task::current_raw();
        let flags = ptr::read_volatile(&raw const (*task).thread_info.flags);
        if flags & (1 << bindings::TIF_32BIT) != 0 {
            return if bindings::PAGE_SIZE == 65536 && cfg!(CONFIG_KUSER_HELPERS) {
                1u64 << 32
            } else {
                (1u64 << 32) - bindings::PAGE_SIZE as u64
            };
        }
    }
    let bits = if bindings::CONFIG_ARM64_VA_BITS > 48 {
        // The kernel uses TCR_EL1.T1SZ for vabits_actual on a 52-bit build.
        let tcr: u64;
        unsafe {
            core::arch::asm!("mrs {}, tcr_el1", out(reg) tcr, options(nomem, nostack, preserves_flags));
        }
        64u32.wrapping_sub(((tcr >> 16) & 63) as u32)
    } else {
        bindings::CONFIG_ARM64_VA_BITS
    };
    1u64.wrapping_shl(bits)
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_pci_gsp_domain(raw: *mut c_void) -> u32 {
    let Ok(pci) = (unsafe { lease(raw) }) else {
        return 0;
    };
    domain_number(pci)
}

#[cfg(nv_rs_unified)]
pub(crate) struct Bdf {
    pub domain: u16,
    pub bus: u8,
    pub slot: u8,
    pub function: u8,
}

#[cfg(nv_rs_unified)]
pub(crate) unsafe fn address(raw: *mut c_void) -> Option<Bdf> {
    let pci = unsafe { lease(raw) }.ok()?;
    let dev = unsafe { &*pci.pdev };
    Some(Bdf {
        domain: domain_number(pci) as u16,
        bus: unsafe { (*dev.bus).number },
        slot: ((dev.devfn >> 3) & 31) as u8,
        function: (dev.devfn & 7) as u8,
    })
}

/// RM identifies a GPU by domain, bus and slot. Keep its function separately
/// so distinct functions never share an InfoROM image.
#[cfg(nv_rs_unified)]
pub(crate) unsafe fn gpu_identity(raw: *mut c_void) -> Option<(u32, u8)> {
    // SAFETY: the caller holds a live PCI lease with its device and bus attached.
    let bdf = unsafe { address(raw) }?;
    let id = (u32::from(bdf.domain) << 16) | (u32::from(bdf.bus) << 8) | u32::from(bdf.slot);
    Some((id, bdf.function))
}

fn domain_number(pci: &Lease) -> u32 {
    unsafe { device_domain(pci.pdev) }
}

/// The caller holds a live PCI device with its bus attached.
pub(crate) unsafe fn device_domain(pdev: *mut bindings::pci_dev) -> u32 {
    #[cfg(CONFIG_PCI_DOMAINS_GENERIC)]
    unsafe {
        return (*(*pdev).bus).domain_nr as u32;
    }
    #[cfg(all(CONFIG_PCI_DOMAINS, not(CONFIG_PCI_DOMAINS_GENERIC), target_arch = "x86_64"))]
    unsafe {
        let sysdata = (*(*pdev).bus).sysdata.cast::<bindings::pci_sysdata>();
        return (*sysdata).domain as u32;
    }
    #[cfg(not(any(CONFIG_PCI_DOMAINS_GENERIC, all(CONFIG_PCI_DOMAINS, target_arch = "x86_64"))))]
    {
        let _ = pdev;
        0
    }
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_pci_gsp_is_primary(raw: *mut c_void) -> bool {
    unsafe { lease(raw) }.is_ok_and(|pci| rebar::is_primary(pci.pdev))
}

#[cfg(nv_rs_pci_host)]
pub(crate) unsafe fn host_irq_locks(raw: *mut c_void) -> u32 {
    let pci = unsafe { lease(raw) }.unwrap();
    let held = |lock: &Opaque<bindings::raw_spinlock_t>| u32::from(unsafe { *lock.get() });
    held(&pci.timer_irq)
        | (held(&pci.fifo_irq) << 1)
        | (held(&pci.context_irq) << 2)
        | (held(&pci.pmu_dmem_irq) << 3)
        | (held(&pci.disp_irq) << 4)
}

/// The PCI ROM resource's boot VGA shadow flag.
#[cfg(nv_rs_unified)]
pub(crate) unsafe fn rom_shadowed(dev: *mut bindings::pci_dev) -> bool {
    const ROM_RESOURCE: usize = 6;
    const ROM_SHADOW: usize = 1 << 1;
    unsafe { (*dev).resource[ROM_RESOURCE].flags & ROM_SHADOW != 0 }
}

/// Size of a firmware framebuffer declared as a child of the video or instance BAR.
#[cfg(nv_rs_unified)]
pub(crate) unsafe fn firmware_console_size(dev: *mut bindings::pci_dev) -> u64 {
    for (bar, displacement) in [(GpuBar::Video, 0), (GpuBar::Instance, 0x100_0000)] {
        let resource = unsafe { &(*dev).resource[bar.resource_index(dev)] };
        let Some(child) = (unsafe { resource.child.as_ref() }) else { continue };
        if child.name.is_null() || resource.start.checked_add(displacement) != Some(child.start)
            || child.end < child.start
        {
            continue;
        }
        let name = unsafe { core::ffi::CStr::from_ptr(child.name.cast()) };
        let name = name.to_bytes();
        if name.len() > 2 && name[name.len() - 2..].eq_ignore_ascii_case(b"fb") {
            return child.end - child.start + 1;
        }
    }
    0
}
