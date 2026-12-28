"""Run the native worker with legacy rings handed off before cancel delivery and backfill."""
import unittest

from native_fixture import KERNEL, function, run_rust


class FaultPoll(unittest.TestCase):
    def test_waiting_cancels_survive_handoff(self):
        source = (KERNEL / "nvidia/uvm_workers.rs").read_text()
        constants = source[source.index("const POLL_LEGACY"):source.index("const CPU_UNBOUND")]
        bodies = "\n".join(function(source, name) for name in (
            "update_polling", "legacy_polling", "fault_poll_cancels", "fault_poll_r620",
            "poll_faults", "fault_poll_backfill", "request_poll",
        ))
        run_rust(constants + bodies + r'''
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
struct Lock<T>(std::sync::Mutex<T>);
impl<T> Lock<T> {
    fn lock(&self) -> std::sync::MutexGuard<'_, T> { self.0.lock().unwrap() }
}
struct PollUsers { closed: bool, r620: u32 }
static POLL_USERS: Lock<PollUsers> = Lock(std::sync::Mutex::new(PollUsers {closed:false,r620:0}));
static LEGACY: Lock<bool> = Lock(std::sync::Mutex::new(false));
static QUEUED: AtomicBool = AtomicBool::new(false);
static OWED_PASSES: AtomicU8 = AtomicU8::new(0);
static LEFT: AtomicU8 = AtomicU8::new(0);
static DELIVERED: AtomicU8 = AtomicU8::new(0);
struct RmapiGuard;
impl RmapiGuard { fn try_lock() -> Option<Self> { Some(Self) } }
struct UvmGuard;
impl UvmGuard { fn try_lock() -> Option<Self> { Some(Self) } }
mod bindings {
    #[allow(non_camel_case_types)]
    pub enum work_struct {}
    pub unsafe fn _printk(_: *const u8, _: u32, _: u32, _: u32) { panic!() }
}
mod rmapi_node {
    use super::*;
    pub unsafe fn nv_rs_rmapi_owes_take_backfill() -> bool { OWED_PASSES.load(Ordering::Acquire) > 0 }
    pub unsafe fn nv_rs_rmapi_has_ready_cancelled() -> bool { LEFT.load(Ordering::Acquire) > 0 }
}
mod uvm_node {
    use super::*;
    #[derive(Default)]
    pub struct FaultBatch {
        pub raw: u32, pub mapped: u32, pub replays: u32, pub cancelled: Option<(u32, u64, u64)>,
    }
    pub unsafe fn nv_rs_uvm_service_replayable_faults(legacy: bool) -> FaultBatch {
        if legacy && OWED_PASSES.load(Ordering::Acquire) != 0 {
            OWED_PASSES.fetch_sub(1, Ordering::Release);
        }
        let cancelled = (legacy && LEFT.load(Ordering::Acquire) > 0).then_some((1, 2, 3));
        FaultBatch { cancelled, ..Default::default() }
    }
}
struct CancelledFault { gpu: u32, instance: u64, address: u64 }
struct Recovery { retry: bool }
impl CancelledFault {
    fn recover(&self, _: &RmapiGuard) -> Recovery {
        assert_eq!((self.gpu,self.instance,self.address), (1,2,3));
        LEFT.fetch_sub(1, Ordering::Release);
        Recovery { retry: false }
    }
    fn log(&self, _: Recovery) { DELIVERED.fetch_add(1, Ordering::Release); }
}
fn queue_fault_poll() { QUEUED.store(true, Ordering::Release); }
fn tick() {
    assert!(QUEUED.swap(false, Ordering::AcqRel));
    poll_faults(std::ptr::null_mut());
}
fn main() {
    legacy_polling(true);
    LEFT.store(20, Ordering::Release);
    fault_poll_cancels();
    legacy_polling(false);
    tick();
    assert_eq!(DELIVERED.load(Ordering::Acquire), 16);
    assert_eq!(POLLING.load(Ordering::Acquire), POLL_CANCEL);
    tick();
    assert_eq!(DELIVERED.load(Ordering::Acquire), 20);
    assert!(!QUEUED.load(Ordering::Acquire));
    fault_poll_r620(true);
    legacy_polling(true);
    LEFT.store(1, Ordering::Release);
    fault_poll_cancels();
    tick();
    assert_eq!(POLLING.load(Ordering::Acquire), POLL_LEGACY | POLL_R620);
    legacy_polling(false);
    fault_poll_r620(false);
    // Handing off the last ring keeps each unfinished job independently.
    legacy_polling(true);
    OWED_PASSES.store(2, Ordering::Release);
    fault_poll_backfill();
    legacy_polling(false);
    tick();
    assert_eq!(POLLING.load(Ordering::Acquire), POLL_BACKFILL);
    assert_eq!(OWED_PASSES.load(Ordering::Acquire), 1);
    tick();
    assert_eq!(POLLING.load(Ordering::Acquire), 0);
    assert!(!QUEUED.load(Ordering::Acquire));
    OWED_PASSES.store(3, Ordering::Release);
    LEFT.store(1, Ordering::Release);
    fault_poll_backfill();
    fault_poll_cancels();
    tick();
    assert_eq!(POLLING.load(Ordering::Acquire), POLL_BACKFILL);
    tick();
    assert_eq!(POLLING.load(Ordering::Acquire), 0);
    POLL_USERS.lock().closed = true;
    fault_poll_backfill();
    fault_poll_cancels();
    assert_eq!(POLLING.load(Ordering::Acquire), 0);
}
''')


if __name__ == "__main__":
    unittest.main()
