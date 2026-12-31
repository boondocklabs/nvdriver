// SPDX-License-Identifier: MIT

//! Deferred RMAPI GPU event delivery.

use core::ffi::c_void;
use kernel::{bindings as b, static_lock_class, types::Opaque};

use super::{NodeLock, MAX_GPUS};
use core::sync::atomic::{AtomicBool, Ordering};

const CPU_UNBOUND: i32 = b::wq_misc_consts_WORK_CPU_UNBOUND as i32;

#[cfg(nv_rs_unified)]
type PendingModeset = crate::ga10x_events::PendingModeset;
#[cfg(not(nv_rs_unified))]
#[repr(C)]
#[derive(Copy, Clone, Default)]
struct PendingModeset {
    gpu_id: u32,
    vblank_heads: u32,
    plug_mask: u32,
    unplug_mask: u32,
    vblank_edges: [u64; 4],
}

unsafe extern "C" {
    fn nv_rs_gpu_events(state: *mut c_void, gpu: u32, mask: u32) -> u32;
    fn nv_rs_gpu_events_retry(state: *mut c_void, out: *mut PendingModeset, cap: u32) -> u32;
    fn nv_rs_gpu_events_dispatch_modeset(events: *const PendingModeset, count: u32);
    fn nv_rs_rusd_refresh(state: *mut c_void) -> u32;
}

#[cfg(all(nv_rs_unified, not(CONFIG_PREEMPT_RT)))]
pub(crate) mod completion_irq {
    use super::{b, Opaque};
    use crate::rmapi_ioctl_native::{
        rmapi_file_mark_ready, rmapi_file_post, rmapi_file_wake_if_ready,
    };
    use core::cell::UnsafeCell;
    use core::sync::atomic::{AtomicBool, Ordering};

    const MAX_DELAY_NS: u32 = 10_000;
    const RETRY_NS: i64 = 1_000;
    const TIMER_MODE: b::hrtimer_mode = b::hrtimer_mode_HRTIMER_MODE_REL_PINNED_HARD;

    #[derive(Clone, Copy)]
    struct Target {
        gpu: u32,
        file: u64,
    }

    struct State {
        target: Option<Target>,
        pending: Option<u64>,
        timer_active: bool,
        delay_ns: i64,
        timer_wakes: u64,
        consumed: u64,
        flushes: u64,
    }

    struct Snapshot {
        busy: AtomicBool,
        state: UnsafeCell<State>,
    }

    // The IRQ only tries this lock. Process-context users hold the RMAPI
    // mutex and never call a sleeping operation while holding it.
    unsafe impl Sync for Snapshot {}

    static SNAPSHOT: Snapshot = Snapshot {
        busy: AtomicBool::new(false),
        state: UnsafeCell::new(State {
            target: None,
            pending: None,
            timer_active: false,
            delay_ns: 0,
            timer_wakes: 0,
            consumed: 0,
            flushes: 0,
        }),
    };
    static mut TIMER: Opaque<b::hrtimer> = Opaque::uninit();

    fn timer_ptr() -> *mut b::hrtimer {
        Opaque::cast_into(&raw const TIMER)
    }

    struct Guard;

    impl Guard {
        fn try_lock() -> Option<Self> {
            SNAPSHOT.busy.compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
                .ok().map(|_| Self)
        }

        fn lock() -> Self {
            loop {
                if let Some(guard) = Self::try_lock() {
                    return guard;
                }
                core::hint::spin_loop();
            }
        }

        fn state(&mut self) -> &mut State {
            // A live guard exclusively owns the snapshot until it is dropped.
            unsafe { &mut *SNAPSHOT.state.get() }
        }
    }

    impl Drop for Guard {
        fn drop(&mut self) {
            SNAPSHOT.busy.store(false, Ordering::Release);
        }
    }

    pub(crate) fn enabled() -> bool {
        cfg!(CONFIG_HIGH_RES_TIMERS) && crate::gpu_owner_native::params::nv_rs_completion_hardirq()
    }

    /// Called after acquiring the RMAPI mutex, before touching its state.
    /// This also joins any in-flight file wake before a writer can free it.
    pub(crate) fn invalidate() {
        if enabled() {
            let mut guard = Guard::lock();
            let state = guard.state();
            if let Some(file) = state.pending.take() {
                state.flushes += u64::from(unsafe { rmapi_file_wake_if_ready(file) });
            }
            state.target = None;
        }
    }

    /// Publish only as the final action while holding the RMAPI mutex.
    pub(super) fn publish(gpu: u32, file: u64) {
        Guard::lock().state().target = Some(Target { gpu, file });
    }

    /// Only called from a non-RT hard IRQ. The snapshot guard keeps the
    /// registered file context alive until the IRQ-safe waitqueue wake returns.
    pub(crate) fn try_post(gpu: u32) -> bool {
        let Some(mut guard) = Guard::try_lock() else {
            return false;
        };
        let state = guard.state();
        let Some(target) = state.target.filter(|target| target.gpu == gpu) else {
            return false;
        };
        if state.delay_ns == 0 || (state.timer_active && state.pending.is_none()) {
            // An invalidated timer can still be running on another CPU.
            unsafe { rmapi_file_post(target.file) };
            return true;
        }

        // CUDA's eventfd can wake the same poll set and consume this bit.
        unsafe { rmapi_file_mark_ready(target.file) };
        if !state.timer_active {
            state.pending = Some(target.file);
            state.timer_active = true;
            unsafe { b::hrtimer_start_range_ns(timer_ptr(), state.delay_ns, 0, TIMER_MODE) };
        }
        true
    }

    unsafe extern "C" fn timer_expired(timer: *mut b::hrtimer) -> b::hrtimer_restart {
        let Some(mut guard) = Guard::try_lock() else {
            // A hard timer can interrupt the process holding the snapshot.
            unsafe { b::hrtimer_forward(timer, b::ktime_get(), RETRY_NS) };
            return b::hrtimer_restart::HRTIMER_RESTART;
        };
        let state = guard.state();
        state.timer_active = false;
        if let Some(file) = state.pending.take() {
            if unsafe { rmapi_file_wake_if_ready(file) } {
                state.timer_wakes += 1;
            } else {
                state.consumed += 1;
            }
        }
        b::hrtimer_restart::HRTIMER_NORESTART
    }

    pub(super) fn init() {
        if enabled() {
            let delay_ns = crate::gpu_owner_native::params::nv_rs_completion_coalesce_ns()
                .min(MAX_DELAY_NS);
            if delay_ns != 0 {
                unsafe {
                    b::hrtimer_setup(
                        timer_ptr(),
                        Some(timer_expired),
                        b::CLOCK_MONOTONIC as _,
                        TIMER_MODE,
                    );
                }
                Guard::lock().state().delay_ns = i64::from(delay_ns);
            }
        }
    }

    pub(super) fn stop() {
        let mut guard = Guard::lock();
        let state = guard.state();
        if state.delay_ns == 0 {
            return;
        }
        // Prevent further arms before joining the callback. The callback can
        // still finish against the protected file while this lock is dropped.
        state.delay_ns = 0;
        drop(guard);
        unsafe { b::hrtimer_cancel(timer_ptr()) };
        invalidate();

        let mut guard = Guard::lock();
        let state = guard.state();
        unsafe {
            b::_printk(
                c"\x016nvidia_rs: completion coalescing consumed=%llu timer_wakes=%llu flushes=%llu\n"
                    .as_ptr().cast(),
                state.consumed,
                state.timer_wakes,
                state.flushes,
            );
        }
    }
}

static mut WORK: Opaque<b::delayed_work> = Opaque::uninit();
static mut SAMPLE_WORK: Opaque<b::delayed_work> = Opaque::uninit();

fn sample_work_ptr() -> *mut b::delayed_work {
    Opaque::cast_into(&raw const SAMPLE_WORK)
}

pub(crate) fn schedule_channel_sample() {
    if RUSD_STOPPING.load(Ordering::Acquire) || !super::rmapi_pages::mapped_eviction_enabled() {
        return;
    }
    // SAFETY: initialized before device publication, drained synchronously at teardown.
    unsafe {
        b::queue_delayed_work_on(CPU_UNBOUND, b::system_percpu_wq, sample_work_ptr(),
            b::__msecs_to_jiffies(1000));
    }
}

unsafe extern "C" fn sample_channels(_: *mut b::work_struct) {
    #[cfg(all(nv_rs_unified, not(nv_rs_edu_guest)))]
    {
        let lock = NodeLock::uninterruptible();
        if lock.state().is_null() || RUSD_STOPPING.load(Ordering::Acquire) { return; }
        if crate::ga10x::sample_channels() {
            let deferred = super::rmapi_pages::defer_gtt();
            // SAFETY: the node lock serializes RM and pins the state.
            unsafe { crate::rmapi_node::return_active_mappings() };
            drop(lock);
            // Unmap and release large GTT allocations outside the RM lock.
            drop(deferred);
            schedule_channel_sample();
        }
    }
}

static mut RUSD_WORK: Opaque<b::delayed_work> = Opaque::uninit();
static RUSD_STOPPING: AtomicBool = AtomicBool::new(false);

fn work_ptr() -> *mut b::delayed_work {
    Opaque::cast_into(&raw const WORK)
}

fn rusd_work_ptr() -> *mut b::delayed_work {
    Opaque::cast_into(&raw const RUSD_WORK)
}

/// Called before publishing the RMAPI node and registering GPU interrupts.
#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_events_init() {
    #[cfg(all(nv_rs_unified, not(nv_rs_edu_guest)))]
    super::rmapi_pgraph_rc::init();
    #[cfg(all(nv_rs_unified, not(nv_rs_edu_guest), not(CONFIG_PREEMPT_RT)))]
    unsafe { super::rmapi_nonstall::init() };
    #[cfg(all(nv_rs_unified, not(CONFIG_PREEMPT_RT)))]
    completion_irq::init();
    RUSD_STOPPING.store(false, Ordering::Release);
    let work = work_ptr();
    unsafe {
        b::init_work_with_key(
            &raw mut (*work).work,
            Some(retry),
            false,
            c"nv_rs_rmapi_events_retry".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
        b::timer_init_key(
            &raw mut (*work).timer,
            Some(b::delayed_work_timer_fn),
            b::TIMER_IRQSAFE,
            c"nv_rs_rmapi_events_timer".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
        let sample = sample_work_ptr();
        b::init_work_with_key(
            &raw mut (*sample).work,
            Some(sample_channels),
            false,
            c"nv_rs_sample_channels".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
        b::timer_init_key(
            &raw mut (*sample).timer,
            Some(b::delayed_work_timer_fn),
            b::TIMER_IRQSAFE,
            c"nv_rs_sample_timer".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
        let rusd = rusd_work_ptr();
        b::init_work_with_key(
            &raw mut (*rusd).work,
            Some(rusd_poll),
            false,
            c"nv_rs_rusd_poll".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
        b::timer_init_key(
            &raw mut (*rusd).timer,
            Some(b::delayed_work_timer_fn),
            b::TIMER_IRQSAFE,
            c"nv_rs_rusd_timer".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
    }
}

/// Called after GPU teardown, once IRQ threads can no longer enqueue this work.
#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_events_stop() {
    #[cfg(all(nv_rs_unified, not(nv_rs_edu_guest)))]
    super::rmapi_pgraph_rc::stop();
    RUSD_STOPPING.store(true, Ordering::Release);
    unsafe { b::cancel_delayed_work_sync(sample_work_ptr()) };
    unsafe { b::cancel_delayed_work_sync(rusd_work_ptr()) };
    unsafe { b::cancel_delayed_work_sync(work_ptr()) };
    #[cfg(all(nv_rs_unified, not(CONFIG_PREEMPT_RT)))]
    completion_irq::stop();
}

unsafe extern "C" fn rusd_poll(_: *mut b::work_struct) {
    let lock = NodeLock::uninterruptible();
    let state = lock.state();
    let ms = if !state.is_null() && !RUSD_STOPPING.load(Ordering::Acquire) {
        unsafe { nv_rs_rusd_refresh(state.cast()) }
    } else {
        0
    };
    drop(lock);
    if ms != 0 {
        nv_rs_rusd_schedule(ms);
    }
}

/// Preserve a pending poll's deadline, as `schedule_delayed_work` does.
#[no_mangle]
pub(crate) extern "C" fn nv_rs_rusd_schedule(ms: u32) {
    if RUSD_STOPPING.load(Ordering::Acquire) {
        return;
    }
    unsafe {
        b::queue_delayed_work_on(
            CPU_UNBOUND,
            b::system_percpu_wq,
            rusd_work_ptr(),
            b::__msecs_to_jiffies(ms),
        );
    }
}

/// IRQ threads must not wait on RMAPI while GPU teardown holds its mutex.
#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_engine_events(gpu: u32, mask: u32) -> i32 {
    let Some(lock) = NodeLock::try_lock() else {
        return -(b::EBUSY as i32);
    };
    let state = lock.state();
    if state.is_null() {
        return 0;
    }
    let result = unsafe { nv_rs_gpu_events(state, gpu, mask) as i32 };
    #[cfg(all(nv_rs_unified, not(CONFIG_PREEMPT_RT)))]
    if mask == crate::ga10x_events::GR0_NONSTALL_MASK && completion_irq::enabled() {
        let node = unsafe { &*state.cast::<crate::rmapi_node::Node>() };
        if let Some(file) = crate::gsp_route::direct_gr0_target(node, gpu) {
            completion_irq::publish(gpu, file);
        }
    }
    result
}

/// Join cancellations outside RMAPI before pinning another GPU. A callback
/// reentering the driver must not wait for a slot pinned across its own join.
#[cfg(nv_rs_unified)]
pub(super) fn finish_ioctl(mut lock: NodeLock) {
    let joins = crate::ga10x::take_pending_kcb_joins();
    if joins.mask != 0 {
        drop(lock);
        crate::ga10x::finish_pending_kcb_joins(&joins);
        lock = NodeLock::uninterruptible();
    }
    dispatch_callbacks(lock, false);
}

#[cfg(nv_rs_unified)]
fn dispatch_callbacks(mut lock: NodeLock, nonblocking: bool) {
    let mut start = 0;
    loop {
        let mask = if lock.state().is_null() { 0 } else {
            crate::ga10x::acquire_pending_kcb_slot(start)
        };
        drop(lock);
        if mask == 0 { break; }
        start = mask.trailing_zeros() + 1;
        // SAFETY: this single dispatch consumes the pin just taken under NodeLock.
        // No RM or modeset lock is held during callbacks.
        unsafe { crate::ga10x::dispatch_pending_kcb_slots(mask) };
        lock = if nonblocking {
            let Some(lock) = NodeLock::try_lock() else {
                nv_rs_rmapi_engine_events_later();
                return;
            };
            lock
        } else {
            NodeLock::uninterruptible()
        };
    }
    let queue = &crate::ga10x_events::SEMSURF_KCB;
    if queue.has_pending() { queue.dispatch(); }
}

unsafe extern "C" fn retry(_: *mut b::work_struct) {
    let Some(lock) = NodeLock::try_lock() else {
        nv_rs_rmapi_engine_events_later();
        return;
    };
    let state = lock.state();
    if state.is_null() {
        return;
    }
    // Each entry includes four u64 vblank counters. Keep the full batch
    // out of the kernel stack without allocating on the recovery path.
    static mut PENDING: [PendingModeset; MAX_GPUS] = [PendingModeset {
        gpu_id: 0,
        vblank_heads: 0,
        plug_mask: 0,
        unplug_mask: 0,
        vblank_edges: [0; 4],
    }; MAX_GPUS];
    let pending = (&raw mut PENDING).cast::<PendingModeset>();
    // SAFETY: only this single delayed_work accesses PENDING. It is always
    // queued on system_percpu_wq with the same function, so Linux excludes
    // concurrent execution even when a callback requeues it on another CPU.
    // NodeLock protects state and the callee borrows the buffer synchronously.
    let count = unsafe { nv_rs_gpu_events_retry(state, pending, MAX_GPUS as u32) };
    if count != 0 {
        drop(lock);
        // SAFETY: this work item still owns the initialized prefix after
        // dropping NodeLock. Dispatch consumes it before the worker returns.
        unsafe { nv_rs_gpu_events_dispatch_modeset(pending, count.min(MAX_GPUS as u32)) };
        #[cfg(nv_rs_unified)]
        if let Some(lock) = NodeLock::try_lock() {
            dispatch_callbacks(lock, true);
        } else {
            nv_rs_rmapi_engine_events_later();
        }
    } else {
        #[cfg(nv_rs_unified)]
        dispatch_callbacks(lock, true);
    }
    if count >= MAX_GPUS as u32 {
        nv_rs_rmapi_engine_events_later();
    }
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_rmapi_engine_events_later() {
    unsafe {
        b::queue_delayed_work_on(
            CPU_UNBOUND,
            b::system_percpu_wq,
            work_ptr(),
            b::__msecs_to_jiffies(1),
        );
    }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_engine_events_now() {
    unsafe { b::mod_delayed_work_on(CPU_UNBOUND, b::system_percpu_wq, work_ptr(), 0) };
}
