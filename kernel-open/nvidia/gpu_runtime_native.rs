// SPDX-License-Identifier: MIT

//! GPU runtime worker, request completions, and shutdown.

use super::*;
#[cfg(nv_rs_unified)]
use crate::rmapi_ioctl_native::rmapi_bar1_dynamic as bar1;
use core::sync::atomic::AtomicI32;

const ENOSPC: i32 = -(bindings::ENOSPC as i32);
const ENOSYS: i32 = -(bindings::ENOSYS as i32);
const EINPROGRESS: i32 = -(bindings::EINPROGRESS as i32);
const ETIMEDOUT: i32 = -(bindings::ETIMEDOUT as i32);

#[repr(u32)]
enum GrResetState {
    Idle,
    Pending,
    Running,
    Preparing,
}

use GrResetState::{Idle, Pending, Preparing, Running};

unsafe extern "C" {
    fn nv_rs_pci_is_pm_resuming_current(pci: *mut c_void) -> bool;
    fn nv_rs_pci_is_pm_resume_caller(pci: *mut c_void) -> bool;
    fn nv_rs_pci_is_suspended(pci: *mut c_void) -> bool;
    fn nv_rs_pci_pm_resume_set_rt_task(pci: *mut c_void, task: *mut c_void);
    fn nv_rs_gpu_pm_is_suspended(gpu: *mut c_void) -> bool;
    fn nv_rs_gpu_pm_is_runtime_suspended(gpu: *mut c_void) -> bool;
    fn nv_rs_pci_call_unless_suspend_revoked(
        pci: *mut c_void,
        callback: Option<unsafe extern "C" fn(*mut c_void)>,
        context: *mut c_void,
    ) -> i32;
}

unsafe extern "C" fn publish_ready(context: *mut c_void) {
    let owner = unsafe { &*context.cast::<Owner>() };
    let runtime = &owner.runtime;
    if !runtime.parked.swap(true, Ordering::AcqRel) {
        #[cfg(all(nv_rs_unified, CONFIG_HWMON))]
        if !runtime.blocks_open() {
            // SAFETY: the PCI lease guards readiness against concurrent AER.
            unsafe { crate::hwmon_native::worker_ready(nv_rs_pci_device(owner.pci).cast()) };
        }
        runtime.error.store(0, Ordering::Relaxed);
        unsafe { bindings::complete(runtime.ready.get()) };
    }
}

/// Protected by the GR publication spinlock. A timed-out caller can leave
/// work queued or in flight. Never replace a worker's snapshot with new words,
/// or let its completion satisfy a later caller. Zero is the initial state.
#[derive(Default)]
struct HshubState {
    pending: u64,
    claimed: u64,
    done: u64,
    queued: [u32; 4],
    active: [u32; 4],
    rc: i32,
}

impl HshubState {
    fn submit(&mut self, words: [u32; 4]) -> (u64, u64) {
        self.pending += 1;
        self.queued = words;
        self.rc = EIO;
        (self.pending, self.done)
    }

    fn claim(&mut self) -> bool {
        if self.claimed != 0 || self.pending == self.done {
            return false;
        }
        self.claimed = self.pending;
        self.active = self.queued;
        true
    }

    fn finish(&mut self, rc: i32) -> bool {
        if self.claimed == 0 {
            return false;
        }
        self.done = self.claimed;
        self.claimed = 0;
        self.rc = rc;
        self.done == self.pending
    }
}

pub(super) struct Runtime {
    pub(super) lock: Opaque<bindings::mutex>,
    ready: Opaque<bindings::completion>,
    stopped: Opaque<bindings::completion>,
    gr_done: Opaque<bindings::completion>,
    hshub_done: Opaque<bindings::completion>,
    wait: WaitQueue,
    starting: AtomicU32,
    task: AtomicPtr<bindings::task_struct>,
    started: AtomicBool,
    parked: AtomicBool,
    short_wait: AtomicBool,
    pub(super) pm_parked: AtomicBool,
    stop_requested: AtomicBool,
    stopping: AtomicBool,
    aer: AtomicBool,
    aer_drained: AtomicBool,
    #[cfg(nv_rs_unified)]
    minor: AtomicI32,
    #[cfg(nv_rs_unified)]
    ticket: core::sync::atomic::AtomicU64,
    #[cfg(nv_rs_unified)]
    bar1_bytes: core::sync::atomic::AtomicU64,
    resume_pending: AtomicBool,
    restoring: AtomicU32,
    restore_wait: WaitQueue,
    gr_request_lock: Opaque<bindings::mutex>,
    gr_publish_lock: Opaque<bindings::spinlock_t>,
    gr_state: AtomicU32,
    hshub_request_lock: Opaque<bindings::mutex>,
    hshub: UnsafeCell<HshubState>,
    gr_rc: AtomicI32,
    error: AtomicI32,
}

impl Runtime {
    pub(super) fn blocks_open(&self) -> bool {
        self.stopping.load(Ordering::Acquire) || self.aer.load(Ordering::Acquire)
    }

    pub(super) fn started(&self) -> bool {
        self.started.load(Ordering::Acquire)
    }

    pub(super) fn has_task(&self) -> bool {
        !self.task.load(Ordering::Acquire).is_null()
    }

    pub(super) unsafe fn init_gr_reset(&self) {
        #[cfg(nv_rs_unified)]
        self.minor.store(-1, Ordering::Relaxed);
        // SAFETY: the zeroed owner is pinned and has not been published.
        unsafe {
            bindings::__mutex_init(
                self.gr_request_lock.get(),
                c"nv_rs_gr_request".as_ptr().cast(),
                static_lock_class!().as_ptr(),
            );
            bindings::__mutex_init(
                self.hshub_request_lock.get(),
                c"nv_rs_hshub_request".as_ptr().cast(),
                static_lock_class!().as_ptr(),
            );
            // A timed-out request can outlast a runtime restart.
            init_completion(self.hshub_done.get());
            self.restore_wait.init(
                c"nv_rs_runtime_restore".as_ptr().cast(), static_lock_class!().as_ptr(),
            );
            bindings::__spin_lock_init(
                self.gr_publish_lock.get(),
                c"nv_rs_gr_publish".as_ptr().cast(),
                static_lock_class!().as_ptr(),
            );
        }
    }

    pub(super) unsafe fn destroy_gr_reset(&self) {
        // SAFETY: the runtime and its callers have drained.
        unsafe {
            bindings::mutex_destroy(self.hshub_request_lock.get());
            bindings::mutex_destroy(self.gr_request_lock.get());
        }
    }

    fn with_gr_publication<T>(&self, operation: impl FnOnce() -> T) -> T {
        let lock = self.gr_publish_lock.get();
        let flags = unsafe { crate::thread_state_native::lock_irqsave(lock) };
        let result = operation();
        unsafe { crate::thread_state_native::unlock_irqrestore(lock, flags) };
        result
    }

    fn with_hshub<T>(&self, operation: impl FnOnce(&mut HshubState) -> T) -> T {
        self.with_gr_publication(|| {
            // SAFETY: the publication lock serializes all access to hshub.
            operation(unsafe { &mut *self.hshub.get() })
        })
    }

    fn reset(&self) {
        unsafe {
            init_completion(self.ready.get());
            init_completion(self.stopped.get());
            init_completion(self.gr_done.get());
        }
        self.wait.init(
            c"nv_rs_runtime_wait".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
        self.parked.store(false, Ordering::Relaxed);
        self.stop_requested.store(false, Ordering::Relaxed);
        self.short_wait.store(false, Ordering::Relaxed);
        self.gr_state.store(Idle as u32, Ordering::Relaxed);
        self.gr_rc.store(0, Ordering::Relaxed);
        self.error.store(0, Ordering::Relaxed);
        #[cfg(nv_rs_unified)]
        {
            self.ticket.store(0, Ordering::Relaxed);
            self.bar1_bytes.store(u64::MAX, Ordering::Release);
        }
    }
}

struct RuntimeOwners {
    lock: Opaque<bindings::mutex>,
    slots: UnsafeCell<[*mut Owner; 32]>,
}

// Slots are accessed only with the registry mutex held.
unsafe impl Sync for RuntimeOwners {}

static OWNERS: RuntimeOwners = RuntimeOwners {
    lock: Opaque::uninit(),
    slots: UnsafeCell::new([ptr::null_mut(); 32]),
};

pub(super) fn init_globals() {
    unsafe {
        bindings::__mutex_init(
            OWNERS.lock.get(),
            c"nv_rs_runtime_owners".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        )
    };
}

fn register_owner(owner: *mut Owner) -> Option<i32> {
    let _lock = MutexGuard::lock(OWNERS.lock.get());
    let slots = unsafe { &mut *OWNERS.slots.get() };
    let slot = slots
        .iter()
        .position(|entry| *entry == owner)
        .or_else(|| slots.iter().position(|entry| entry.is_null()))?;
    *slots.get_mut(slot)? = owner;
    Some(slot as i32)
}

#[cfg(nv_rs_unified)]
impl Owner {
    /// The registry assigns a unique, nonzero generation to each PCI binding.
    pub(crate) fn session_id(&self) -> u64 {
        // SAFETY: the key is immutable from publication through retirement.
        unsafe { (*self.key.get()).generation() }
    }

    pub(crate) fn set_rm_minor(&self, minor: i32) {
        self.runtime.minor.store(minor, Ordering::Release);
    }

    pub(crate) fn worker_state(&self) -> &'static core::ffi::CStr {
        let r = &self.runtime;
        if r.stopping.load(Ordering::Acquire) { c"stopping" }
        else if r.starting.load(Ordering::Acquire) != 0 { c"starting" }
        else if r.started() { c"started" } else { c"stopped" }
    }

    pub(crate) fn recovering(&self) -> bool {
        self.runtime.aer.load(Ordering::Acquire)
    }

    pub(crate) fn close_access(&self) {
        // SAFETY: the driver pins the owner and its lease through AER.
        unsafe { crate::pci_adapter_native::close_access(self.pci) };
    }

    pub(crate) fn access_closed(&self) -> bool {
        // SAFETY: the driver pins the owner and its lease through AER.
        unsafe { crate::pci_adapter_native::nv_rs_pci_is_removed(self.pci) }
    }

    fn saved_ready(&self) -> bool {
        let gpu = self.gpu.cast::<crate::gpu::KernelGpu>();
        // SAFETY: the PCI owner pins its GPU for the lifetime of the sysfs read.
        self.runtime.started() && !self.runtime.blocks_open()
            && self.runtime.starting.load(Ordering::Acquire) == 0
            && unsafe {
                !crate::gpu::nv_rs_gpu_pm_is_suspended(gpu)
                    && !crate::gpu::nv_rs_gpu_pm_is_runtime_suspended(gpu)
                    && !crate::gpu::nv_rs_gpu_pm_has_resume_failed(gpu)
            }
    }

    fn saved_read<T>(&self, read: impl FnOnce() -> Option<T>) -> Option<T> {
        if !self.saved_ready() { return None; }
        let sample = read()?;
        core::sync::atomic::fence(Ordering::Acquire);
        self.saved_ready().then_some(sample)
    }

    pub(crate) fn client_vram(&self) -> Option<crate::nv_rs_core::rmapi::memory::ClientVramSnapshot> {
        self.saved_read(|| {
            let minor = u32::try_from(self.runtime.minor.load(Ordering::Acquire)).ok()?;
            crate::rmapi_node::client_vram_snapshot(minor, self.session_id())
        })
    }

    pub(crate) fn bar1_static_bytes(&self) -> Option<u64> {
        self.saved_read(|| {
            let value = self.runtime.bar1_bytes.load(Ordering::Acquire);
            (value != u64::MAX).then_some(value)
        })
    }
}

// The same owner may restart repeatedly. A publication from an earlier BAR1
// session must never overwrite its successor. Serialize tickets with removal.
#[cfg(nv_rs_unified)]
pub(crate) unsafe fn nv_rs_runtime_bar1_sample_begin(pci: *mut c_void) -> u64 {
    use core::sync::atomic::AtomicU64;
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let current = kernel::task::Task::current_raw();
    let _lock = MutexGuard::lock(OWNERS.lock.get());
    // SAFETY: unregister_owner uses the same lock before releasing the worker.
    for raw in unsafe { &*OWNERS.slots.get() } {
        // SAFETY: runtime owners remain pinned while registered.
        let Some(owner) = (unsafe { raw.as_ref() }) else { continue };
        if owner.pci != pci || owner.runtime.task.load(Ordering::Acquire) != current { continue; }
        let ticket = NEXT.fetch_add(1, Ordering::Relaxed);
        owner.runtime.bar1_bytes.store(u64::MAX, Ordering::Release);
        owner.runtime.ticket.store(ticket, Ordering::Relaxed);
        return ticket;
    }
    0
}

#[cfg(nv_rs_unified)]
fn update_bar1_sample(ticket: u64, bytes: Option<u64>) {
    if ticket == 0 { return; }
    let _lock = MutexGuard::lock(OWNERS.lock.get());
    // SAFETY: the registry mutex pins every registered runtime owner.
    for raw in unsafe { &*OWNERS.slots.get() } {
        // SAFETY: unregister_owner cannot remove a slot until we return.
        let Some(owner) = (unsafe { raw.as_ref() }) else { continue };
        if owner.runtime.ticket.load(Ordering::Relaxed) == ticket {
            owner.runtime.bar1_bytes.store(bytes.unwrap_or(u64::MAX), Ordering::Release);
            if bytes.is_none() {
                owner.runtime.ticket.store(0, Ordering::Relaxed);
            }
            break;
        }
    }
}

#[cfg(nv_rs_unified)]
pub(crate) fn nv_rs_runtime_bar1_sample_publish(ticket: u64, bytes: u64) {
    update_bar1_sample(ticket, Some(bytes));
}

#[cfg(nv_rs_unified)]
pub(crate) fn nv_rs_runtime_bar1_sample_retire(ticket: u64) {
    update_bar1_sample(ticket, None);
}

fn unregister_owner(owner: *mut Owner) {
    let _lock = MutexGuard::lock(OWNERS.lock.get());
    let slots = unsafe { &mut *OWNERS.slots.get() };
    if let Some(slot) = slots.iter_mut().find(|entry| **entry == owner) {
        *slot = ptr::null_mut();
    }
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_is_runtime_kthread() -> bool {
    let current = kernel::task::Task::current_raw();
    let _lock = MutexGuard::lock(OWNERS.lock.get());
    unsafe { &*OWNERS.slots.get() }.iter().any(|raw| unsafe {
        raw.as_ref().is_some_and(|owner| owner.runtime.task.load(Ordering::Acquire) == current)
    })
}

fn find_owner(pci: *mut c_void) -> *mut Owner {
    let _lock = MutexGuard::lock(OWNERS.lock.get());
    let slots = unsafe { &*OWNERS.slots.get() };
    for &raw in slots {
        if let Some(owner) = unsafe { raw.as_ref() } {
            if owner.pci == pci {
                return raw;
            }
        }
    }
    ptr::null_mut()
}

// The requester may hold the RM lock needed by teardown. Do not wait for
// its timeout. Every publisher rechecks stop_requested under this same lock.
fn refuse_requests(runtime: &Runtime) {
    runtime.with_hshub(|state| {
        runtime.stop_requested.store(true, Ordering::Release);
        if runtime.gr_state.compare_exchange(
            Pending as u32, Running as u32, Ordering::AcqRel, Ordering::Acquire,
        ).is_ok() {
            complete_gr_locked(runtime, ENODEV);
        }
        if state.claim() {
            complete_hshub_locked(runtime, state, ENODEV);
        }
    });
}

unsafe extern "C" fn worker(data: *mut c_void) -> i32 {
    let raw = data.cast::<Owner>();
    let owner = unsafe { &*raw };
    let runtime = &owner.runtime;
    #[cfg(all(nv_rs_unified, CONFIG_HWMON))]
    // SAFETY: this worker pins the PCI owner until the session closes.
    let device = unsafe { nv_rs_pci_device(owner.pci).cast::<bindings::device>() };
    #[cfg(all(nv_rs_unified, CONFIG_HWMON))]
    // SAFETY: the PCI lease pins the device. Slot updates do not sleep.
    unsafe {
        crate::pci_adapter_native::while_operational(owner.pci, || {
            crate::hwmon_native::worker_session_open(device);
            if runtime.blocks_open() { crate::hwmon_native::worker_stop(device); }
        });
    }
    let rc = unsafe { nv_rs_gpu_first_open(owner.key.get()) };
    #[cfg(all(nv_rs_unified, CONFIG_HWMON))]
    // SAFETY: the worker still retains this binding during teardown.
    unsafe { crate::hwmon_native::worker_stop(device) };
    runtime.error.store(rc, Ordering::Release);
    if !runtime.parked.load(Ordering::Acquire) {
        runtime
            .error
            .store(if rc == 0 { EIO } else { rc }, Ordering::Relaxed);
        unsafe { bindings::complete(runtime.ready.get()) };
    }
    refuse_requests(runtime);
    unregister_owner(raw);
    runtime.task.store(ptr::null_mut(), Ordering::Release);
    // Signal retirement from kernel text so unload cannot race the worker's return.
    unsafe { bindings::kthread_complete_and_exit(runtime.stopped.get(), 0) }
}

unsafe fn init_completion(completion: *mut bindings::completion) {
    unsafe {
        (*completion).done = 0;
        bindings::__init_swait_queue_head(
            &raw mut (*completion).wait,
            c"nv_rs_completion".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
    }
}

fn timeout(ms: u32) -> c_ulong {
    unsafe { bindings::__msecs_to_jiffies(ms) }
}

/// Only the current runtime worker can change its polling period.
pub(crate) fn set_short_wait(pci: *mut c_void, fast: bool) {
    // SAFETY: the worker retains the owner throughout the parked runtime.
    let Some(owner) = (unsafe { find_owner(pci).as_ref() }) else { return };
    if owner.runtime.task.load(Ordering::Acquire) == kernel::task::Task::current_raw() {
        owner.runtime.short_wait.store(fast, Ordering::Relaxed);
    }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_runtime_park_wait(pci: *mut c_void) -> i32 {
    let raw = find_owner(pci);
    let publish = |ready: bool| {
        #[cfg(nv_rs_unified)]
        // SAFETY: the runtime worker pins raw. Direct opens only test admission.
        unsafe {
            crate::pci_adapter_native::while_operational(pci, || {
                if ready { publish_ready(raw.cast()) }
            })
        }
        #[cfg(not(nv_rs_unified))]
        unsafe { nv_rs_pci_call_unless_suspend_revoked(pci, ready.then_some(publish_ready), raw.cast()) }
    };
    let Some(owner) = (unsafe { raw.as_ref() }) else { return publish(false) };
    let runtime = &owner.runtime;
    if runtime.task.load(Ordering::Acquire) != kernel::task::Task::current_raw() {
        return publish(false);
    }
    if !runtime.parked.load(Ordering::Acquire) {
        let ready = publish(true);
        if ready != 0 { return ready }
        super::nv_rs_rm_api_unlock();
        #[cfg(nv_rs_unified)]
        if crate::pci_adapter_native::rtd3::delay().is_some() {
            runtime.pm_parked.store(true, Ordering::Release);
            unsafe { crate::pci_adapter_native::rtd3::park(pci.cast()) };
        }
    }
    let period = if runtime.short_wait.load(Ordering::Relaxed) { 50 } else { 200 };
    runtime.wait.wait(timeout(period) as kernel::ffi::c_long, bindings::TASK_IDLE, || {
        runtime.stop_requested.load(Ordering::Acquire)
            || runtime.gr_state.load(Ordering::Acquire) == Pending as u32
            || runtime.with_hshub(|state| state.pending != state.done)
    });
    if runtime.stop_requested.load(Ordering::Acquire) {
        refuse_requests(runtime);
        #[cfg(nv_rs_unified)]
        if runtime.pm_parked.load(Ordering::Acquire) {
            unsafe { crate::pci_adapter_native::rtd3::unpark(pci.cast()) };
            runtime.pm_parked.store(false, Ordering::Release);
        }
        super::nv_rs_rm_api_lock();
        return 0;
    }
    if runtime
        .gr_state
        .compare_exchange(Pending as u32, Running as u32, Ordering::AcqRel, Ordering::Acquire)
        .is_ok()
    {
        return 1;
    }
    if runtime.with_hshub(|state| !runtime.stop_requested.load(Ordering::Acquire) && state.claim()) {
        return 3;
    }
    2
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_runtime_park(pci: *mut c_void) -> i32 {
    loop {
        match unsafe { nv_rs_runtime_park_wait(pci) } {
            event if event <= 0 => return event,
            1 => unsafe { nv_rs_runtime_gr_reset_complete(pci, ENOSYS) },
            3 => unsafe { nv_rs_runtime_hshub_complete(pci, ENOSYS) },
            _ => (),
        }
    }
}

/// The runtime worker retains the PCI owner until it returns from park.
pub(crate) fn hshub_args(pci: *mut crate::pci_adapter_native::Lease) -> Option<[u32; 4]> {
    // SAFETY: read under the registry lock so a disappearing owner cannot escape it.
    let _lock = MutexGuard::lock(OWNERS.lock.get());
    // SAFETY: the registry lock protects the slot and owner lifetime.
    let slots = unsafe { &*OWNERS.slots.get() };
    slots.iter().find_map(|raw| {
        // SAFETY: this slot cannot be unregistered under the registry lock.
        let owner = unsafe { raw.as_ref() }?;
        if owner.pci != pci.cast() {
            return None;
        }
        owner.runtime.with_hshub(|state| (state.claimed != 0).then_some(state.active))
    })
}

/// # Safety
/// The caller holds the RM API lock, keeping the runtime owner alive during the request.
pub(crate) unsafe fn request_hshub_update(
    pci: *mut crate::pci_adapter_native::Lease,
    words: [u32; 4],
) -> Result<(), i32> {
    // SAFETY: the caller pins the runtime owner through this request.
    let owner = unsafe { find_owner(pci.cast()).as_ref() }.ok_or(ENODEV)?;
    let runtime = &owner.runtime;
    let available = || runtime.parked.load(Ordering::Acquire) && !runtime.stop_requested.load(Ordering::Acquire);
    if !available() {
        return Err(ENODEV);
    }
    let _request = MutexGuard::lock(runtime.hshub_request_lock.get());
    let (seq, previous) = runtime.with_hshub(|state| {
        if !available() {
            return Err(ENODEV);
        }
        // SAFETY: no other waiter holds the requester mutex, and publication
        // excludes the worker from signaling the previous completion.
        unsafe { ptr::addr_of_mut!((*runtime.hshub_done.get()).done).write_volatile(0) };
        Ok(state.submit(words))
    })?;
    runtime.wait.wake(1);
    let wait_done = || {
        // SAFETY: the owner pins the initialized completion for the entire wait.
        if unsafe { bindings::wait_for_completion_timeout(runtime.hshub_done.get(), timeout(5000)) } != 0 {
            return true;
        }
        #[cfg(nv_rs_unified)]
        crate::trace_native::nv_rs_trace_failure(crate::trace::Failure::Hshub, i64::from(ETIMEDOUT), 5000);
        false
    };
    let mut unfinished = EIO;
    if !wait_done() {
        // Leave the newest update queued, even when neither it nor an earlier
        // request made progress. A running worker gets one more bounded wait.
        let in_flight = runtime.with_hshub(|state| {
            if state.done < seq && state.claimed == 0 && state.done == previous {
                Err(ETIMEDOUT)
            } else {
                Ok(state.done < seq)
            }
        })?;
        if in_flight && !wait_done() {
            unfinished = EINPROGRESS;
        }
    }
    runtime.with_hshub(|state| {
        if state.done < seq {
            Err(unfinished)
        } else if state.rc != 0 {
            Err(state.rc)
        } else {
            Ok(())
        }
    })
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_runtime_request_gr_reset(pci: *mut c_void) -> i32 {
    let Some(owner) = (unsafe { find_owner(pci).as_ref() }) else {
        return ENODEV;
    };
    let runtime = &owner.runtime;
    if !runtime.parked.load(Ordering::Acquire) || runtime.stop_requested.load(Ordering::Acquire) {
        return ENODEV;
    }
    let Some(_request) = MutexGuard::try_lock(runtime.gr_request_lock.get()) else {
        return EBUSY;
    };
    let queued = runtime.with_gr_publication(|| {
        if runtime.stop_requested.load(Ordering::Acquire) {
            return ENODEV;
        }
        if runtime
            .gr_state
            .compare_exchange(Idle as u32, Preparing as u32, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return EBUSY;
        }
        // The worker cannot claim the slot until the completion is reinitialized.
        unsafe { ptr::addr_of_mut!((*runtime.gr_done.get()).done).write_volatile(0) };
        runtime.gr_rc.store(EIO, Ordering::Relaxed);
        runtime.gr_state.store(Pending as u32, Ordering::Release);
        0
    });
    if queued != 0 {
        return queued;
    }

    runtime.wait.wake(1);
    let wait_done = || unsafe {
        bindings::wait_for_completion_timeout(runtime.gr_done.get(), timeout(5000)) != 0
    };
    if !wait_done() {
        #[cfg(nv_rs_unified)]
        crate::trace_native::nv_rs_trace_failure(crate::trace::Failure::GrReset, i64::from(ETIMEDOUT), 5000);
        // Cancel only unclaimed work. A worker already running must publish
        // completion before the slot can be used for a subsequent request.
        if runtime
            .gr_state
            .compare_exchange(Pending as u32, Idle as u32, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            return ETIMEDOUT;
        }
        if !wait_done() {
            #[cfg(nv_rs_unified)]
            crate::trace_native::nv_rs_trace_failure(crate::trace::Failure::GrResetFinish, i64::from(ETIMEDOUT), 5000);
            return EINPROGRESS;
        }
    }
    runtime.with_gr_publication(|| runtime.gr_rc.load(Ordering::Relaxed))
}

pub(crate) fn gr_reset_in_flight(pci: *mut crate::pci_adapter_native::Lease) -> bool {
    // Read the state while the registry pins the owner against unregistration.
    let _lock = MutexGuard::lock(OWNERS.lock.get());
    let slots = unsafe { &*OWNERS.slots.get() };
    slots.iter().any(|raw| {
        unsafe { raw.as_ref() }.is_some_and(|owner| {
            owner.pci == pci.cast() && owner.runtime.gr_state.load(Ordering::Acquire) != Idle as u32
        })
    })
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_runtime_hshub_complete(pci: *mut c_void, rc: i32) {
    if let Some(owner) = unsafe { find_owner(pci).as_ref() } {
        owner.runtime.with_hshub(|state| complete_hshub_locked(&owner.runtime, state, rc));
    }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_runtime_gr_reset_complete(pci: *mut c_void, rc: i32) {
    if let Some(owner) = unsafe { find_owner(pci).as_ref() } {
        let runtime = &owner.runtime;
        runtime.with_gr_publication(|| complete_gr_locked(runtime, rc));
    }
}

// The completion and return to Idle must remain atomic w.r.t. new requests.
fn complete_gr_locked(runtime: &Runtime, rc: i32) {
    runtime.gr_rc.store(rc, Ordering::Relaxed);
    unsafe { bindings::complete(runtime.gr_done.get()) };
    runtime.gr_state.store(Idle as u32, Ordering::Release);
}

fn complete_hshub_locked(runtime: &Runtime, state: &mut HshubState, rc: i32) {
    if state.finish(rc) {
        // SAFETY: publication excludes reinitialization until after this wake.
        unsafe { bindings::complete(runtime.hshub_done.get()) };
    }
}

unsafe extern "C" {
    fn nv_rs_pci_power_get(pci: *mut c_void) -> i32;
    fn nv_rs_pci_power_put(pci: *mut c_void);
}

struct PowerLease(*mut c_void);

impl Drop for PowerLease {
    fn drop(&mut self) {
        unsafe {
            nv_rs_pci_power_put(self.0);
            nv_rs_pci_put(self.0);
        }
    }
}

fn start(raw: *mut Owner, runtime: &Runtime) -> i32 {
    runtime.reset();
    let Some(slot) = register_owner(raw) else {
        return ENOSPC;
    };
    let task = unsafe {
        bindings::kthread_create_on_node(
            Some(worker),
            raw.cast(),
            -1,
            c"nvidia_rs_rt%d".as_ptr().cast(),
            slot,
        )
    };
    let encoded = task as isize;
    if (-4095..0).contains(&encoded) {
        unregister_owner(raw);
        return encoded as i32;
    }
    runtime.task.store(task, Ordering::Release);
    let pci = unsafe { (*raw).pci };
    let pm_resuming = unsafe { nv_rs_pci_is_pm_resuming_current(pci) };
    if pm_resuming { unsafe { nv_rs_pci_pm_resume_set_rt_task(pci, task.cast()) } };
    unsafe {
        bindings::wake_up_process(task);
        bindings::wait_for_completion(runtime.ready.get());
    }
    if pm_resuming { unsafe { nv_rs_pci_pm_resume_set_rt_task(pci, ptr::null_mut()) } };
    let rc = runtime.error.load(Ordering::Relaxed);
    if rc != 0 {
        unsafe { bindings::wait_for_completion(runtime.stopped.get()) };
    } else {
        runtime.started.store(true, Ordering::Release);
    }
    rc
}

impl Owner {
    pub(crate) fn set_aer_drained(&self, drained: bool) {
        self.runtime.aer_drained.store(drained, Ordering::Release);
    }

    pub(crate) fn aer_drained(&self) -> bool {
        self.runtime.aer_drained.load(Ordering::Acquire)
    }

    pub(crate) fn queue_modeset_resume(&self) {
        self.runtime.resume_pending.store(true, Ordering::Release);
    }

    pub(crate) fn take_modeset_resume(&self) -> bool {
        self.runtime.resume_pending.swap(false, Ordering::AcqRel)
    }

    #[cfg(nv_rs_unified)]
    fn lost_verified(&self, gpu_id: u32) -> bool {
        // SAFETY: runtime_start holds this live owner and its power lease.
        (unsafe { crate::adapter_start::nv_rs_gpu_pm_verify_alive(self.gpu.cast()) == 0 })
            && crate::gsp_bringup::nv_rs_gpu_pm_quarantine_state(gpu_id) == 0
    }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_gpu_owner_runtime_start(raw: *mut Owner) -> i32 {
    let Some(owner) = (unsafe { raw.as_ref() }) else {
        return 0;
    };
    if !params::nv_rs_runtime_engines() {
        return 0;
    }
    if owner.runtime.aer.load(Ordering::Acquire) {
        return -(bindings::EAGAIN as i32);
    }
    // Acquire power before the runtime lock to avoid locking against PM suspend.
    let pci = unsafe { nv_rs_gpu_owner_pci_get(raw) };
    if pci.is_null() {
        return ENODEV;
    }
    let rc = unsafe { nv_rs_pci_power_get(pci) };
    if rc != 0 {
        unsafe { nv_rs_pci_put(pci) };
        return rc;
    }
    let _power = PowerLease(pci);
    let runtime = &owner.runtime;
    #[cfg(nv_rs_unified)]
    // SAFETY: the power lease pins the PCI identity throughout startup.
    let gpu_id = unsafe { nv_rs_pci_gpu_id(pci) };
    let lock = loop {
        let guard = MutexGuard::lock(runtime.lock.get());
        // AER may have begun while runtime PM resumed.
        if runtime.aer.load(Ordering::Acquire) {
            return -(bindings::EAGAIN as i32);
        }
        if !runtime.started() { break guard; }
        let error = runtime.error.load(Ordering::Relaxed);
        #[cfg(nv_rs_unified)]
        if error == 0 && bar1::pm_lost_latched(gpu_id) {
            // Verify outside the mutex. Retire only the task we observed,
            // never a worker installed by a competing opener.
            let old = runtime.task.load(Ordering::Acquire);
            drop(guard);
            if !owner.lost_verified(gpu_id) { return EIO; }
            let guard = MutexGuard::lock(runtime.lock.get());
            if runtime.aer.load(Ordering::Acquire) { return -(bindings::EAGAIN as i32); }
            if runtime.task.load(Ordering::Acquire) == old && bar1::pm_lost_latched(gpu_id) {
                let rc = stop_locked(runtime);
                if rc != 0 { return rc; }
            }
            if runtime.started() {
                let rc = runtime.error.load(Ordering::Relaxed);
                return if rc == 0 && bar1::pm_lost_latched(gpu_id) { EBUSY } else { rc };
            }
            break guard;
        }
        if error != 0 || runtime.restoring.load(Ordering::Acquire) == 0 { return error; }
        drop(guard);
        runtime.restore_wait.wait(kernel::ffi::c_long::MAX, bindings::TASK_UNINTERRUPTIBLE, || {
            runtime.restoring.load(Ordering::Acquire) == 0
        });
    };
    let suspended = unsafe { nv_rs_gpu_pm_is_suspended(owner.gpu.cast()) || nv_rs_gpu_pm_is_runtime_suspended(owner.gpu.cast()) };
    if unsafe { nv_rs_pci_is_suspended(pci) }
        || (suspended && !unsafe { nv_rs_pci_is_pm_resume_caller(pci) }) { return EIO; }
    if runtime.stopping.load(Ordering::Acquire) {
        if !unsafe { bindings::try_wait_for_completion(runtime.stopped.get()) } {
            return EBUSY;
        }
        runtime.stopping.store(false, Ordering::Release);
    }
    #[cfg(nv_rs_unified)]
    if bar1::pm_lost_latched(gpu_id) {
        let generation = bar1::pm_bar1_gen(gpu_id);
        if !owner.lost_verified(gpu_id) { return EIO; }
        if runtime.aer.load(Ordering::Acquire) || !bar1::runtime_userd_ready_pm_gen(gpu_id, generation) {
            return -(bindings::EAGAIN as i32);
        }
    }
    runtime.starting.fetch_add(1, Ordering::SeqCst);
    let rc = start(raw, runtime);
    #[cfg(nv_rs_unified)]
    let restore = (rc == 0 && !runtime.aer.load(Ordering::Acquire)).then(|| {
        runtime.restoring.fetch_add(1, Ordering::AcqRel);
        bar1::runtime_bar1_seq(gpu_id)
    });
    runtime.starting.fetch_sub(1, Ordering::Release);
    drop(lock);
    // Restoring a BAR1 mapping may wait for the KMS lock. Do not hold
    // runtime.lock across that wait or let another opener skip it.
    #[cfg(nv_rs_unified)]
    if let Some(sequence) = restore {
        bar1::restore_runtime_bar1_seq(gpu_id, sequence);
        if runtime.restoring.fetch_sub(1, Ordering::AcqRel) == 1 {
            runtime.restore_wait.wake(0);
        }
    }
    rc
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_gpu_owner_runtime_active(raw: *mut Owner) -> bool {
    let Some(owner) = (unsafe { raw.as_ref() }) else {
        return false;
    };
    let runtime = &owner.runtime;
    runtime.started() || runtime.starting.load(Ordering::Acquire) != 0
        || runtime.stopping.load(Ordering::Acquire)
}

fn stop_locked(runtime: &Runtime) -> i32 {
    if runtime.started() || runtime.has_task() || runtime.stopping.load(Ordering::Acquire) {
        runtime.stopping.store(true, Ordering::Release);
        runtime.started.store(false, Ordering::Release);
        runtime.stop_requested.store(true, Ordering::Release);
        runtime.wait.wake(1);
        while unsafe { bindings::wait_for_completion_timeout(runtime.stopped.get(), timeout(10000)) } == 0 {
            unsafe { bindings::_printk(c"\x014nvidia_rs: runtime worker still stopping after 10s\n".as_ptr().cast()) };
        }
        runtime.parked.store(false, Ordering::Release);
        runtime.stopping.store(false, Ordering::Release);
    }
    runtime.error.load(Ordering::Acquire)
}

pub(crate) fn drain_before_remove(owner: &Owner) -> i32 {
    let runtime = &owner.runtime;
    let _lock = MutexGuard::lock(runtime.lock.get());
    let error = stop_locked(runtime);
    if runtime.stopping.load(Ordering::Acquire) {
        unsafe { bindings::wait_for_completion(runtime.stopped.get()) };
        runtime.parked.store(false, Ordering::Release);
        runtime.stopping.store(false, Ordering::Release);
    }
    error
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_gpu_owner_runtime_join(raw: *mut Owner) -> i32 {
    if let Some(owner) = unsafe { raw.as_ref() } {
        return drain_before_remove(owner);
    }
    0
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_gpu_owner_runtime_stop(raw: *mut Owner) -> i32 {
    if let Some(owner) = unsafe { raw.as_ref() } {
        let _lock = MutexGuard::lock(owner.runtime.lock.get());
        return stop_locked(&owner.runtime);
    }
    0
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_gpu_owner_runtime_stop_bounded(raw: *mut Owner, timeout_ms: u32) -> bool {
    let Some(owner) = (unsafe { raw.as_ref() }) else { return true; };
    let runtime = &owner.runtime;
    let mut waited = 0u32;
    let _lock = loop {
        if let Some(guard) = MutexGuard::try_lock(runtime.lock.get()) { break guard; }
        if waited >= timeout_ms { return false; }
        unsafe { bindings::msleep(10) };
        waited = waited.saturating_add(10);
    };
    if runtime.started() {
        runtime.stopping.store(true, Ordering::Release);
        runtime.started.store(false, Ordering::Release);
        runtime.stop_requested.store(true, Ordering::Release);
        runtime.wait.wake(1);
    }
    if !runtime.stopping.load(Ordering::Acquire) { return true; }
    if unsafe { bindings::wait_for_completion_timeout(runtime.stopped.get(), timeout(timeout_ms.saturating_sub(waited))) } == 0 {
        return false;
    }
    runtime.parked.store(false, Ordering::Release);
    runtime.stopping.store(false, Ordering::Release);
    true
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_gpu_owner_set_aer_recovering(raw: *mut Owner, recovering: bool) {
    if let Some(owner) = unsafe { raw.as_ref() } {
        owner.runtime.aer.store(recovering, Ordering::Release);
        #[cfg(nv_rs_unified)]
        // SAFETY: the PCI callback pins the owner through all AER phases.
        unsafe {
            crate::pci_adapter_native::set_aer(owner.pci, recovering);
            #[cfg(CONFIG_HWMON)]
            if recovering { crate::hwmon_native::worker_stop(nv_rs_pci_device(owner.pci).cast()); }
        }
    }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_runtime_is_current(pci: *mut c_void) -> bool {
    let Some(owner) = (unsafe { find_owner(pci).as_ref() }) else { return false; };
    owner.runtime.task.load(Ordering::Acquire) == kernel::task::Task::current_raw()
}
#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_runtime_request_clock(_pci: *mut c_void, _client: u32, _handle: u32, _flags: u32, _duration: u32, _destroy: bool) -> u32 { 0x56 }

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_runtime_set_clock_available(_pci: *mut c_void, _available: bool) {}
#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_runtime_clock_tick_due(_pci: *mut c_void) -> bool { true }
#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_runtime_get_clock_request(_pci: *mut c_void, _args: *mut u32) -> bool { false }
#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_runtime_complete_clock_request(_pci: *mut c_void, _status: u32) {}
#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_runtime_set_park_ms(_pci: *mut c_void, _ms: u32) {}
