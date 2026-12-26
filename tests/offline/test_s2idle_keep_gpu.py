"""Exercise the Rust PCI suspend and resume paths with mock Linux PM callbacks."""
import unittest
from native_fixture import KERNEL, function, run_rust_case


PRELUDE = r"""
#![allow(non_camel_case_types)]
use std::{cell::RefCell, ffi::c_void, ptr};
extern crate self as kernel;
#[macro_export]
macro_rules! pr_info { ($message:literal) => {} }
#[macro_export]
macro_rules! pr_err { ($message:literal) => {} }

const STANDBY: u32 = 1;
const HIBERNATE: u32 = 0;
const EIO: i32 = -5;
const EBUSY: i32 = -16;
#[unsafe(no_mangle)]
static mut pm_suspend_target_state: i32 = 1;

#[derive(Default)]
struct State {
    disabled: bool, supply: Option<i32>, unused: bool, inactive: bool,
    lost: bool, stopped: bool, suspended: bool, save_error: bool,
    teardown_error: bool, detached: bool, gate: bool, gate_busy: bool,
    saves: u32, teardowns: u32, resumes: u32,
}
thread_local! {static STATE: RefCell<State> = RefCell::new(State::default());}
fn state<T>(f: impl FnOnce(&mut State) -> T) -> T { STATE.with_borrow_mut(f) }
mod bindings {
    pub struct device;
    pub unsafe fn pci_save_state(_: *mut device) -> i32 {
        super::state(|s| { assert!(s.gate); s.saves += 1; if s.save_error {-5} else {0} })
    }
}
mod entry_gate {
    use super::*;
    pub fn close(_: *mut bindings::device) -> Result<(), i32> {
        if state(|s| s.gate_busy) { return Err(EBUSY); }
        state(|s| {assert!(!s.gate); s.gate = true;});
        Ok(())
    }
    pub fn open(_: *mut bindings::device) { state(|s| s.gate = false); }
}
mod gpu_owner_native {
    pub mod params {
        pub fn s2idle_keep_gpu() -> bool { crate::state(|s| !s.disabled) }
    }
}
#[unsafe(no_mangle)]
extern "C" fn power_supply_is_system_supplied() -> i32 {
    state(|s| {assert!(s.gate); s.supply.unwrap_or(1)})
}
mod ga10x {
    pub fn gsp_alive(id: u32) -> bool {
        assert_eq!(id, 0x100); crate::state(|s| !s.stopped)
    }
}
mod uvm_device_native {
    pub fn gpu_in_use(id: u32) -> bool {
        assert_eq!(id, 0x100); crate::state(|s| !s.unused)
    }
}
mod gpu {
    pub struct GpuLease;
    impl GpuLease {
        pub unsafe fn acquire_pinned(_: *mut ()) -> Result<Self, ()> { Err(()) }
        pub fn pci_identity(&self) -> Result<Self, ()> { unreachable!() }
        pub fn domain_bus_device(&self) -> u32 { unreachable!() }
    }
}
mod nv_rs_core {
    pub mod gpu { pub mod gp100_cold_post {
        pub struct DeviceLatch;
        impl DeviceLatch {
            pub fn new(_: u32) -> Self { unreachable!() }
            pub fn system_resume(self) { unreachable!() }
        }
    }}
}
struct Device(*mut bindings::device);
struct BoundGpu { state: *mut c_void, pci: Device }
impl BoundGpu {
    unsafe fn from_device(dev: *mut bindings::device) -> Option<Self> {
        state(|s| (!s.detached).then_some(Self {state: dev.cast(), pci: Device(dev)}))
    }
    fn runtime_active(&self) -> bool { state(|s| !s.inactive) }
    fn gpu_id(&self) -> u32 { 0x100 }
}
unsafe fn nv_rs_gpu_pm_is_suspended(_: *const ()) -> bool { state(|s| s.suspended) }
unsafe fn nv_rs_gpu_pm_verify_alive(_: *mut ()) -> i32 { state(|s| if s.lost {EIO} else {0}) }
fn flush_runtime_error(_: &BoundGpu) {}
fn prepare_system_suspend(_: &BoundGpu, _: u32) -> Result<(), i32> {
    state(|s| {
        assert!(s.gate);
        s.teardowns += 1;
        if s.teardown_error { return Err(EBUSY); }
        s.suspended = true;
        Ok(())
    })
}
fn resume_system(_: &BoundGpu) -> i32 {
    state(|s| {
        assert!(s.gate);
        if s.suspended {s.resumes += 1; s.suspended = false;}
    });
    0
}
"""

MAIN = r"""
fn exercise(before: impl FnOnce(&mut State), after: impl FnOnce(&mut State),
            action: u32, expected: (u32, u32, u32, i32)) {
    let dev = ptr::dangling_mut();
    state(|s| {*s = State::default(); before(s)});
    assert_eq!(suspend_system(dev, action), 0);
    state(|s| {assert_eq!(s.gate, !s.detached); after(s)});
    let result = resume_after_sleep(dev, action);
    state(|s| {
        assert_eq!((s.saves, s.teardowns, s.resumes, result), expected);
        assert!(!s.gate);
    });
}

fn main() {
    state(|s| s.gate_busy = true);
    assert_eq!(suspend_system(ptr::dangling_mut(), STANDBY), EBUSY);
    state(|s| {
        assert!(!s.gate);
        assert_eq!((s.saves, s.teardowns, s.resumes), (0, 0, 0));
    });
    let unchanged = |_: &mut State| {};
    let ordinary = (0, 1, 1, 0);
    let kept = (1, 0, 0, 0);
    exercise(unchanged, unchanged, STANDBY, kept);
    exercise(unchanged, |s| {s.supply = Some(0); s.disabled = true}, STANDBY, kept);
    for change in [
        (|s: &mut State| s.disabled = true) as fn(&mut State),
        |s| s.inactive = true, |s| s.supply = Some(0), |s| s.supply = Some(-38), |s| s.unused = true,
        |s| s.lost = true, |s| s.stopped = true, |s| s.suspended = true,
    ] { exercise(change, unchanged, STANDBY, ordinary); }
    exercise(|s| s.save_error = true, unchanged, STANDBY, (1, 1, 1, 0));
    exercise(|s| s.detached = true, unchanged, STANDBY, (0, 0, 0, 0));
    exercise(unchanged, |s| s.lost = true, STANDBY, (1, 1, 1, 0));
    exercise(unchanged, |s| s.stopped = true, STANDBY, (1, 1, 1, 0));
    exercise(unchanged, |s| {s.stopped = true; s.teardown_error = true}, STANDBY, (1, 1, 0, EIO));
    exercise(unchanged, unchanged, HIBERNATE, ordinary);
    unsafe {pm_suspend_target_state = 3};
    exercise(unchanged, unchanged, STANDBY, ordinary);
}
"""


class S2idleKeepGpu(unittest.TestCase):
    def test_decision_and_resume(self):
        source = (KERNEL / "nvidia/pci_driver_native.rs").read_text()
        funcs = ("suspend_to_idle", "session_alive", "system_supplied", "save_for_idle",
                 "recover_idle_session", "suspend_system", "resume_after_sleep")
        body = "\n".join(function(source, name, "    ") for name in funcs)
        cfg = ("nv_rs_unified", "CONFIG_SUSPEND")
        run_rust_case(PRELUDE + body + MAIN, "s2idle_keep_gpu", cfg=cfg + ("CONFIG_POWER_SUPPLY",))
        run_rust_case(PRELUDE + body + MAIN, "s2idle_keep_gpu modular", cfg=cfg + ("CONFIG_POWER_SUPPLY_MODULE",))
        absent = """
fn main() {
    exercise(|_| {}, |_| {}, STANDBY, (0, 1, 1, 0));
    exercise(|_| {}, |_| {}, HIBERNATE, (0, 1, 1, 0));
}
"""
        run_rust_case(PRELUDE + body + MAIN.split("fn main()")[0] + absent,
                      "s2idle_keep_gpu unavailable", cfg=cfg)


if __name__ == "__main__":
    unittest.main()
