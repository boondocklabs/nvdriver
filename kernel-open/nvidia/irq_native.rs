// SPDX-License-Identifier: MIT

//! PCI interrupt lifetime and HAL callback dispatch.

use core::{
    cell::{Cell, UnsafeCell},
    ffi::c_void,
    ptr,
    sync::atomic::{AtomicBool, Ordering},
};
#[cfg(not(nv_rs_irq_host))]
use kernel::{
    alloc::{flags::GFP_KERNEL, KBox},
    bindings, static_lock_class,
    types::Opaque,
};

#[cfg(nv_rs_irq_host)]
#[path = "../../tests/irq-mock/host.rs"]
mod host;
#[cfg(nv_rs_irq_host)]
use host::{bindings, Opaque};
#[cfg(all(nv_rs_irq_host, test))]
#[path = "../../tests/irq-mock/fixture.rs"]
mod fixture;

const MAX_VECTORS: usize = 8;
const MSIX: u32 = 1;
const MSI: u32 = 2;
const INTX: u32 = 4;

type Mask = unsafe extern "C" fn(*mut c_void) -> i32;
type Top = unsafe extern "C" fn(*mut c_void, u32) -> u32;
type Thread = unsafe extern "C" fn(*mut c_void, u32);

#[repr(C)]
#[derive(Clone, Copy)]
struct Ops {
    mask: Option<Mask>,
    unmask: Option<Mask>,
    top: Option<Top>,
    thread: Option<Thread>,
}

#[derive(Clone, Copy)]
struct Bound {
    mask: Mask,
    unmask: Mask,
    top: Top,
    thread: Thread,
    context: *mut c_void,
}

impl Bound {
    unsafe fn new(ops: *const c_void, context: *mut c_void) -> Option<Self> {
        if ops.is_null() || context.is_null() {
            return None;
        }
        let ops = unsafe { ops.cast::<Ops>().read() };
        Some(Self {
            mask: ops.mask?,
            unmask: ops.unmask?,
            top: ops.top?,
            thread: ops.thread?,
            context,
        })
    }
}

unsafe extern "C" {
    #[cfg(not(nv_rs_irq_guest))]
    fn nv_rs_is_runtime_kthread() -> bool;






}

struct PciLease(*mut c_void);

impl Drop for PciLease {
    fn drop(&mut self) {
        unsafe { nv_rs_pci_put(self.0) };
    }
}

struct ModulePin;

impl Drop for ModulePin {
    fn drop(&mut self) {
        unsafe { bindings::module_put(&raw mut bindings::__this_module) };
    }
}

#[derive(Clone, Copy)]
struct Vector {
    owner: *mut Owner,
    index: u32,
    irq: u32,
}

struct Owner {
    pci: PciLease,
    pinned: Cell<bool>,
    pdev: *mut bindings::pci_dev,
    transition: Opaque<bindings::mutex>,
    #[cfg(not(nv_rs_irq_host))]
    top_lock: Opaque<bindings::spinlock_t>,
    #[cfg(nv_rs_irq_host)]
    top_lock: std::sync::Mutex<()>,
    bound: UnsafeCell<Option<Bound>>,
    count: u32,
    mode: u32,
    armed: AtomicBool,
    lines_enabled: Cell<bool>,
    installed: Cell<u32>,
    vectors: [UnsafeCell<Vector>; MAX_VECTORS],
    allocated: Cell<bool>,
}

impl Drop for Owner {
    fn drop(&mut self) {
        if self.allocated.get() {
            unsafe { bindings::pci_free_irq_vectors(self.pdev) };
        }
    }
}

// Own the allocation during handler registration without materializing a
// unique reference while the kernel can call either handler.
struct Pending(*mut Owner);

impl Drop for Pending {
    fn drop(&mut self) {
        unsafe { release_owner(self.0) };
    }
}

unsafe fn release_owner(owner: *mut Owner) {
    unsafe { release_owner_notify(owner, None) };
}

unsafe fn release_owner_notify(
    owner: *mut Owner,
    retire: Option<extern "C" fn(*mut c_void)>,
) {
    // Join the registered handlers while they may still share this reference.
    let shared = unsafe { &*owner };
    for i in 0..shared.installed.get() {
        let vector = shared.vector(i);
        unsafe {
            bindings::synchronize_irq((*vector).irq);
            bindings::free_irq((*vector).irq, vector.cast());
        }
    }
    if let Some(retire) = retire {
        retire(owner.cast());
    }
    // The PCI vectors and lease are freed only after the last handler returns.
    #[cfg(not(nv_rs_irq_host))]
    unsafe {
        drop(KBox::from_raw(owner))
    };
    #[cfg(nv_rs_irq_host)]
    unsafe {
        ptr::drop_in_place(shared.transition.get());
        drop(Box::from_raw(owner));
    }
}

struct Transition<'a>(&'a Owner);

impl Drop for Transition<'_> {
    fn drop(&mut self) {
        unsafe { bindings::mutex_unlock(self.0.transition.get()) };
    }
}

impl Owner {
    fn lock(&self) -> Transition<'_> {
        unsafe { bindings::mutex_lock(self.transition.get()) };
        Transition(self)
    }

    fn vector(&self, index: u32) -> *mut Vector {
        // Owners accept at most MAX_VECTORS, and only index allocated vectors.
        unsafe { (&*self.vectors.as_ptr().add(index as usize)).get() }
    }

    fn removed(&self) -> bool {
        unsafe { nv_rs_pci_is_removed(self.pci.0) }
    }

    fn disable_lines(&self, _: &Transition<'_>) {
        if self.lines_enabled.get() {
            for i in 0..self.count {
                unsafe { bindings::disable_irq((*self.vector(i)).irq) };
            }
            self.lines_enabled.set(false);
        }
    }

    fn quiesce(&self, hardware_live: bool) -> i32 {
        let guard = self.lock();
        if hardware_live && self.armed.load(Ordering::Relaxed) && !self.removed() {
            // An armed owner was bound under the transition lock.
            let callback = unsafe { (*self.bound.get()).unwrap_unchecked() };
            let error = unsafe { (callback.mask)(callback.context) };
            if error != 0 {
                return error;
            }
        }
        self.armed.store(false, Ordering::Relaxed);
        self.disable_lines(&guard);
        for i in 0..self.count {
            unsafe { bindings::synchronize_irq((*self.vector(i)).irq) };
        }
        0
    }
}

unsafe extern "C" fn top(_: i32, cookie: *mut c_void) -> bindings::irqreturn_t {
    let vector = unsafe { &*cookie.cast::<Vector>() };
    let owner = unsafe { &*vector.owner };
    if !owner.armed.load(Ordering::Acquire) || owner.removed() {
        return bindings::irqreturn::IRQ_NONE;
    }
    // Binding is immutable once published by that release store.
    let bound = unsafe { (*owner.bound.get()).unwrap_unchecked() };
    #[cfg(nv_rs_irq_host)]
    let _guard = owner.top_lock.lock().unwrap();
    #[cfg(all(not(nv_rs_irq_host), CONFIG_PREEMPT_RT))]
    unsafe { bindings::spin_lock(owner.top_lock.get()) };
    #[cfg(all(not(nv_rs_irq_host), not(CONFIG_PREEMPT_RT)))]
    let flags = unsafe { bindings::_raw_spin_lock_irqsave(owner.top_lock.get().cast()) };
    let result = unsafe { (bound.top)(bound.context, vector.index) };
    #[cfg(all(not(nv_rs_irq_host), CONFIG_PREEMPT_RT))]
    unsafe { bindings::spin_unlock(owner.top_lock.get()) };
    #[cfg(all(not(nv_rs_irq_host), not(CONFIG_PREEMPT_RT)))]
    unsafe { bindings::_raw_spin_unlock_irqrestore(owner.top_lock.get().cast(), flags) };
    match result {
        1 => bindings::irqreturn::IRQ_HANDLED,
        2 => bindings::irqreturn::IRQ_WAKE_THREAD,
        _ => bindings::irqreturn::IRQ_NONE,
    }
}

unsafe extern "C" fn thread(_: i32, cookie: *mut c_void) -> bindings::irqreturn_t {
    let vector = unsafe { &*cookie.cast::<Vector>() };
    let owner = unsafe { &*vector.owner };
    if !owner.armed.load(Ordering::Acquire) || owner.removed() {
        return bindings::irqreturn::IRQ_NONE;
    }
    let bound = unsafe { (*owner.bound.get()).unwrap_unchecked() };
    unsafe { (bound.thread)(bound.context, vector.index) };
    bindings::irqreturn::IRQ_HANDLED
}

unsafe fn pci_device(pci: *mut c_void) -> *mut bindings::pci_dev {
    // The PCI lease owns a pci_dev. Its device is the embedded dev member.
    let dev = unsafe { nv_rs_pci_device(pci) }.cast::<bindings::device>();
    #[cfg(not(nv_rs_irq_host))]
    return kernel::container_of!(dev, bindings::pci_dev, dev);
    #[cfg(nv_rs_irq_host)]
    dev.cast()
}

fn alloc_vectors(pdev: *mut bindings::pci_dev, min: u32, max: u32, flags: u32) -> i32 {
    unsafe { bindings::pci_alloc_irq_vectors_affinity(pdev, min, max, flags, ptr::null_mut()) }
}

fn allocate(pdev: *mut bindings::pci_dev, allowed: u32, max: u32, cold: bool) -> i32 {
    let routes = [
        (MSIX, bindings::PCI_IRQ_MSIX, max),
        (MSI, bindings::PCI_IRQ_MSI, 1),
        (INTX, bindings::PCI_IRQ_INTX, 1),
    ];
    if cold {
        for (route, flags, count) in routes {
            if allowed & route != 0 {
                let result = alloc_vectors(pdev, count, count, flags);
                if result >= 0 || route == INTX {
                    return result;
                }
            }
        }
        -(bindings::EIO as i32)
    } else {
        let mut flags = 0;
        for (route, flag, _) in routes {
            if allowed & route != 0 {
                flags |= flag;
            }
        }
        alloc_vectors(pdev, 1, max, flags)
    }
}

unsafe fn prepare(
    pci: *mut c_void,
    allowed: u32,
    max: u32,
    cold: bool,
    unbound: bool,
    ops: *const c_void,
    context: *mut c_void,
    out: *mut *mut c_void,
) -> i32 {
    if out.is_null() {
        return -(bindings::EINVAL as i32);
    }
    unsafe { out.write(ptr::null_mut()) };
    if pci.is_null() || max == 0 || max > MAX_VECTORS as u32 || allowed == 0 || allowed & !7 != 0 {
        return -(bindings::EINVAL as i32);
    }
    let bound = if unbound {
        None
    } else {
        let Some(bound) = (unsafe { Bound::new(ops, context) }) else {
            return -(bindings::EINVAL as i32);
        };
        Some(bound)
    };

    if !unsafe { nv_rs_pci_get(pci) } {
        return -(bindings::ENODEV as i32);
    }
    let lease = PciLease(pci);
    #[cfg(not(nv_rs_irq_guest))]
    let pinned = !unsafe { nv_rs_is_runtime_kthread() };
    #[cfg(nv_rs_irq_guest)]
    let pinned = true;
    if unsafe {
        nv_rs_pci_is_removed(pci)
            || (pinned && !bindings::try_module_get(&raw mut bindings::__this_module))
    } {
        return -(bindings::ENODEV as i32);
    }
    // The runtime worker is joined during module exit and must not pin itself.
    let pin = if pinned { Some(ModulePin) } else { None };
    let pdev = unsafe { pci_device(pci) };
    let owner = Owner {
        pci: lease,
        pinned: Cell::new(pinned),
        pdev,
        transition: Opaque::uninit(),
        #[cfg(not(nv_rs_irq_host))]
        top_lock: Opaque::uninit(),
        #[cfg(nv_rs_irq_host)]
        top_lock: std::sync::Mutex::new(()),
        bound: UnsafeCell::new(bound),
        count: 0,
        mode: 0,
        armed: AtomicBool::new(false),
        lines_enabled: Cell::new(false),
        installed: Cell::new(0),
        allocated: Cell::new(false),
        vectors: [const {
            UnsafeCell::new(Vector {
                owner: ptr::null_mut(),
                index: 0,
                irq: 0,
            })
        }; MAX_VECTORS],
    };
    #[cfg(not(nv_rs_irq_host))]
    let Ok(mut owner) = KBox::new(owner, GFP_KERNEL) else {
        return -(bindings::ENOMEM as i32);
    };
    #[cfg(nv_rs_irq_host)]
    let mut owner = Box::new(owner);
    // Initialize the lock at its permanent allocation address.
    #[cfg(not(nv_rs_irq_host))]
    unsafe {
        bindings::__spin_lock_init(
            owner.top_lock.get(),
            c"nv_rs_irq_top".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
        bindings::__mutex_init(
            owner.transition.get(),
            c"nv_rs_irq_transition".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
    }
    #[cfg(nv_rs_irq_host)]
    unsafe {
        owner
            .transition
            .get()
            .write(host::bindings::mutex::default())
    };
    if let Some(bound) = bound {
        let error = unsafe { (bound.mask)(bound.context) };
        if error != 0 {
            return error;
        }
    }
    let count = allocate(pdev, allowed, max, cold);
    if count < 0 {
        return count;
    }
    owner.allocated.set(true);
    owner.count = count as u32;
    // PCI core sets these bitfields after a successful vector allocation.
    owner.mode = unsafe {
        if bindings::pci_dev::msix_enabled_raw(pdev) != 0 {
            MSIX
        } else if bindings::pci_dev::msi_enabled_raw(pdev) != 0 {
            MSI
        } else {
            INTX
        }
    };
    if owner.count > max || (owner.mode == INTX && owner.count != 1) {
        return -(bindings::EINVAL as i32);
    }

    #[cfg(not(nv_rs_irq_host))]
    let owner_ptr = KBox::into_raw(owner);
    #[cfg(nv_rs_irq_host)]
    let owner_ptr = Box::into_raw(owner);
    let pending = Pending(owner_ptr);
    // After handler registration begins, only interior mutable fields change.
    let owner_ref = unsafe { &*owner_ptr };
    for i in 0..owner_ref.count {
        let irq = unsafe { bindings::pci_irq_vector(pdev, i) };
        if irq < 0 {
            return irq;
        }
        let vector = owner_ref.vector(i);
        let flags = if owner_ref.mode == INTX {
            bindings::IRQF_SHARED
        } else {
            bindings::IRQF_NO_AUTOEN
        };
        let result = unsafe {
            vector.write(Vector {
                owner: owner_ptr,
                index: i,
                irq: irq as u32,
            });
            bindings::request_threaded_irq(
                irq as u32,
                Some(top),
                Some(thread),
                flags as _,
                c"nvidia_rs".as_ptr().cast(),
                vector.cast(),
            )
        };
        if result != 0 {
            return result;
        }
        owner_ref.installed.set(i.wrapping_add(1));
    }
    if owner_ref.removed() {
        return -(bindings::ENODEV as i32);
    }
    core::mem::forget(pending);
    core::mem::forget(pin);
    unsafe { out.write(owner_ptr.cast()) };
    0
}

unsafe fn prepare_cold(
    pci: *mut c_void,
    msi_config: u32,
    admitted: u32,
    capable: bool,
    legacy: bool,
    unbound: bool,
    ops: *const c_void,
    context: *mut c_void,
    out: *mut *mut c_void,
) -> i32 {
    if out.is_null() {
        return -(bindings::EINVAL as i32);
    }
    unsafe { out.write(ptr::null_mut()) };
    let mut allowed = if legacy { INTX } else { 0 };
    let mut capacity = 1;
    if msi_config == 1 {
        if admitted != 0 {
            allowed |= MSIX;
            capacity = admitted.min(MAX_VECTORS as u32);
        }
        if capable {
            allowed |= MSI;
        }
    }
    if allowed == 0 {
        return -(bindings::EIO as i32);
    }
    unsafe { prepare(pci, allowed, capacity, true, unbound, ops, context, out) }
}

/// Allocate PCI vectors and register masked handlers.
/// # Safety
/// Input pointers must be live, and non-null output writable. Callback data
/// remains valid until successful close.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nv_rs_irq_prepare(
    pci: *mut c_void,
    allowed: u32,
    max: u32,
    ops: *const c_void,
    context: *mut c_void,
    out: *mut *mut c_void,
) -> i32 {
    unsafe { prepare(pci, allowed, max, false, false, ops, context, out) }
}

/// Reserve GA10x event IRQs in Linux's MSI-X, MSI, INTx priority order.
#[cfg(nv_rs_unified)]
pub(crate) unsafe fn prepare_ga10x(
    pci: *mut c_void,
    callbacks: &crate::irq::IrqCallbacks,
    context: *mut c_void,
) -> Result<core::ptr::NonNull<c_void>, i32> {
    let mut irq = ptr::null_mut();
    let rc = unsafe {
        prepare(
            pci, MSIX | MSI | INTX, MAX_VECTORS as u32, false, false,
            ptr::from_ref(callbacks).cast(), context, &mut irq,
        )
    };
    if rc != 0 {
        return Err(rc);
    }
    core::ptr::NonNull::new(irq).ok_or(-(bindings::EIO as i32))
}

/// Prepare the cold PCI interrupt mode with a live HAL.
/// # Safety
/// Pointer and callback lifetime requirements are the same as prepare.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nv_rs_irq_prepare_cold_pci(
    pci: *mut c_void,
    msi_config: u32,
    admitted: u32,
    capable: bool,
    legacy: bool,
    ops: *const c_void,
    context: *mut c_void,
    out: *mut *mut c_void,
) -> i32 {
    unsafe {
        prepare_cold(
            pci, msi_config, admitted, capable, legacy, false, ops, context, out,
        )
    }
}

/// Reserve cold PCI interrupts without binding HAL callbacks.
/// # Safety
/// PCI and output must be live and the device must be unable to interrupt.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nv_rs_irq_register_cold_pci(
    pci: *mut c_void,
    msi_config: u32,
    admitted: u32,
    capable: bool,
    legacy: bool,
    out: *mut *mut c_void,
) -> i32 {
    unsafe {
        prepare_cold(
            pci,
            msi_config,
            admitted,
            capable,
            legacy,
            true,
            ptr::null(),
            ptr::null_mut(),
            out,
        )
    }
}

/// Bind the HAL once after registering a cold unbound owner.
/// # Safety
/// The pointers must be live, and context remain valid through close.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nv_rs_irq_bind(
    owner: *mut c_void,
    ops: *const c_void,
    context: *mut c_void,
) -> i32 {
    let Some(owner) = (unsafe { owner.cast::<Owner>().as_ref() }) else {
        return -(bindings::EINVAL as i32);
    };
    let Some(bound) = (unsafe { Bound::new(ops, context) }) else {
        return -(bindings::EINVAL as i32);
    };
    let _guard = owner.lock();
    if unsafe { (*owner.bound.get()).is_some() } {
        return -(bindings::EBUSY as i32);
    }
    if owner.removed() {
        return -(bindings::ENODEV as i32);
    }
    let error = unsafe { (bound.mask)(bound.context) };
    if error == 0 {
        unsafe { owner.bound.get().write(Some(bound)) };
    }
    error
}

/// Read the Linux PCI capabilities used during cold admission.
/// # Safety
/// Non-null outputs must be writable and PCI lease must be live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nv_rs_irq_cold_capabilities(
    pci: *mut c_void,
    query: bool,
    msix: *mut u32,
    msi: *mut bool,
    legacy: *mut bool,
) -> i32 {
    if pci.is_null() || msix.is_null() || msi.is_null() || legacy.is_null() {
        return -(bindings::EINVAL as i32);
    }
    if unsafe { nv_rs_pci_is_removed(pci) } {
        return -(bindings::ENODEV as i32);
    }
    let dev = unsafe { pci_device(pci) };
    let count = if query && unsafe { (*dev).msix_cap } != 0 {
        unsafe { bindings::pci_msix_vec_count(dev) }
    } else {
        0
    };
    if count < 0 {
        return count;
    }
    unsafe {
        msix.write(count as u32);
        msi.write((*dev).msi_cap != 0);
        legacy.write((*dev).irq != 0);
    }
    0
}

/// Report a rate-limited MSI-X firmware admission timeout.
/// # Safety
/// A non-null PCI lease must be live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nv_rs_irq_msix_boot_timeout(pci: *mut c_void, progress: u8) {
    if !pci.is_null()
        && unsafe { bindings::__printk_ratelimit(c"nv_rs_irq_msix_boot_timeout".as_ptr().cast()) }
            != 0
    {
        unsafe {
            bindings::_dev_warn(
                nv_rs_pci_device(pci).cast(),
                c"MSI-X admission timed out waiting for GFW boot (progress %#x)\n"
                    .as_ptr()
                    .cast(),
                u32::from(progress),
            );
        }
    }
}

/// Enable vectors and unmask the hardware.
/// # Safety
/// A non-null owner must be live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nv_rs_irq_arm(owner: *mut c_void) -> i32 {
    let Some(owner) = (unsafe { owner.cast::<Owner>().as_ref() }) else {
        return -(bindings::EINVAL as i32);
    };
    let guard = owner.lock();
    if owner.armed.load(Ordering::Relaxed) {
        return -(bindings::EBUSY as i32);
    }
    let Some(bound) = (unsafe { *owner.bound.get() }) else {
        return -(bindings::EOPNOTSUPP as i32);
    };
    if owner.removed() {
        return -(bindings::ENODEV as i32);
    }
    if owner.mode != INTX {
        for i in 0..owner.count {
            unsafe { bindings::enable_irq((*owner.vector(i)).irq) };
        }
        owner.lines_enabled.set(true);
    }
    owner.armed.store(true, Ordering::Release);
    let error = unsafe { (bound.unmask)(bound.context) };
    if error != 0 {
        let mask_error = unsafe { (bound.mask)(bound.context) };
        if mask_error != 0 && !owner.removed() {
            // Hardware may still interrupt. Keep handlers armed for retry.
            return mask_error;
        }
        owner.armed.store(false, Ordering::Relaxed);
        owner.disable_lines(&guard);
    }
    error
}

/// Mask and synchronize every vector.
/// # Safety
/// A non-null owner must be live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nv_rs_irq_quiesce(owner: *mut c_void) -> i32 {
    unsafe { owner.cast::<Owner>().as_ref() }.map_or(-(bindings::EINVAL as i32), |owner| owner.quiesce(true))
}

/// Close a quiesced owner, or retain it if masking failed.
/// # Safety
/// The caller must own and serialize final teardown.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nv_rs_irq_close(owner: *mut c_void) -> i32 {
    unsafe { nv_rs_irq_close_notify(owner, None) }
}

/// Close an IRQ owner and retire its callback context after handlers are drained.
/// # Safety
/// The caller must own and serialize final teardown; `retire` must remain callable
/// until this function returns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nv_rs_irq_close_notify(
    owner: *mut c_void,
    retire: Option<extern "C" fn(*mut c_void)>,
) -> i32 {
    unsafe { close_with_mode(owner, true, retire) }
}

/// Retire a lost device without MMIO masking, after synchronizing its IRQ handlers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nv_rs_irq_close_lost(owner: *mut c_void) -> i32 {
    unsafe { close_with_mode(owner, false, None) }
}

unsafe fn close_with_mode(
    owner: *mut c_void,
    hardware_live: bool,
    retire: Option<extern "C" fn(*mut c_void)>,
) -> i32 {
    let owner = owner.cast::<Owner>();
    if owner.is_null() {
        return -(bindings::EINVAL as i32);
    }
    let result = unsafe { (*owner).quiesce(hardware_live) };
    if result != 0 {
        // Failed masking can leave callbacks live. A runtime worker does
        // not pin the module for itself, so acquire a pin for the retained
        // IRQ owner before returning the error.
        let shared = unsafe { &*owner };
        let guard = shared.lock();
        if shared.pinned.get() {
            return result;
        }
        if unsafe { bindings::try_module_get(&raw mut bindings::__this_module) } {
            shared.pinned.set(true);
            return result;
        }

        // Unload has already started. Stop dispatch and disable the local
        // source before joining and freeing handlers. INTx shares its Linux
        // line with other devices, so disable it at the PCI function instead.
        shared.armed.store(false, Ordering::Relaxed);
        if shared.mode == INTX {
            unsafe { bindings::pci_intx(shared.pdev, 0) };
        } else {
            shared.disable_lines(&guard);
        }
        for i in 0..shared.count {
            unsafe { bindings::synchronize_irq((*shared.vector(i)).irq) };
        }
    }

    let pinned = unsafe { (*owner).pinned.get() };
    unsafe { release_owner_notify(owner, retire) };
    if pinned {
        drop(ModulePin);
    }
    0
}

/// Return the number of allocated vectors.
/// # Safety
/// A non-null owner must be live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nv_rs_irq_vectors(owner: *const c_void) -> u32 {
    unsafe { owner.cast::<Owner>().as_ref() }.map_or(0, |owner| owner.count)
}

/// Return the Linux PCI interrupt mode.
/// # Safety
/// A non-null owner must be live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nv_rs_irq_mode(owner: *const c_void) -> u32 {
    unsafe { owner.cast::<Owner>().as_ref() }.map_or(0, |owner| owner.mode)
}

// Direct same-crate calls to native Rust modules.
#[cfg(nv_rs_unified)]
use crate::pci_adapter_native::nv_rs_pci_device;
#[cfg(nv_rs_unified)]
use crate::pci_adapter_native::nv_rs_pci_put;

// Direct same-crate calls to native Rust modules.
#[cfg(nv_rs_unified)]
use crate::pci_adapter_native::nv_rs_pci_get;
#[cfg(nv_rs_unified)]
use crate::pci_adapter_native::nv_rs_pci_is_removed;

// Standalone FFI declarations for individually compiled oracle and guest modules.
#[cfg(not(nv_rs_unified))]
unsafe extern "C" {
    fn nv_rs_pci_device(pci: *mut c_void) -> *mut c_void;
    fn nv_rs_pci_put(pci: *mut c_void);
    fn nv_rs_pci_get(pci: *mut c_void) -> bool;
    fn nv_rs_pci_is_removed(pci: *mut c_void) -> bool;
}
