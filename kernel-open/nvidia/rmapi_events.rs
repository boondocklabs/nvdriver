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
}

unsafe extern "C" {
    fn nv_rs_gpu_events(state: *mut c_void, gpu: u32, mask: u32) -> u32;
    fn nv_rs_gpu_events_retry(state: *mut c_void, out: *mut PendingModeset, cap: u32) -> u32;
    fn nv_rs_gpu_events_dispatch_modeset(events: *const PendingModeset, count: u32);
    fn nv_rs_rusd_refresh(state: *mut c_void) -> u32;
}

static mut WORK: Opaque<b::delayed_work> = Opaque::uninit();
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
    RUSD_STOPPING.store(true, Ordering::Release);
    unsafe { b::cancel_delayed_work_sync(rusd_work_ptr()) };
    unsafe { b::cancel_delayed_work_sync(work_ptr()) };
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
            b::system_wq,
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
    unsafe { nv_rs_gpu_events(state, gpu, mask) as i32 }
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
    let mut pending = [PendingModeset::default(); MAX_GPUS];
    let count = unsafe { nv_rs_gpu_events_retry(state, pending.as_mut_ptr(), MAX_GPUS as u32) };
    drop(lock);
    if count != 0 {
        unsafe { nv_rs_gpu_events_dispatch_modeset(pending.as_ptr(), count.min(MAX_GPUS as u32)) };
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
    unsafe { b::mod_delayed_work_on(CPU_UNBOUND, b::system_wq, work_ptr(), 0) };
}
