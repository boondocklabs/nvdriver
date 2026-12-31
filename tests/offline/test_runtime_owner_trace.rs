// SPDX-License-Identifier: MIT
// Host implementation of the Linux operations used by the native runtime worker.
#![allow(dead_code, unused_unsafe, non_camel_case_types, non_upper_case_globals)]
use std::{ffi::c_void, ptr, sync::atomic::*};
const EIO: i32 = -5;
const EBUSY: i32 = -16;
const ENODEV: i32 = -19;
const ENOSYS: i32 = -38;
const Idle: u32 = 0;
const Pending: u32 = 1;
const Running: u32 = 2;
static OWNER: AtomicPtr<Owner> = AtomicPtr::new(ptr::null_mut());
static LOCKED: AtomicBool = AtomicBool::new(false);
static RACE: AtomicBool = AtomicBool::new(false);
static POWER: AtomicI32 = AtomicI32::new(0);
static REFS: AtomicI32 = AtomicI32::new(0);
static STARTS: AtomicI32 = AtomicI32::new(0);
static API: AtomicI32 = AtomicI32::new(1);
static DONE: AtomicBool = AtomicBool::new(false);
static READY: AtomicU32 = AtomicU32::new(0);
static WAKES: AtomicU32 = AtomicU32::new(0);
static SUSPENDED: AtomicBool = AtomicBool::new(false);
fn nv_rs_rm_api_lock() {
    assert_eq!(API.swap(1, Ordering::SeqCst), 0)
}
fn nv_rs_rm_api_unlock() {
    assert_eq!(API.swap(0, Ordering::SeqCst), 1)
}
mod kernel {
    pub mod ffi {
        pub type c_long = i64;
    }
    pub mod task {
        pub struct Task;
        impl Task {
            pub fn current_raw() -> *mut u8 {
                std::ptr::dangling_mut()
            }
        }
    }
}
mod bindings {
    use super::*;
    pub const TASK_UNINTERRUPTIBLE:i32 = 2;
    pub const TASK_IDLE: i32 = 0;
    pub const EAGAIN: u32 = 11;
    pub fn wait_for_completion_timeout(_: (), _: u64) -> u64 {
        DONE.load(Ordering::Relaxed) as u64
    }
    pub fn try_wait_for_completion(_: ()) -> bool {
        DONE.swap(false, Ordering::Relaxed)
    }
    pub fn wait_for_completion(_: ()) {
        assert!(DONE.load(Ordering::Relaxed))
    }
    pub fn complete(_: ()) {
        READY.fetch_add(1, Ordering::Relaxed);
    }
    pub fn msleep(_: u32) {}
    pub fn _printk(_: *const u8) {
        panic!("unexpected stalled stop")
    }
}
mod params {
    pub fn nv_rs_runtime_engines() -> bool {
        true
    }
}
#[derive(Default)]
struct Handle;
impl Handle {
    fn get(&self) {}
    fn wait(&self, _: i64, _: i32, test: impl FnOnce() -> bool) {
        let _ = test();
    }
    fn wake(&self, _: u32) {
        WAKES.fetch_add(1, Ordering::Relaxed);
    }
}
// HSHUB_STATE
#[derive(Default)]
struct Runtime {
    restoring: AtomicU32,
    restore_wait: Handle,
    aer: AtomicBool,
    started: AtomicBool,
    starting: AtomicU32,
    stopping: AtomicBool,
    stop_requested: AtomicBool,
    error: AtomicI32,
    parked: AtomicBool,
    pm_parked: AtomicBool,
    lock: Handle,
    stopped: Handle,
    ready: Handle,
    wait: Handle,
    gr_state: AtomicU32,
    short_wait: AtomicBool,
    gr_done: Handle,
    hshub_done: Handle,
    gr_rc: AtomicI32,
    hshub: std::cell::UnsafeCell<HshubState>,
    task: AtomicPtr<u8>,
}
impl Runtime {
    // HSHUB_ACCESS
    fn with_gr_publication<T>(&self, op: impl FnOnce() -> T) -> T {
        static PUBLISHING: AtomicBool = AtomicBool::new(false);
        assert!(!PUBLISHING.swap(true, Ordering::SeqCst));
        let result = op();
        assert!(PUBLISHING.swap(false, Ordering::SeqCst));
        result
    }
    fn started(&self) -> bool {
        self.started.load(Ordering::Acquire)
    }
    fn has_task(&self) -> bool {
        !self.task.load(Ordering::Acquire).is_null()
    }
}
#[derive(Default)]
struct Owner {
    runtime: Runtime,
    gpu: *mut u8,
}
static LOST: AtomicBool = AtomicBool::new(false);
static VERIFIED: AtomicBool = AtomicBool::new(false);
static RESTORES: AtomicU32 = AtomicU32::new(0);
impl Owner {
    fn lost_verified(&self, _: u32) -> bool {
        VERIFIED.load(Ordering::Acquire)
    }
}
fn nv_rs_pci_gpu_id(_: *mut c_void) -> u32 { 7 }
mod bar1 {
    use super::*;
    pub fn pm_lost_latched(_: u32) -> bool { LOST.load(Ordering::Acquire) }
    pub fn pm_bar1_gen(_: u32) -> u64 { 42 }
    pub fn runtime_bar1_seq(_: u32) -> u64 { 43 }
    pub fn runtime_userd_ready_pm_gen(_: u32, generation: u64) -> bool {
        assert_eq!(generation, 42);
        LOST.swap(false, Ordering::AcqRel)
    }
    pub fn restore_runtime_bar1_seq(id: u32, seq: u64) {
        assert_eq!((id, seq), (7, 43));
        assert!(!LOCKED.load(Ordering::Acquire));
        RESTORES.fetch_add(1, Ordering::Relaxed);
    }
}
struct MutexGuard;
impl MutexGuard {
    fn lock(_: ()) -> Self {
        assert!(!LOCKED.swap(true, Ordering::SeqCst));
        if RACE.swap(false, Ordering::SeqCst) {
            unsafe {
                (*find_owner(ptr::null_mut()))
                    .runtime
                    .aer
                    .store(true, Ordering::Release)
            }
        }
        Self
    }
    fn try_lock(_: ()) -> Option<Self> {
        (!LOCKED.load(Ordering::Acquire)).then(|| Self::lock(()))
    }
}
impl Drop for MutexGuard {
    fn drop(&mut self) {
        assert!(LOCKED.swap(false, Ordering::SeqCst))
    }
}
fn nv_rs_gpu_owner_pci_get(raw: *mut Owner) -> *mut c_void {
    REFS.fetch_add(1, Ordering::Relaxed);
    raw.cast()
}
fn nv_rs_pci_put(_: *mut c_void) {
    assert!(!LOCKED.load(Ordering::Acquire));
    assert_eq!(REFS.fetch_sub(1, Ordering::Relaxed), 1)
}
fn nv_rs_pci_power_get(_: *mut c_void) -> i32 {
    assert!(!LOCKED.load(Ordering::Acquire));
    POWER.fetch_add(1, Ordering::Relaxed);
    0
}
fn nv_rs_pci_power_put(_: *mut c_void) {
    assert!(!LOCKED.load(Ordering::Acquire));
    assert_eq!(POWER.fetch_sub(1, Ordering::Relaxed), 1)
}
fn nv_rs_gpu_pm_is_suspended(_: *mut c_void) -> bool {
    false
}
fn nv_rs_gpu_pm_is_runtime_suspended(_: *mut c_void) -> bool {
    false
}
fn nv_rs_pci_is_pm_resume_caller(_: *mut c_void) -> bool {
    false
}
fn nv_rs_pci_is_suspended(_: *mut c_void) -> bool {
    SUSPENDED.load(Ordering::Relaxed)
}
fn start(_: *mut Owner, r: &Runtime) -> i32 {
    assert!(LOCKED.load(Ordering::Acquire));
    assert_eq!(r.starting.load(Ordering::Acquire), 1);
    STARTS.fetch_add(1, Ordering::Relaxed);
    r.started.store(true, Ordering::Release);
    r.task
        .store(kernel::task::Task::current_raw(), Ordering::Release);
    0
}
fn find_owner(_: *mut c_void) -> *mut Owner {
    OWNER.load(Ordering::Acquire)
}
fn timeout(ms: u32) -> u64 {
    ms as u64
}
fn nv_rs_pci_call_unless_suspend_revoked(
    _: *mut c_void,
    cb: Option<unsafe extern "C" fn(*mut c_void)>,
    p: *mut c_void,
) -> i32 {
    if SUSPENDED.load(Ordering::Acquire) {
        return EIO;
    }
    if let Some(f) = cb {
        unsafe { f(p) }
    }
    0
}
mod pci_adapter_native {
    use super::*;
    pub fn while_operational(_: *mut c_void, action: impl FnOnce()) -> i32 {
        if SUSPENDED.load(Ordering::Acquire) || RACE.load(Ordering::Acquire) {return EIO}
        action();
        0
    }
    pub mod rtd3 {
        use super::super::*;
        pub static PARKS: AtomicI32 = AtomicI32::new(0);
        pub fn delay() -> Option<i32> { Some(500) }
        pub fn park(_: *mut u8) { assert_eq!(PARKS.fetch_add(1, Ordering::SeqCst), 0); }
        pub fn unpark(_: *mut u8) { assert_eq!(PARKS.fetch_sub(1, Ordering::SeqCst), 1); }
    }
}
mod worker {
    use super::*;
    // NATIVE_RUNTIME
    pub fn run(aer: bool) {
        let mut owner = Owner::default();
        let raw = &raw mut owner;
        OWNER.store(raw, Ordering::Release);
        let r = &owner.runtime;
        let begin = || unsafe { nv_rs_gpu_owner_runtime_start(raw) };
        let wait = || unsafe { nv_rs_runtime_park_wait(raw.cast()) };
        let stop = || unsafe { nv_rs_gpu_owner_runtime_stop_bounded(raw, 20) };
        if aer {
            r.aer.store(true, Ordering::Release);
            assert_eq!(begin(), -11);
            r.aer.store(false, Ordering::Release);
            RACE.store(true, Ordering::Release);
            assert_eq!(begin(), -11);
            assert_eq!(STARTS.load(Ordering::Relaxed), 0);
            r.aer.store(false, Ordering::Release);
            SUSPENDED.store(true, Ordering::Release);
            assert_eq!(begin(), EIO);
            SUSPENDED.store(false, Ordering::Release);
            LOST.store(true, Ordering::Release);
            assert_eq!(begin(), EIO);
            VERIFIED.store(true, Ordering::Release);
            assert_eq!(begin(), 0);
            assert!(!LOST.load(Ordering::Acquire));
            assert_eq!(begin(), 0);
            LOST.store(true, Ordering::Release);
            VERIFIED.store(false, Ordering::Release);
            assert_eq!(begin(), EIO);
            r.aer.store(true, Ordering::Release);
            assert_eq!(begin(), -11);
        } else {
            assert_eq!(begin(), 0);
            SUSPENDED.store(true, Ordering::Release);
            assert_eq!(wait(), EIO);
            assert_eq!(READY.load(Ordering::Relaxed), 0);
            SUSPENDED.store(false, Ordering::Release);
            RACE.store(true, Ordering::Release);
            assert_eq!(wait(), EIO);
            assert_eq!(READY.load(Ordering::Relaxed), 0);
            RACE.store(false, Ordering::Release);
            r.gr_state.store(Pending, Ordering::Release);
            r.with_hshub(|state| state.submit([1, 2, 3, 6]));
            assert_eq!(wait(), 1);
            assert!(r.pm_parked.load(Ordering::Acquire));
            assert_eq!(wait(), 3);
            r.with_hshub(|state| complete_hshub_locked(r, state, 0));
            assert_eq!(wait(), 2);
            assert_eq!(READY.load(Ordering::Relaxed), 2);
            assert_eq!(API.load(Ordering::Acquire), 0);
            // Both requests arrive between the final poll and the stop signal.
            r.gr_state.store(Pending, Ordering::Release);
            r.with_hshub(|state| state.submit([1, 2, 3, 6]));
            assert!(!stop());
            assert_eq!(begin(), EBUSY);
            assert_eq!(wait(), 0);
            assert_eq!(r.gr_state.load(Ordering::Acquire), Idle);
            r.with_hshub(|state| assert_eq!(state.pending, state.done));
            assert_eq!(r.gr_rc.load(Ordering::Acquire), ENODEV);
            r.with_hshub(|state| assert_eq!(state.rc, ENODEV));
            assert_eq!(READY.load(Ordering::Relaxed), 4);
            // Worker retirement may pass through the refusal path again.
            refuse_requests(r);
            assert_eq!(READY.load(Ordering::Relaxed), 4);
            assert!(!r.pm_parked.load(Ordering::Acquire));
            assert_eq!(pci_adapter_native::rtd3::PARKS.load(Ordering::Acquire), 0);
            assert_eq!(API.load(Ordering::Acquire), 1);
            r.task.store(ptr::null_mut(), Ordering::Release);
            DONE.store(true, Ordering::Release);
            assert!(stop());
            assert!(!r.parked.load(Ordering::Acquire));
            assert_eq!(drain_before_remove(&owner), 0);
            assert_eq!(WAKES.load(Ordering::Relaxed), 2);
        }
        assert_eq!(STARTS.load(Ordering::Relaxed), 1);
        assert_eq!(RESTORES.load(Ordering::Relaxed), 1);
        assert_eq!(POWER.load(Ordering::Relaxed), 0);
        assert_eq!(REFS.load(Ordering::Relaxed), 0);
    }
}
