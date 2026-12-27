// SPDX-License-Identifier: MIT

//! RMAPI GPU priority updates from Linux process metadata.

use core::{
    ffi::c_void,
    ptr,
    sync::atomic::{AtomicBool, Ordering},
};
use kernel::{bindings as b, prelude::*, static_lock_class, types::Opaque};

use super::NodeLock;

unsafe extern "C" {
    static nv_rs_rmapi_nice_auto: i32;
    static nv_rs_rmapi_desktop_boost: i32;
    static mut nv_rs_rmapi_state: *mut c_void;
    fn nv_rs_gpu_nice_has_tracked(node: *mut c_void) -> bool;
    fn nv_rs_gpu_nice_set_policy(
        node: *mut c_void,
        auto: i32,
        desktop: i32,
        preempt: i32,
        drain: bool,
    ) -> i32;
    fn nv_rs_gpu_nice_list_pids(node: *mut c_void, pids: *mut u32, cap: u32) -> u32;
    fn nv_rs_gpu_nice_query_pid(
        node: *mut c_void,
        pid: u32,
        start_time: u64,
        uid: *mut u32,
        effective: *mut i32,
        linux: *mut i32,
        override_set: *mut u8,
    ) -> i32;
    fn nv_rs_gpu_nice_sync_pid(
        node: *mut c_void,
        pid: u32,
        start_time: u64,
        uid: u32,
        nice: i32,
        comm: *const u8,
        comm_len: usize,
        desktop_cap: i32,
        alive: bool,
        drain: bool,
    ) -> i32;
    fn nv_rs_gpu_nice_drain(node: *mut c_void, backoff: bool);
    fn nv_rs_pid_info(
        pid: u32,
        start_time: *mut u64,
        nice: *mut i32,
        uid: *mut u32,
        euid: *mut u32,
        comm: *mut u8,
        comm_len: usize,
        trusted: *mut bool,
    ) -> i32;
}

kernel::sync::global_lock! {
    // Initialized before exposing the node. Work scheduling occurs from
    // process context through procfs, ioctl, sysfs, or the worker itself.
    unsafe(uninit) static SCHEDULE: SpinLock<()> = ();
}

static mut WORK: Opaque<b::delayed_work> = Opaque::uninit();
static STOPPING: AtomicBool = AtomicBool::new(true);

fn work() -> *mut b::delayed_work {
    Opaque::cast_into(&raw const WORK)
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_gpu_nice_init() {
    unsafe {
        SCHEDULE.init();
        b::init_work_with_key(
            &raw mut (*work()).work,
            Some(run),
            false,
            c"nv_rs_gpu_nice_work".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
        b::timer_init_key(
            &raw mut (*work()).timer,
            Some(b::delayed_work_timer_fn),
            b::TIMER_IRQSAFE,
            c"nv_rs_gpu_nice_timer".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
    }
    STOPPING.store(false, Ordering::Release);
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_gpu_nice_stop_scheduling() {
    let _schedule = SCHEDULE.lock();
    STOPPING.store(true, Ordering::Release);
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_gpu_nice_join() {
    unsafe { b::cancel_delayed_work_sync(work()) };
}

#[no_mangle]
pub(super) extern "C" fn nv_rs_gpu_nice_schedule_if_active(has_tracked: bool) {
    if !has_tracked {
        return;
    }
    let _schedule = SCHEDULE.lock();
    if !STOPPING.load(Ordering::Acquire) {
        unsafe {
            b::queue_delayed_work_on(
                b::wq_misc_consts_WORK_CPU_UNBOUND as i32,
                b::system_percpu_wq,
                work(),
                b::__msecs_to_jiffies(250),
            );
        }
    }
}

unsafe fn state_locked() -> *mut c_void {
    unsafe { ptr::read(&raw const nv_rs_rmapi_state) }
}

unsafe fn apply(state: *mut c_void, drain: bool) {
    unsafe {
        nv_rs_gpu_nice_set_policy(
            state.cast(),
            i32::from(ptr::read_volatile(&raw const nv_rs_rmapi_nice_auto) != 0),
            i32::from(ptr::read_volatile(&raw const nv_rs_rmapi_desktop_boost) != 0),
            -1,
            drain,
        );
    }
}

#[no_mangle]
pub(super) unsafe extern "C" fn nv_rs_gpu_nice_apply_params_locked(drain: bool) {
    let state = unsafe { state_locked() };
    if !state.is_null() {
        unsafe { apply(state, drain) };
    }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_apply_gpu_nice_parameter(slot: *mut i32, value: i32) -> i32 {
    // Parameters can also be parsed before the node is initialized.
    if STOPPING.load(Ordering::Acquire) {
        unsafe { slot.write_volatile(value) };
        return 0;
    }
    let guard = match NodeLock::lock() {
        Ok(lock) => lock,
        Err(error) => return error,
    };
    unsafe { slot.write_volatile(value) };
    let state = guard.state();
    let running = !state.is_null() && !STOPPING.load(Ordering::Acquire);
    let tracked = running && unsafe {
        apply(state, true);
        nv_rs_gpu_nice_has_tracked(state.cast())
    };
    drop(guard);
    nv_rs_gpu_nice_schedule_if_active(tracked);
    0
}

/// DRM verified the submitting thread group's ownership of the root master's
/// file. The per-device master mutex remains held until this call returns.
#[cfg(nv_rs_unified)]
#[no_mangle]
pub(crate) extern "Rust" fn nv_rs_gpu_nice_set_drm_master(
    gpu_id: u32,
    owner: Option<(core::num::NonZeroU32, core::num::NonZeroU64)>,
) {
    if STOPPING.load(Ordering::Acquire) {
        return;
    }
    let guard = NodeLock::uninterruptible();
    let state = guard.state();
    if state.is_null() || STOPPING.load(Ordering::Acquire) {
        return;
    }
    let (pid, start) = owner.map_or((0, 0), |(pid, start)| (pid.get(), start.get()));
    // SAFETY: NodeLock pins the published node and serializes the policy
    // update and immediate drain. Never queue work under the node lock.
    let tracked = unsafe {
        apply(state, false);
        crate::rmapi_node::nv_rs_gpu_nice_drm_master(state.cast(), gpu_id, pid, start);
        nv_rs_gpu_nice_has_tracked(state.cast())
    };
    drop(guard);
    nv_rs_gpu_nice_schedule_if_active(tracked);
}

const PID_CAP: usize = 64;

#[no_mangle]
pub(super) unsafe extern "C" fn nv_rs_gpu_nice_reap_dead_locked() {
    let state = unsafe { state_locked() };
    if state.is_null() {
        return;
    }
    let mut pids = [0; PID_CAP];
    let count = unsafe { nv_rs_gpu_nice_list_pids(state.cast(), pids.as_mut_ptr(), PID_CAP as u32) };
    for pid in pids.into_iter().take(count as usize) {
        let mut start = 0;
        unsafe {
            if nv_rs_pid_info(
                pid,
                &mut start,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                0,
                ptr::null_mut(),
            ) != 0
            {
                nv_rs_gpu_nice_sync_pid(state.cast(), pid, 0, 0, 0, ptr::null(), 0, -1, false, false);
            } else {
                nv_rs_gpu_nice_query_pid(
                    state.cast(),
                    pid,
                    start,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                );
            }
        }
    }
}

unsafe fn sync_all(state: *mut c_void, backoff: bool) {
    let mut pids = [0; PID_CAP];
    unsafe { apply(state, false) };
    let count = unsafe { nv_rs_gpu_nice_list_pids(state.cast(), pids.as_mut_ptr(), PID_CAP as u32) };
    for pid in pids.into_iter().take(count as usize) {
        let (mut start, mut nice, mut uid, mut trusted) = (0, 0, 0, false);
        let mut comm = [0; 16];
        unsafe {
            let alive = nv_rs_pid_info(
                pid,
                &mut start,
                &mut nice,
                &mut uid,
                ptr::null_mut(),
                comm.as_mut_ptr(),
                comm.len(),
                &mut trusted,
            ) == 0;
            let (comm, length, desktop_cap) = if alive {
                (
                    comm.as_ptr(),
                    comm.iter().position(|byte| *byte == 0).unwrap_or(comm.len()),
                    i32::from(trusted),
                )
            } else {
                (ptr::null(), 0, -1)
            };
            nv_rs_gpu_nice_sync_pid(
                state.cast(), pid, start, uid, nice, comm, length, desktop_cap, alive, false,
            );
        }
    }
    unsafe { nv_rs_gpu_nice_drain(state.cast(), backoff) };
}

#[no_mangle]
pub(super) unsafe extern "C" fn nv_rs_gpu_nice_sync_all_locked(backoff: bool) {
    let state = unsafe { state_locked() };
    if !state.is_null() {
        unsafe { sync_all(state, backoff) };
    }
}

unsafe extern "C" fn run(_: *mut b::work_struct) {
    if STOPPING.load(Ordering::Acquire) {
        return;
    }
    let lock = NodeLock::uninterruptible();
    let state = lock.state();
    let running = !state.is_null() && !STOPPING.load(Ordering::Acquire);
    let tracked = running && unsafe {
        sync_all(state, true);
        nv_rs_gpu_nice_has_tracked(state.cast())
    };
    drop(lock);
    nv_rs_gpu_nice_schedule_if_active(tracked);
}
