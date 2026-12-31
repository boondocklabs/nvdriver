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

#[cfg(nv_rs_unified)]
use crate::pci_adapter_native::IrqPresence;
#[cfg(nv_rs_unified)]
use core::pin::Pin;
#[cfg(nv_rs_unified)]
use kernel::{
    device::Bound as BoundDevice,
    devres::Devres,
    error::Error,
    irq::{Flags, IrqReturn, ThreadedHandler, ThreadedIrqReturn, ThreadedRegistration},
    pci::{Device as PciDevice, IrqType, IrqTypes, IrqVectorRegistration},
    prelude::{pin_data, try_pin_init, InPlaceInit},
};

#[cfg(nv_rs_irq_host)]
#[path = "../../tests/irq-mock/host.rs"]
mod host;
#[cfg(nv_rs_irq_host)]
use host::{bindings, Opaque};
#[cfg(nv_rs_irq_host)]
use host::bindings::{disable_irq_nosync, synchronize_hardirq};
#[cfg(not(nv_rs_irq_host))]
unsafe extern "C" {
    // Linux IRQ helpers for draining only the primary handler.
    fn disable_irq_nosync(irq: u32);
    fn synchronize_hardirq(irq: u32) -> bool;
}
#[cfg(all(nv_rs_irq_host, test))]
#[path = "../../tests/irq-mock/fixture.rs"]
mod fixture;

const MAX_VECTORS: usize = 8;
const MSIX: u32 = 1;
const MSI: u32 = 2;
const INTX: u32 = 4;

#[cfg(nv_rs_unified)]
use crate::irq::{IrqCallbacks as Ops, IrqMask as Mask, IrqThread as Thread, IrqTop as Top};

#[cfg(nv_rs_unified)]
type Retire = fn(*mut c_void);
#[cfg(not(nv_rs_unified))]
type Retire = extern "C" fn(*mut c_void);

#[cfg(not(nv_rs_unified))]
type Mask = unsafe extern "C" fn(*mut c_void) -> i32;
#[cfg(not(nv_rs_unified))]
type Top = unsafe extern "C" fn(*mut c_void, u32) -> u32;
#[cfg(not(nv_rs_unified))]
type Thread = unsafe extern "C" fn(*mut c_void, u32);

#[cfg(not(nv_rs_unified))]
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

#[derive(Clone, Copy)]
struct Dispatch {
    top: Top,
    thread: Thread,
    context: *mut c_void,
}

impl Bound {
    fn mask(self) -> i32 {
        // SAFETY: callbacks are bound only for the life of their context and
        // called from process context under the transition mutex.
        unsafe { (self.mask)(self.context) }
    }

    fn dispatch(self) -> Dispatch {
        Dispatch {
            top: self.top,
            thread: self.thread,
            context: self.context,
        }
    }

    unsafe fn new(ops: *const c_void, context: *mut c_void) -> Option<Self> {
        if ops.is_null() || context.is_null() {
            return None;
        }
        let ops = unsafe { ops.cast::<Ops>().read() };
        #[cfg(nv_rs_unified)]
        return Some(Self {
            mask: ops.mask,
            unmask: ops.unmask,
            top: ops.top,
            thread: ops.thread,
            context,
        });
        #[cfg(not(nv_rs_unified))]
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

#[cfg_attr(nv_rs_unified, repr(C, align(64)))]
struct HotIrq {
    dispatch: UnsafeCell<Option<Dispatch>>,
    #[cfg(nv_rs_unified)]
    presence: IrqPresence,
    #[cfg(not(nv_rs_unified))]
    pci: *mut c_void,
    armed: AtomicBool,
    #[cfg(not(nv_rs_irq_host))]
    top_lock: Opaque<bindings::spinlock_t>,
    #[cfg(nv_rs_irq_host)]
    top_lock: std::sync::Mutex<()>,
}

#[cfg(all(
    nv_rs_unified,
    not(CONFIG_PREEMPT_RT),
    not(CONFIG_DEBUG_SPINLOCK),
    not(CONFIG_DEBUG_LOCK_ALLOC)
))]
const _: () = assert!(core::mem::size_of::<HotIrq>() == 64);

impl HotIrq {
    #[inline]
    fn removed(&self) -> bool {
        #[cfg(nv_rs_unified)]
        return self.presence.removed();
        #[cfg(not(nv_rs_unified))]
        unsafe {
            nv_rs_pci_is_removed(self.pci)
        }
    }
}

#[cfg_attr(nv_rs_unified, pin_data)]
#[derive(Clone, Copy)]
struct Vector {
    hot: *const HotIrq,
    index: u32,
    irq: u32,
}

struct Owner {
    hot: HotIrq,
    pci: PciLease,
    pinned: Cell<bool>,
    pdev: *mut bindings::pci_dev,
    transition: Opaque<bindings::mutex>,
    bound: UnsafeCell<Option<Bound>>,
    count: u32,
    mode: u32,
    lines_enabled: Cell<bool>,
    intx_inhibited: Cell<bool>,
    closing: Cell<bool>,
    all_bank_fail_closed: Cell<bool>,
    mask_required: Cell<bool>,
    bind_cleanup: Cell<bool>,
    #[cfg(not(nv_rs_unified))]
    installed: Cell<u32>,
    vectors: [UnsafeCell<Vector>; MAX_VECTORS],
    #[cfg(not(nv_rs_unified))]
    allocated: Cell<bool>,
    #[cfg(nv_rs_unified)]
    irq_live: Cell<bool>,
    #[cfg(nv_rs_unified)]
    resources: UnsafeCell<Option<Devres<IrqResources>>>,
    #[cfg(nv_rs_unified)]
    retire: UnsafeCell<Option<Retire>>,
}

#[cfg(not(nv_rs_unified))]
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

unsafe fn release_owner_notify(owner: *mut Owner, retire: Option<Retire>) {
    // Join the registered handlers while they may still share this reference.
    let shared = unsafe { &*owner };
    #[cfg(nv_rs_unified)]
    {
        {
            let _guard = shared.lock();
            unsafe { shared.retire.get().write(retire) };
        }
        // If unbind already revoked the resource, Devres waits for that
        // teardown. Either path joins the IRQ handlers before freeing Owner.
        drop(unsafe { (&mut *shared.resources.get()).take() });
        let retire = {
            let _guard = shared.lock();
            unsafe { (&mut *shared.retire.get()).take() }
        };
        if let Some(retire) = retire {
            retire(owner.cast());
        }
    }
    #[cfg(not(nv_rs_unified))]
    {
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

    fn has_lines(&self, _: &Transition<'_>) -> bool {
        #[cfg(nv_rs_unified)]
        return self.irq_live.get();
        #[cfg(not(nv_rs_unified))]
        true
    }

    fn disable_lines(&self, _: &Transition<'_>) {
        if self.lines_enabled.get() {
            for i in 0..self.count {
                unsafe { bindings::disable_irq((*self.vector(i)).irq) };
            }
            self.lines_enabled.set(false);
        }
    }

    fn enable_lines(&self, _: &Transition<'_>) {
        for i in 0..self.count {
            // SAFETY: the transition lock keeps all registered vectors live.
            unsafe { bindings::enable_irq((*self.vector(i)).irq) };
        }
        self.lines_enabled.set(true);
    }

    fn disarm(&self, guard: &Transition<'_>) {
        self.hot.armed.store(false, Ordering::Relaxed);
        self.disable_lines(guard);
        for i in 0..self.count {
            // SAFETY: the transition lock pins the vector through synchronization.
            unsafe { bindings::synchronize_irq((*self.vector(i)).irq) };
        }
    }

    fn inhibit_and_disarm(&self, guard: &Transition<'_>) {
        if self.mode == INTX && !self.intx_inhibited.replace(true) {
            // SAFETY: the PCI lease keeps pdev live. Do not disable a shared line.
            unsafe { bindings::pci_intx(self.pdev, 0) };
        }
        self.disarm(guard);
    }

    fn clear_mask_required(&self, _: &Transition<'_>) {
        self.mask_required.set(false);
        if self.intx_inhibited.get() && !self.removed() {
            // SAFETY: same live lease, after a successful arm or verified mask.
            unsafe { bindings::pci_intx(self.pdev, 1) };
            self.intx_inhibited.set(false);
        }
    }

    fn forget_mask(&self, _: &Transition<'_>) {
        self.all_bank_fail_closed.set(false);
        self.mask_required.set(false);
    }

    fn fail_closed(&self, guard: &Transition<'_>, error: i32, removed_error: i32) -> i32 {
        if self.mode == INTX && !self.intx_inhibited.get() {
            self.inhibit_and_disarm(guard);
        } else if self.hot.armed.load(Ordering::Relaxed) || self.lines_enabled.get() {
            self.disarm(guard);
        }
        if self.removed() {
            self.forget_mask(guard);
            return removed_error;
        }
        self.mask_required.set(true);
        error
    }

    fn finish_mask(&self, guard: &Transition<'_>, hardware_live: bool) -> i32 {
        if !hardware_live || self.removed() {
            self.forget_mask(guard);
        } else if self.all_bank_fail_closed.get() {
            // A stall-only mask cannot prove that the Pascal HUB is silent.
            self.mask_required.set(true);
            return -(bindings::EIO as i32);
        } else {
            self.clear_mask_required(guard);
        }
        0
    }

    fn rollback_quiesce(
        &self,
        guard: &Transition<'_>,
        callback: Bound,
        lines: bool,
        error: i32,
    ) -> i32 {
        // Restore at most twice. A failed first restore gets one more pair of
        // masks around a handler drain. Never leave an unverified source armed.
        for attempt in 0..2 {
            self.hot.armed.store(true, Ordering::Release);
            if lines {
                self.enable_lines(guard);
            }
            // SAFETY: transition pins this immutable binding through the drain.
            let restored = unsafe { (callback.unmask)(callback.context) == 0 };
            if self.removed() {
                self.disarm(guard);
                self.forget_mask(guard);
                return 0;
            }
            if restored {
                return error;
            }
            if attempt != 0 || callback.mask() != 0 && !self.removed() {
                return self.fail_closed(guard, error, 0);
            }
            self.disarm(guard);
            if self.removed() || callback.mask() == 0 {
                return self.finish_mask(guard, true);
            }
            // A failing read may itself have observed hot-unplug.
            if self.removed() {
                self.forget_mask(guard);
                return 0;
            }
        }
        self.fail_closed(guard, error, 0)
    }

    fn mask_and_drain(&self, guard: &Transition<'_>, hardware_live: bool) -> i32 {
        let armed = self.hot.armed.load(Ordering::Relaxed);
        if hardware_live && (armed || self.mask_required.get()) && !self.removed() {
            // SAFETY: transition protects binding, including unbound cold owners.
            let Some(callback) = (unsafe { *self.bound.get() }) else {
                return self.fail_closed(guard, -(bindings::EIO as i32), 0);
            };
            let error = callback.mask();
            if error != 0 && !self.removed() {
                if error == -(bindings::ESTALE as i32) {
                    return self.fail_closed(guard, -(bindings::EIO as i32), 0);
                }
                if !armed {
                    return self.fail_closed(guard, error, 0);
                }
                self.mask_required.set(true);
                return error;
            }
            let lines = self.lines_enabled.get();
            self.disarm(guard);
            if !self.removed() {
                let error = callback.mask();
                if error != 0 && !self.removed() {
                    return if armed {
                        self.rollback_quiesce(guard, callback, lines, error)
                    } else {
                        self.fail_closed(guard, error, 0)
                    };
                }
            }
        } else {
            self.disarm(guard);
        }
        self.finish_mask(guard, hardware_live)
    }

    fn quiesce(&self, hardware_live: bool, closing: bool) -> i32 {
        let guard = self.lock();
        if self.closing.get() {
            return -(bindings::ENODEV as i32);
        }
        let result = if self.has_lines(&guard) {
            self.mask_and_drain(&guard, hardware_live)
        } else {
            0
        };
        if result == 0 && closing {
            self.closing.set(true);
        }
        result
    }
}

impl HotIrq {
    #[inline]
    fn with_top_lock<T>(&self, dispatch: impl FnOnce() -> T) -> T {
        #[cfg(nv_rs_irq_host)]
        let _guard = self.top_lock.lock().unwrap();
        #[cfg(not(nv_rs_irq_host))]
        let flags = self.lock_top();
        let result = dispatch();
        #[cfg(not(nv_rs_irq_host))]
        // SAFETY: matched lock above, same task with no intervening wait.
        unsafe {
            self.unlock_top(flags)
        };
        result
    }

    #[cfg(not(nv_rs_irq_host))]
    fn lock_top(&self) -> usize {
        // SAFETY: the pinned hot state owns an initialized spinlock.
        unsafe { lock_irqsave(self.top_lock.get()) as usize }
    }

    #[cfg(not(nv_rs_irq_host))]
    unsafe fn unlock_top(&self, flags: usize) {
        // SAFETY: matched lock_top call on the same task.
        unsafe { unlock_irqrestore(self.top_lock.get(), flags as _) };
    }
}

#[cfg(nv_rs_unified)]
use crate::thread_state_native::{lock_irqsave, unlock_irqrestore};

#[cfg(nv_rs_irq_guest)]
unsafe extern "C" {
    #[link_name = "nv_rs_thread_lock"]
    fn lock_irqsave(lock: *mut bindings::spinlock_t) -> kernel::ffi::c_ulong;
    #[link_name = "nv_rs_thread_unlock"]
    fn unlock_irqrestore(lock: *mut bindings::spinlock_t, flags: kernel::ffi::c_ulong);
}

#[cfg(not(nv_rs_irq_host))]
pub(crate) unsafe fn nv_rs_irq_top_lock(owner: *mut c_void) -> usize {
    // SAFETY: the caller holds the owner through the matching unlock.
    unsafe { owner.cast::<Owner>().as_ref() }.map_or(0, |irq| irq.hot.lock_top())
}

#[cfg(not(nv_rs_irq_host))]
pub(crate) unsafe fn nv_rs_irq_top_unlock(owner: *mut c_void, flags: usize) {
    // SAFETY: the caller pairs this with nv_rs_irq_top_lock on the same owner.
    if let Some(irq) = unsafe { owner.cast::<Owner>().as_ref() } {
        // SAFETY: matching lock and saved flags supplied by the caller.
        unsafe { irq.hot.unlock_top(flags) };
    }
}

#[cfg(nv_rs_irq_guest)]
#[unsafe(export_name = "nv_rs_irq_top_lock")]
unsafe extern "C" fn guest_top_lock(owner: *mut c_void) -> usize {
    // SAFETY: the isolated test fixture retains the owner across the lock.
    unsafe { nv_rs_irq_top_lock(owner) }
}

#[cfg(nv_rs_irq_guest)]
#[unsafe(export_name = "nv_rs_irq_top_unlock")]
unsafe extern "C" fn guest_top_unlock(owner: *mut c_void, flags: usize) {
    // SAFETY: the isolated test fixture supplies matching owner and flags.
    unsafe { nv_rs_irq_top_unlock(owner, flags) };
}

#[cfg(nv_rs_unified)]
static mut DEFERRED_LOCK: Opaque<bindings::spinlock_t> = Opaque::uninit();

#[cfg(nv_rs_unified)]
pub(crate) unsafe fn init_deferred_lock() {
    // SAFETY: initialized once before any PCI probe, at a permanent address.
    unsafe {
        bindings::__spin_lock_init(
            (&raw mut DEFERRED_LOCK).cast(),
            c"nv_rs_deferred_irq".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
    }
}

#[cfg(nv_rs_unified)]
pub(crate) unsafe fn deferred_irq_lock() -> usize {
    // SAFETY: initialized at module startup and paired by DeferredTableGuard.
    unsafe { lock_irqsave((&raw mut DEFERRED_LOCK).cast()) as usize }
}

#[cfg(nv_rs_unified)]
pub(crate) unsafe fn deferred_irq_unlock(flags: usize) {
    // SAFETY: the caller holds this lock on the acquiring task.
    unsafe { unlock_irqrestore((&raw mut DEFERRED_LOCK).cast(), flags as _) };
}

fn handle_top(vector: &Vector) -> u32 {
    // SAFETY: handler registration pins the hot state.
    let hot = unsafe { &*vector.hot };
    if !hot.armed.load(Ordering::Acquire) || hot.removed() {
        return 0;
    }
    dispatch_top(hot, vector.index)
}

#[inline]
fn dispatch_top(hot: &HotIrq, index: u32) -> u32 {
    hot.with_top_lock(|| {
        // A forced IRQ thread may have passed the initial check before the
        // lost-device path drained this lock. Never touch the device afterward.
        if !hot.armed.load(Ordering::Acquire) || hot.removed() {
            return 0;
        }
        // SAFETY: the binding is immutable once published by the release store.
        let bound = unsafe { (*hot.dispatch.get()).unwrap_unchecked() };
        // SAFETY: the immutable binding remains valid until IRQ synchronization.
        unsafe { (bound.top)(bound.context, index) }
    })
}

fn handle_thread(vector: &Vector) -> bool {
    let hot = unsafe { &*vector.hot };
    if !hot.armed.load(Ordering::Acquire) || hot.removed() {
        return false;
    }
    let bound = unsafe { (*hot.dispatch.get()).unwrap_unchecked() };
    unsafe { (bound.thread)(bound.context, vector.index) };
    true
}

#[cfg(not(nv_rs_unified))]
unsafe extern "C" fn top(_: i32, cookie: *mut c_void) -> bindings::irqreturn_t {
    match handle_top(unsafe { &*cookie.cast::<Vector>() }) {
        1 => bindings::irqreturn::IRQ_HANDLED,
        2 => bindings::irqreturn::IRQ_WAKE_THREAD,
        _ => bindings::irqreturn::IRQ_NONE,
    }
}

#[cfg(not(nv_rs_unified))]
unsafe extern "C" fn thread(_: i32, cookie: *mut c_void) -> bindings::irqreturn_t {
    if handle_thread(unsafe { &*cookie.cast::<Vector>() }) {
        bindings::irqreturn::IRQ_HANDLED
    } else {
        bindings::irqreturn::IRQ_NONE
    }
}

// Registration owns this cookie. Owner is pinned and outlives deregistration.
// Callbacks access Owner's published binding and synchronized state only.
#[cfg(nv_rs_unified)]
unsafe impl Sync for Vector {}
#[cfg(nv_rs_unified)]
unsafe impl Send for Vector {}

#[cfg(nv_rs_unified)]
impl ThreadedHandler for Vector {
    fn handle(&self) -> ThreadedIrqReturn {
        match handle_top(self) {
            1 => ThreadedIrqReturn::Handled,
            2 => ThreadedIrqReturn::WakeThread,
            _ => ThreadedIrqReturn::None,
        }
    }

    fn handle_threaded(&self) -> IrqReturn {
        if handle_thread(self) {
            IrqReturn::Handled
        } else {
            IrqReturn::None
        }
    }
}

#[cfg(nv_rs_unified)]
type Registration = Pin<KBox<ThreadedRegistration<'static, Vector>>>;

#[cfg(nv_rs_unified)]
struct IrqResources {
    owner: *mut Owner,
    handlers: [Option<Registration>; MAX_VECTORS],
    vectors: KBox<IrqVectorRegistration<'static>>,
}

// Device-managed teardown may run on another task. The IRQ owner stays
// allocated until Devres has joined any concurrent release.
#[cfg(nv_rs_unified)]
unsafe impl Send for IrqResources {}

#[cfg(nv_rs_unified)]
impl Drop for IrqResources {
    fn drop(&mut self) {
        let owner = unsafe { &*self.owner };
        let guard = owner.lock();
        if owner.hot.armed.swap(false, Ordering::Relaxed) && owner.mode == INTX {
            // Shared INTx is disabled at its PCI function, not on the shared line.
            unsafe { bindings::pci_intx(owner.pdev, 0) };
        }
        owner.disable_lines(&guard);
        owner.irq_live.set(false);
        for registration in &mut self.handlers {
            drop(registration.take());
        }
        let retire = unsafe { (&mut *owner.retire.get()).take() };
        drop(guard);
        if let Some(retire) = retire {
            retire(self.owner.cast());
        }
        // The vector allocation is dropped after handlers and their context.
    }
}

unsafe fn pci_device(pci: *mut c_void) -> *mut bindings::pci_dev {
    // The PCI lease owns a pci_dev. Its device is the embedded dev member.
    let dev = unsafe { nv_rs_pci_device(pci) }.cast::<bindings::device>();
    #[cfg(not(nv_rs_irq_host))]
    return kernel::container_of!(dev, bindings::pci_dev, dev);
    #[cfg(nv_rs_irq_host)]
    dev.cast()
}

#[cfg(not(nv_rs_unified))]
fn alloc_vectors(pdev: *mut bindings::pci_dev, min: u32, max: u32, flags: u32) -> i32 {
    unsafe { bindings::pci_alloc_irq_vectors_affinity(pdev, min, max, flags, ptr::null_mut()) }
}

#[cfg(not(nv_rs_unified))]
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

#[cfg(nv_rs_unified)]
fn allocate_typed(
    dev: &PciDevice<BoundDevice>,
    allowed: u32,
    max: u32,
    cold: bool,
) -> Result<IrqVectorRegistration<'_>, Error> {
    let routes = [
        (MSIX, IrqType::MsiX, max),
        (MSI, IrqType::Msi, 1),
        (INTX, IrqType::Intx, 1),
    ];
    let mut types = IrqTypes::default();
    for (route, kind, count) in routes {
        if allowed & route == 0 {
            continue;
        }
        if cold {
            let result = dev.alloc_irq_vectors(count, count, IrqTypes::default().with(kind));
            if result.is_ok() || route == INTX {
                return result;
            }
        } else {
            types = types.with(kind);
        }
    }
    if cold {
        return Err(Error::from_errno(-(bindings::EIO as i32)));
    }
    dev.alloc_irq_vectors(1, max, types)
}

#[cfg(nv_rs_unified)]
fn register_typed(
    mut owner: KBox<Owner>,
    dev: &PciDevice<BoundDevice>,
    allowed: u32,
    max: u32,
    cold: bool,
) -> Result<*mut Owner, i32> {
    let vectors = allocate_typed(dev, allowed, max, cold).map_err(|error| error.to_errno())?;
    owner.count = vectors.len() as u32;
    owner.mode = match vectors.irq_type() {
        IrqType::MsiX => MSIX,
        IrqType::Msi => MSI,
        IrqType::Intx => INTX,
    };
    if owner.count > max || (owner.mode == INTX && owner.count != 1) {
        return Err(-(bindings::EINVAL as i32));
    }
    let vectors = KBox::new(vectors, GFP_KERNEL).map_err(|_| -(bindings::ENOMEM as i32))?;
    // The bound-device borrow is erased for Devres storage only. PCI removal
    // cannot finish during setup, and Devres drops the allocation before unbind
    // completes. The boxed vectors stay in place until every handler is freed.
    let vectors = unsafe {
        core::mem::transmute::<KBox<IrqVectorRegistration<'_>>, KBox<IrqVectorRegistration<'static>>>(
            vectors,
        )
    };
    let raw = KBox::into_raw(owner);
    let pending = Pending(raw);
    let owner = unsafe { &*raw };
    let mut resources = IrqResources {
        owner: raw,
        handlers: [const { None }; MAX_VECTORS],
        vectors,
    };
    let vectors = core::ptr::from_ref(&*resources.vectors);
    let flags = if owner.mode == INTX {
        Flags::SHARED
    } else {
        Flags::NO_AUTOEN
    };
    for index in 0..owner.count {
        // The allocation is pinned by its box and only dropped after handlers.
        let request = unsafe { &*vectors }
            .index(index as usize)
            .map_err(|error| error.to_errno())?;
        let request: kernel::irq::IrqRequest<'_> = request.into();
        let vector = Vector {
            hot: &raw const owner.hot,
            index,
            irq: request.irq(),
        };
        unsafe { owner.vector(index).write(vector) };
        let registration = unsafe {
            ThreadedRegistration::new(
                request,
                flags,
                c"nvidia_rs",
                try_pin_init!(Vector { hot: vector.hot, index, irq: vector.irq }? Error),
            )
        };
        let registration =
            KBox::pin_init(registration, GFP_KERNEL).map_err(|error| error.to_errno())?;
        resources.handlers[index as usize] = Some(registration);
    }
    if owner.removed() {
        return Err(-(bindings::ENODEV as i32));
    }
    let resources = Devres::new::<core::convert::Infallible>(dev.as_ref(), resources)
        .map_err(|error| error.to_errno())?;
    // Admission still excludes unbind and the owner has not been published.
    unsafe { owner.resources.get().write(Some(resources)) };
    owner.irq_live.set(true);
    core::mem::forget(pending);
    Ok(raw)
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
        hot: HotIrq {
            dispatch: UnsafeCell::new(bound.map(Bound::dispatch)),
            #[cfg(nv_rs_unified)]
            presence: unsafe { crate::pci_adapter_native::irq_presence(pci) },
            #[cfg(not(nv_rs_unified))]
            pci,
            armed: AtomicBool::new(false),
            #[cfg(not(nv_rs_irq_host))]
            top_lock: Opaque::uninit(),
            #[cfg(nv_rs_irq_host)]
            top_lock: std::sync::Mutex::new(()),
        },
        pci: lease,
        pinned: Cell::new(pinned),
        pdev,
        transition: Opaque::uninit(),
        bound: UnsafeCell::new(bound),
        count: 0,
        mode: 0,
        lines_enabled: Cell::new(false),
        intx_inhibited: Cell::new(false),
        closing: Cell::new(false),
        all_bank_fail_closed: Cell::new(false),
        mask_required: Cell::new(false),
        bind_cleanup: Cell::new(false),
        #[cfg(not(nv_rs_unified))]
        installed: Cell::new(0),
        #[cfg(not(nv_rs_unified))]
        allocated: Cell::new(false),
        #[cfg(nv_rs_unified)]
        irq_live: Cell::new(false),
        #[cfg(nv_rs_unified)]
        resources: UnsafeCell::new(None),
        #[cfg(nv_rs_unified)]
        retire: UnsafeCell::new(None),
        vectors: [const {
            UnsafeCell::new(Vector {
                hot: ptr::null(),
                index: 0,
                irq: 0,
            })
        }; MAX_VECTORS],
    };
    #[cfg(not(nv_rs_irq_host))]
    let Ok(owner) = KBox::new(owner, GFP_KERNEL) else {
        return -(bindings::ENOMEM as i32);
    };
    #[cfg(nv_rs_irq_host)]
    let owner = Box::new(owner);
    // Initialize the lock at its permanent allocation address.
    #[cfg(not(nv_rs_irq_host))]
    unsafe {
        bindings::__spin_lock_init(
            owner.hot.top_lock.get(),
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
    #[cfg(nv_rs_unified)]
    let owner_ptr = match unsafe {
        crate::pci_adapter_native::with_bound_irq_device(pci, |dev| {
            register_typed(owner, dev, allowed, max, cold)
        })
    } {
        Ok(raw) => raw,
        Err(error) => return error,
    };

    #[cfg(not(nv_rs_unified))]
    let owner_ptr = {
        let mut owner = owner;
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
                    hot: &raw const owner_ref.hot,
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
        owner_ptr
    };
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
            pci,
            MSIX | MSI | INTX,
            MAX_VECTORS as u32,
            false,
            false,
            ptr::from_ref(callbacks).cast(),
            context,
            &mut irq,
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
    let guard = owner.lock();
    if owner.closing.get() || !owner.has_lines(&guard) {
        return -(bindings::ENODEV as i32);
    }
    if unsafe { (*owner.bound.get()).is_some() } {
        return -(bindings::EBUSY as i32);
    }
    if owner.removed() {
        return -(bindings::ENODEV as i32);
    }
    let error = bound.mask();
    // A partially applied mask may require a second verified cleanup on close.
    if error == -(bindings::ESTALE as i32) && bound.mask() != 0 {
        // SAFETY: cleanup needs the binding but it must never reach dispatch.
        unsafe { owner.bound.get().write(Some(bound)) };
        owner.bind_cleanup.set(true);
        return owner.fail_closed(&guard, error, -(bindings::ENODEV as i32));
    }
    if error == 0 {
        unsafe {
            owner.bound.get().write(Some(bound));
            owner.hot.dispatch.get().write(Some(bound.dispatch()));
        }
        if !owner.all_bank_fail_closed.get() {
            owner.clear_mask_required(&guard);
        }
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
    // SAFETY: caller retains the live owner across the arm.
    unsafe { arm(owner, None) }
}

/// Select the one-shot unmask only for its matching binding. It must not sleep.
/// # Safety
/// The caller holds the owner alive and supplies callbacks for the same context.
#[cfg(not(nv_rs_irq_guest))]
pub(crate) unsafe fn nv_rs_irq_arm_with(owner: *mut c_void, bound: Mask, unmask: Mask) -> i32 {
    // SAFETY: the caller supplies the matching callbacks and retains the owner.
    unsafe { arm(owner, Some((bound, unmask))) }
}

unsafe fn arm(owner: *mut c_void, once: Option<(Mask, Mask)>) -> i32 {
    // SAFETY: the caller retains any non-null owner.
    let Some(owner) = (unsafe { owner.cast::<Owner>().as_ref() }) else {
        return -(bindings::EINVAL as i32);
    };
    let guard = owner.lock();
    if owner.closing.get() || !owner.has_lines(&guard) {
        return -(bindings::ENODEV as i32);
    }
    if owner.hot.armed.load(Ordering::Relaxed) {
        return -(bindings::EBUSY as i32);
    }
    if owner.bind_cleanup.get() {
        return -(bindings::EOPNOTSUPP as i32);
    }
    // SAFETY: transition excludes concurrent binding changes.
    let Some(bound) = (unsafe { *owner.bound.get() }) else {
        return -(bindings::EOPNOTSUPP as i32);
    };
    if owner.removed() {
        return -(bindings::ENODEV as i32);
    }
    if owner.all_bank_fail_closed.get() {
        return -(bindings::EIO as i32);
    }
    if owner.mode != INTX {
        owner.enable_lines(&guard);
    }
    owner.hot.armed.store(true, Ordering::Release);
    let error = match once {
        Some((expected, unmask)) if core::ptr::fn_addr_eq(bound.unmask, expected) => {
            owner.hot.with_top_lock(|| {
                // SAFETY: the caller promises the one-shot callback matches this binding.
                unsafe { unmask(bound.context) }
            })
        }
        // SAFETY: the transition guard pins the immutable binding.
        _ => unsafe { (bound.unmask)(bound.context) },
    };
    if error == 0 {
        owner.clear_mask_required(&guard);
        return 0;
    }
    let mask_error = bound.mask();
    if mask_error != 0 && !owner.removed() {
        return owner.fail_closed(&guard, mask_error, -(bindings::ENODEV as i32));
    }
    owner.disarm(&guard);
    if !owner.removed() {
        let mask_error = bound.mask();
        if mask_error != 0 && !owner.removed() {
            return owner.fail_closed(&guard, mask_error, -(bindings::ENODEV as i32));
        }
    }
    owner.finish_mask(&guard, true);
    error
}

#[cfg(not(nv_rs_irq_guest))]
pub(crate) unsafe fn nv_rs_irq_fail_closed(owner: *mut c_void) -> i32 {
    // SAFETY: caller retains the owner across the transition.
    let Some(owner) = (unsafe { owner.cast::<Owner>().as_ref() }) else {
        return -(bindings::EINVAL as i32);
    };
    let guard = owner.lock();
    if owner.closing.get() || !owner.has_lines(&guard) {
        return -(bindings::ENODEV as i32);
    }
    if !owner.removed() {
        owner.all_bank_fail_closed.set(true);
    }
    owner.fail_closed(&guard, -(bindings::EIO as i32), -(bindings::ENODEV as i32))
}

#[cfg(not(nv_rs_irq_guest))]
pub(crate) unsafe fn irq_clear_all_bank_fail_closed(owner: *mut c_void) {
    // SAFETY: caller verified all banks masked and retains the owner.
    if let Some(owner) = unsafe { owner.cast::<Owner>().as_ref() } {
        let _guard = owner.lock();
        owner.all_bank_fail_closed.set(false);
    }
}

#[cfg(not(nv_rs_irq_guest))]
pub(crate) unsafe fn irq_is_all_bank_fail_closed(owner: *mut c_void) -> bool {
    // SAFETY: caller retains any non-null owner for this query.
    unsafe { owner.cast::<Owner>().as_ref() }.is_some_and(|owner| {
        let _guard = owner.lock();
        owner.all_bank_fail_closed.get()
    })
}

/// Mask and synchronize every vector.
/// # Safety
/// A non-null owner must be live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nv_rs_irq_quiesce(owner: *mut c_void) -> i32 {
    unsafe { owner.cast::<Owner>().as_ref() }.map_or(-(bindings::EINVAL as i32), |owner| {
        owner.quiesce(true, false)
    })
}

/// Drain primary callbacks before D3hot without joining secondary IRQ threads.
///
/// # Safety
/// The caller retains the lost owner and serializes against full quiesce and
/// teardown. Close it later, outside locks acquired by the secondary thread.
pub(crate) unsafe fn quiesce_hardirq_lost(owner: *mut c_void) -> i32 {
    // SAFETY: the caller retains any non-null owner.
    let Some(owner) = (unsafe { owner.cast::<Owner>().as_ref() }) else {
        return -(bindings::EINVAL as i32);
    };
    let guard = owner.lock();
    if owner.closing.get() {
        return -(bindings::ENODEV as i32);
    }
    if !owner.has_lines(&guard) {
        return 0;
    }
    owner.hot.with_top_lock(|| owner.hot.armed.store(false, Ordering::Release));
    if owner.lines_enabled.replace(false) {
        for i in 0..owner.count {
            // SAFETY: the transition lock pins these dedicated MSI/MSI-X lines.
            unsafe { disable_irq_nosync((*owner.vector(i)).irq) };
        }
    }
    for i in 0..owner.count {
        // SAFETY: all vectors remain registered until the lock is released.
        // A false return only means a secondary thread is still running.
        unsafe { synchronize_hardirq((*owner.vector(i)).irq) };
    }
    0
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
pub unsafe extern "C" fn nv_rs_irq_close_notify(owner: *mut c_void, retire: Option<Retire>) -> i32 {
    unsafe { close_with_mode(owner, true, retire) }
}

/// Retire a lost device without MMIO masking, after synchronizing its IRQ handlers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nv_rs_irq_close_lost(owner: *mut c_void) -> i32 {
    unsafe { close_with_mode(owner, false, None) }
}

unsafe fn close_with_mode(owner: *mut c_void, hardware_live: bool, retire: Option<Retire>) -> i32 {
    let owner = owner.cast::<Owner>();
    if owner.is_null() {
        return -(bindings::EINVAL as i32);
    }
    let result = unsafe { (*owner).quiesce(hardware_live, true) };
    if result != 0 {
        // Failed masking can leave callbacks live. A runtime worker does
        // not pin the module for itself, so acquire a pin for the retained
        // IRQ owner before returning the error.
        let shared = unsafe { &*owner };
        let guard = shared.lock();
        if shared.closing.get() {
            return -(bindings::ENODEV as i32);
        }
        if shared.has_lines(&guard) {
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
            shared.inhibit_and_disarm(&guard);
            shared.closing.set(true);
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
