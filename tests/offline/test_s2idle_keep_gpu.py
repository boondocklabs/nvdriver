"""Exercise the Rust PCI suspend and resume paths with mock Linux PM callbacks."""
from pathlib import Path
import unittest
from native_fixture import KERNEL, function, run_rust_case


PRELUDE = r"""
#![allow(non_camel_case_types, dead_code, unused_variables)]
use std::{cell::RefCell, ffi::c_void, ptr};
extern crate self as kernel;
#[macro_export]
macro_rules! pr_info { ($($tt:tt)*) => {} }
#[macro_export]
macro_rules! pr_err { ($message:literal) => {} }

#[macro_export]
macro_rules! pr_warn { ($($tt:tt)*) => {} }

const STANDBY: u32 = 1;
const HIBERNATE: u32 = 0;
const EIO: i32 = -5;
const EBUSY: i32 = -16;
#[unsafe(no_mangle)]
static mut pm_suspend_target_state: i32 = 1;
static IMAGE_MADE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[derive(Default)]
struct State {
    keep: i32, supply: Option<i32>, unused: bool, inactive: bool,
    lost: bool, stopped: bool, suspended: bool, save_error: bool,
    teardown_error: bool, detached: bool, gate: bool, gate_busy: bool,
    saves: u32, slept: u32, teardowns: u32, resumes: u32, config: bool,
    save: bool, all: bool, outgrown: bool, starts_between: bool, exported: bool, unsupported: bool, pause: bool, no_idle: bool,
    save_fail: bool, late: bool, asleep: bool, image: bool, restore_fail: bool,
    reserved: bool, hibernate: bool, failures: u32, boosts: Vec<bool>,
    power_fail: bool, diagnostic: bool, channels_off: bool, mappings_failed: bool,
    display: i32, retries: u32, d3: u32, configs: u32, quiesces: u32, cancelled: u32,
}
thread_local! {static STATE: RefCell<State> = RefCell::new(State::default());}
fn state<T>(f: impl FnOnce(&mut State) -> T) -> T { STATE.with_borrow_mut(f) }
mod bindings {
    use super::*;
    pub struct device { pub mutex: () }
    impl device {
        pub fn set_state_saved(&mut self, saved: u32) {state(|s| s.config = saved != 0);}
    }
    pub unsafe fn pci_save_state(_: *mut device) -> i32 {
        state(|s| { s.config = true; s.saves += 1; if s.save_error {-5} else {0} })
    }
    pub struct notifier_block;
    pub struct work_struct;
    pub const PM_SUSPEND_PREPARE: u32 = 3;
    pub const PM_POST_SUSPEND: u32 = 4;
    pub const PM_HIBERNATION_PREPARE: u32 = 1;
    pub const PM_POST_HIBERNATION: u32 = 2;
    pub unsafe fn mutex_lock(_: *mut ()) {}
    pub unsafe fn mutex_unlock(_: *mut ()) {}
    pub unsafe fn cancel_work_sync(_: *mut ()) {}
    pub unsafe fn cancel_delayed_work_sync(_: *mut ()) { state(|s| s.cancelled += 1); }
    pub unsafe fn driver_for_each_device(_: *mut (), _: *mut device, ctx: *mut c_void,
        f: Option<fn(*mut device, *mut c_void) -> i32>) -> i32 {
        f.unwrap()(&mut device {mutex: ()}, ctx)
    }
}
mod entry_gate {
    use super::*;
    pub fn prepare() {}
    pub fn close(_: *mut bindings::device) -> Result<(), i32> {
        if state(|s| s.gate_busy) { return Err(EBUSY); }
        state(|s| {assert!(!s.gate || s.asleep); s.gate = true;});
        Ok(())
    }
    pub fn open(_: *mut bindings::device) { state(|s| s.gate = false); }
}
mod gpu_owner_native {
    pub mod params {
        pub fn s2idle_keep_gpu() -> i32 { crate::state(|s| s.keep) }
        #[derive(Clone,Copy,PartialEq,Eq)]
        pub enum SleepSave {Off, Cuda, All}
        pub fn sleep_save_vram() -> SleepSave {
            crate::state(|s| if s.all {SleepSave::All} else if s.save {SleepSave::Cuda} else {SleepSave::Off})
        }
    }
}
#[unsafe(no_mangle)]
extern "C" fn power_supply_is_system_supplied() -> i32 {
    state(|s| {assert!(s.gate); s.supply.unwrap_or(1)})
}
mod dmabuf_native {
    pub fn any_live() -> bool { crate::state(|s| s.exported) }
}
mod rmapi_ioctl_native {
    pub fn fail_user_mappings(_: u32) { crate::state(|s| s.mappings_failed = true); }
}
mod ga10x {
    use super::*;
    pub fn sleep_outgrown(_: u32) -> bool {state(|s|s.outgrown)}
    pub fn asleep(_: u32) -> bool { state(|s| s.asleep) }
    pub fn sleep_supported(_: u32) -> bool { state(|s| !s.unsupported) }
    pub fn sleep_reserve(_: u32, reserve: bool) {state(|s| s.reserved = reserve);}
    pub fn sleep_perf_boosts(id: u32, pause: bool) {
        state(|s| {
            assert!(id == 0x100 && s.gate && !s.lost && !s.stopped && !s.suspended);
            s.boosts.push(pause);
        });
    }
    pub fn sleep_save(_: u32, hibernate: bool) -> Result<(),i32> {
        state(|s| {
            s.hibernate = hibernate;
            assert!(s.gate && !s.asleep && s.display == 1);
            if s.save_fail {
                s.channels_off = s.late; s.pause = s.late;
                return Err(EIO);
            }
            s.asleep = true; s.image = true; s.pause = true; s.channels_off = true;
            Ok(())
        })
    }
    pub fn sleep_restore(_: u32, powered: bool) -> Result<bool,i32> {
        state(|s| {
            assert!(powered && s.gate && s.asleep);
            s.asleep = false;
            let image = std::mem::take(&mut s.image);
            if !image || s.restore_fail {return Err(EIO);}
            s.channels_off = false; s.pause = false;
            Ok(true)
        })
    }
    pub fn sleep_discard(_: u32) {state(|s| s.image = false);}
    pub fn sleep_quiesce(_: u32) -> bool {
        state(|s| {s.quiesces += 1; s.pause = !s.no_idle; s.pause})
    }
    pub fn sleep_end(_: u32) -> bool {
        state(|s| {s.pause = s.channels_off; !s.pause})
    }

    pub fn gsp_alive(id: u32) -> bool {
        assert_eq!(id, 0x100); crate::state(|s| !s.stopped)
    }
}
mod uvm_device_native {
    pub fn gpu_in_use(id: u32) -> bool {
        crate::state(|s| {
            let in_use = !s.unused;
            if s.starts_between {
                s.starts_between = false;
                s.unused = false;
            }
            in_use
        })
    }
}
mod gpu {
    pub unsafe fn nv_rs_gpu_pm_system_slept(_: *mut ()) {
        crate::state(|s| {
            assert!(!s.detached && !s.asleep);
            s.slept += 1;
        });
    }
}
struct Device(*mut bindings::device);
impl Device { fn dev(&self) -> *mut bindings::device { self.0 } }
struct ResumeError;
impl ResumeError { fn log(self, _: *mut bindings::device) {} }

struct BoundGpu { owner: *mut c_void, state: *mut c_void, pci: Device }
impl BoundGpu {
    unsafe fn from_device(dev: *mut bindings::device) -> Option<Self> {
        state(|s| (!s.detached).then_some(Self {owner: dev.cast(), state: dev.cast(), pci: Device(dev)}))
    }
    fn power_down(&self, runtime: bool) -> i32 {
        assert!(!runtime);
        state(|s| {s.config = true; assert!(s.asleep);});
        0
    }
    fn rollback_power(&self, disable: bool) {
        assert!(disable);
        state(|s| s.d3 += 1);
    }
    fn restore_pci(&self, _: u32) -> Result<bool, ResumeError> {
        state(|s| {
            if s.failures != 0 {s.failures -= 1; return Err(ResumeError);}
            if s.power_fail {Err(ResumeError)} else {Ok(false)}
        })
    }
    fn runtime_active(&self) -> bool { state(|s| !s.inactive) }
    fn gpu_id(&self) -> u32 { 0x100 }
}
unsafe fn nv_rs_gpu_pm_has_resume_failed(_: *const ()) -> bool { false }
unsafe fn nv_rs_modeset_notify_suspend(_: u32) { state(|s| s.display += 1); }
unsafe fn nv_rs_modeset_notify_resume(_: u32) { state(|s| s.display -= 1); }
unsafe fn nv_rs_gpu_owner_wait_diagnostic_open(_: *mut (), ms: u32) -> bool {
    assert_eq!(ms, 5000); state(|s| !s.diagnostic)
}
unsafe fn nv_rs_pci_save_state_master_disabled(_: *mut bindings::device) -> i32 {
    state(|s| s.configs += 1); 0
}
fn restart_later() { state(|s| s.retries += 1); }
use bindings as b;
mod ffi {pub type c_ulong = u64;}
static mut RETRY: () = ();
static mut RESUME: () = ();
fn schedule_resume() {}
struct Driver { driver: () }
static mut DRIVER: Driver = Driver { driver: () };

unsafe fn nv_rs_gpu_pm_is_suspended(_: *const ()) -> bool { state(|s| s.suspended) }
unsafe fn nv_rs_gpu_pm_verify_alive(_: *mut ()) -> i32 { state(|s| {assert!(!s.stopped); if s.lost {EIO} else {0}}) }
fn flush_runtime_error(_: &BoundGpu) {}
fn prepare_system_suspend(_: &BoundGpu, _: u32) -> Result<(), i32> {
    state(|s| {
        assert!(s.gate);
        s.teardowns += 1;
        if s.teardown_error { return Err(EBUSY); }
        s.suspended = true; s.pause = false; s.channels_off = false;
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
    let dev = &mut bindings::device {mutex: ()} as *mut _;
    state(|s| {*s = State::default(); s.keep = 1; before(s)});
    assert_eq!(suspend_system(dev, action), 0);
    if action == STANDBY {
        assert_eq!(suspend_noirq(dev), 0);
        assert_eq!(resume_noirq(dev), 0);
    }
    state(|s| {assert_eq!(s.gate, !s.detached); after(s)});
    let expect_slept = state(|s| !s.detached && !s.asleep && expected.3 == 0);
    let result = resume_after_sleep(dev, action);
    state(|s| {
        assert_eq!((s.saves, s.teardowns, s.resumes, result), expected);
        assert_eq!(s.slept, u32::from(expect_slept));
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
    exercise(unchanged, |s| assert_eq!(s.boosts, [true]), STANDBY, kept);
    state(|s| assert_eq!(s.boosts, [true, false]));
    exercise(unchanged, |s| {s.supply = Some(0); s.keep = 0}, STANDBY, kept);
    for change in [
        (|s: &mut State| s.keep = 0) as fn(&mut State),
        |s| s.inactive = true, |s| s.supply = Some(0), |s| s.supply = Some(-38), |s| s.unused = true,
        |s| s.lost = true, |s| s.stopped = true, |s| s.suspended = true,
    ] { exercise(change, unchanged, STANDBY, ordinary); }
    exercise(|s| {s.keep = 2; s.unused = true; s.supply = Some(0)}, unchanged, STANDBY, kept);
    exercise(|s| s.detached = true, unchanged, STANDBY, (0, 0, 0, 0));
    exercise(unchanged, |s| s.lost = true, STANDBY, (1, 1, 1, 0));
    state(|s| assert_eq!(s.boosts, [true]));
    exercise(unchanged, |s| s.stopped = true, STANDBY, (1, 1, 1, 0));
    exercise(unchanged, |s| {s.stopped = true; s.teardown_error = true}, STANDBY, (1, 1, 0, EIO));
    exercise(unchanged, unchanged, HIBERNATE, ordinary);
    unsafe {pm_suspend_target_state = 3};
    exercise(unchanged, unchanged, STANDBY, ordinary);
    let dev = &mut bindings::device {mutex: ()} as *mut _;
    for (mode, stopped, expected) in [(2, false, EBUSY), (1, false, 1), (2, true, 1)] {
        state(|s| *s = State {keep: mode, stopped, ..State::default()});
        assert_eq!(prepare(dev),expected);
        state(|s| assert!(!s.config));
    }
    unsafe {pm_suspend_target_state = 1};
    for mode in [0,1,2] {
        state(|s| *s = State {keep: mode, save_error: true, ..State::default()});
        assert_eq!(prepare(dev), if mode == 0 {1} else {EIO});
        state(|s| assert!(!s.config));
    }
    state(|s| *s = State {keep: 1, ..State::default()});
    assert_eq!(prepare(dev), 1);
    state(|s| assert!(!s.config));
    assert_eq!(suspend_system(dev,STANDBY),0);
    state(|s| {assert!(!s.config); s.save_error = true;});
    assert_eq!(suspend_noirq(dev), EIO);
    state(|s| assert!(!s.config));
    assert_eq!(resume_after_sleep(dev, STANDBY),0);
    let save = |s: &mut State| {s.save = true; s.supply = Some(0);};
    exercise(save, |s| assert!(s.config && s.asleep && s.gate), STANDBY, (0,0,0,0));
    state(|s| assert!(!s.asleep && !s.pause && s.display == 0));
    for change in [
        (|s: &mut State| s.exported = true) as fn(&mut State),
        |s| s.save_fail = true, |s| s.unused = true, |s| s.unsupported = true,
    ] {
        exercise(|s| {save(s); change(s)}, unchanged, STANDBY, ordinary);
        state(|s| assert_eq!(s.display,0));
    }
    exercise(save, |s| s.restore_fail = true, STANDBY, ordinary);

    let reset = || state(|s| {*s = State::default(); save(s);});
    for succeeds in [true,false] {
        reset();
        assert_eq!(suspend_system(dev,STANDBY),0);
        state(|s| s.power_fail = true);
        assert_eq!(resume_after_sleep(dev,STANDBY), EIO);
        state(|s| {assert!(s.asleep && s.image && s.gate); s.power_fail = !succeeds;});
        complete(dev);
        state(|s| {
            assert!(!s.gate && !s.image);
            assert_eq!((s.asleep,s.pause,s.mappings_failed,s.retries),(!succeeds,!succeeds,!succeeds,u32::from(!succeeds)));
        });
    }
    let event = |e: u32| notify(ptr::null_mut(),e.into(),ptr::null_mut());
    assert_eq!(event(b::PM_POST_SUSPEND),1);
    retry(ptr::null_mut());
    state(|s| assert_eq!(s.retries,3));
    assert_eq!(suspend_system(dev,STANDBY),0);
    state(|s| assert!(s.asleep && s.gate && s.configs == 1 && s.saves == 0));
    assert_eq!(resume_after_sleep(dev,STANDBY),EIO);
    complete(dev);
    state(|s| {assert!(!s.gate && s.asleep); s.power_fail = false; s.gate_busy = true;});
    retry(ptr::null_mut());
    state(|s| {assert_eq!(s.d3,1); s.gate_busy = false;});
    retry(ptr::null_mut());
    state(|s| {assert!(!s.gate && !s.asleep && !s.pause); assert_eq!((s.teardowns,s.resumes),(1,1));});

    reset();
    state(|s| {s.late = true; s.save_fail = true; s.teardown_error = true;});
    assert_eq!(suspend_system(dev,STANDBY),EBUSY);
    state(|s| {assert!(s.pause && s.channels_off && !s.gate); s.teardown_error = false;});
    assert_eq!(suspend_system(dev,STANDBY),0);
    assert_eq!(resume_after_sleep(dev,STANDBY),0);
    state(|s| assert!(!s.pause && !s.channels_off && !s.gate));

    reset();
    state(|s| s.unsupported = true);
    assert_eq!(event(b::PM_SUSPEND_PREPARE),1);
    state(|s| {assert_eq!(s.quiesces,0); s.unsupported = false;});
    assert_eq!(event(b::PM_SUSPEND_PREPARE),1);
    state(|s| assert!(s.pause && s.reserved && s.quiesces == 1));
    assert_eq!(event(b::PM_POST_SUSPEND),1);
    state(|s| {assert!(!s.pause && !s.reserved); s.no_idle = true;});
    assert_eq!(event(b::PM_SUSPEND_PREPARE),1);
    state(|s| assert!(!s.pause && !s.reserved && s.quiesces == 2));
    assert_eq!(event(b::PM_HIBERNATION_PREPARE),1);
    state(|s| assert_eq!((s.cancelled,s.quiesces),(4,3)));

    // The second pass also catches a CUDA user that appeared between passes.
    for all in [true, false] {
        reset();
        state(|s| {s.unused = true; s.starts_between = true; s.all = all;});
        assert_eq!(event(b::PM_SUSPEND_PREPARE), 1);
        state(|s| assert_eq!((s.quiesces, s.reserved), (1, true)));
        assert_eq!(event(b::PM_POST_SUSPEND), 1);
        state(|s| assert!(!s.reserved));
    }
    reset();
    state(|s| {s.all = true; s.unused = true;});
    assert_eq!(event(b::PM_SUSPEND_PREPARE), 1);
    state(|s| assert_eq!((s.quiesces, s.reserved), (1, true)));
    assert_eq!(event(b::PM_POST_SUSPEND), 1);
    reset();
    let mut passes = Passes::default();
    for id in 0..32 {assert!(passes.turn(id));}
    assert!(!passes.turn(32));
    passes.second = true;
    for id in 0..32 {assert!(!passes.turn(id));}
    assert!(passes.turn(32));
    state(|s| s.outgrown = true);
    assert_eq!(prepare(dev), EBUSY);
    state(|s| s.keep = 1);
    assert_eq!(prepare(dev), EBUSY);
    state(|s| s.keep = 2);
    assert_eq!(prepare(dev), 1);
    state(|s| {s.keep = 0; s.save = false;});
    assert_eq!(prepare(dev), 1);
    for failures in [0, 1, 2] {
        reset();
        assert_eq!(event(b::PM_HIBERNATION_PREPARE),1);
        state(|s| {assert!(s.reserved && s.pause); s.failures = failures;});
        assert_eq!(freeze(dev),0);
        assert_eq!(thaw(dev),0);
        complete(dev);
        state(|s| assert!(s.asleep && s.hibernate && s.image && s.gate && s.boosts.is_empty()));
        assert!(IMAGE_MADE.load(std::sync::atomic::Ordering::Acquire));
        assert_eq!(event(b::PM_POST_HIBERNATION),1);
        assert!(!IMAGE_MADE.load(std::sync::atomic::Ordering::Acquire));
        state(|s| {
            assert!(!s.reserved && !s.image && !s.gate && s.teardowns == 0 && s.failures == 0);
            let lost = failures == 2;
            assert_eq!((s.asleep,s.pause,s.mappings_failed,s.retries),(lost,lost,lost,u32::from(lost)));
        });
    }
    reset();
    assert_eq!(freeze(dev),0);
    assert_eq!(thaw(dev),0);
    assert_eq!(freeze(dev),0);
    state(|s| assert!(s.asleep && s.gate && s.image && s.teardowns == 0 && s.configs == 1));
    // The loaded snapshot predates thaw.
    IMAGE_MADE.store(false, std::sync::atomic::Ordering::Release);
    state(|s| s.failures = 1);
    assert_eq!(restore(dev),EIO);
    complete(dev);
    state(|s| assert!(!s.asleep && !s.gate && !s.pause && s.teardowns == 0 && s.display == 0));
    reset();
    state(|s| s.save = false);
    assert_eq!(freeze(dev),0);
    assert_eq!(thaw(dev),0);
    state(|s| assert!(!s.asleep && !s.gate && s.teardowns == 1));

    for held in [false,true] {
        reset();
        state(|s| {s.channels_off = true; s.pause = true; s.diagnostic = held;});
        assert_eq!(event(b::PM_POST_HIBERNATION),1);
        state(|s| assert_eq!((s.pause,s.retries,s.resumes,s.gate),(held,u32::from(held),u32::from(!held),false)));
    }
    state(|s| s.teardown_error = true);
    retry(ptr::null_mut());
    state(|s| {assert!(!s.gate && s.pause && s.resumes == 0); s.teardown_error = false;});
    retry(ptr::null_mut());
    state(|s| assert!(!s.gate && !s.pause && s.resumes == 1));
    reset();
    assert_eq!(suspend_system(dev,STANDBY),0);
    state(|s| {s.restore_fail = true; s.teardown_error = true;});
    assert_eq!(resume_after_sleep(dev,STANDBY),EIO);
    state(|s| assert!(s.gate));
    complete(dev);
    state(|s| assert!(!s.gate && s.channels_off && s.pause));
}
"""


class S2idleKeepGpu(unittest.TestCase):
    def test_sleep_buffer(self):
        fixture = Path(__file__).with_name("sleep_buffer_fixture.rs").read_text()
        scrub = (KERNEL.parent / "src/nvidia/kernel/ga10x_scrub.rs").read_text()
        poll = (KERNEL.parent / "src/nvidia/src/gpu/bar0_poll.rs").read_text()
        fixture += "\nmod bar0_poll { pub const " + function(poll, "is_pri_fault_word") + "}"
        fixture += "\n" + function(scrub, "copy_sleep_chunks")
        run_rust_case(fixture.replace('#[path = "../../', f'#[path = "{KERNEL.parent}/'),
                      "sleep_buffer")

    def test_try_enter_does_not_wait_during_suspend(self):
        gate = (KERNEL.parent / "src/nvidia/kernel/entry_gate.rs").read_text()
        program = gate[:gate.index("#[cfg(any(nv_rs_unified, nv_rs_edu_gate))]")] + """
mod b { pub const EAGAIN: u32 = 11; }
static GATE: Gate = Gate::new();
#[derive(Debug)]
struct Entry(());
impl Drop for Entry {
    fn drop(&mut self) {assert!(!GATE.leave());}
}
""" + function(gate, "try_enter", "    ") + """
fn main() {
    let mut holders = Holders::new();
    holders.prepare();
    drop(try_enter().unwrap());
    holders.close(&GATE, 1, || unreachable!()).unwrap();
    assert_eq!(try_enter().unwrap_err(), -11);
    assert!(GATE.drained());
    assert!(holders.release(&GATE, 1));
    drop(try_enter().unwrap());
}
"""
        run_rust_case(program, "try_enter")

    def test_decision_and_resume(self):
        source = (KERNEL / "nvidia/pci_driver_native.rs").read_text()
        callbacks = source[source.index("pub(super) static PM_OPS:"):].split("};", 1)[0]
        for name in ("prepare", "complete", "suspend", "suspend_noirq", "resume_noirq", "resume", "freeze", "thaw", "restore"):
            self.assertIn(f"{name}: Some({name}),", callbacks)
        funcs = ("suspend_target", "running", "session_alive", "system_supplied", "stays_on",
                 "save_config", "suspend_noirq", "resume_noirq", "prepare", "can_save",
                 "save_session", "restore_saved", "resume_saved", "resume_last", "complete", "freeze", "thaw", "restore", "restart_blocked",
                 "restart_asleep", "recover_idle_session", "suspend_system", "resume_after_sleep")
        body = "\n".join(function(source, name, "    ") for name in funcs)
        worker = source[source.index("    mod sleep_work {"):]
        body += worker[worker.index("        #[derive(Default)]"):worker.index('        unsafe extern "C" fn visit(')]
        body += "\n".join(function(worker, name, "        ") for name in
                          ("visit", "visit_devices", "retry", "notify"))
        cfg = ("nv_rs_unified", "CONFIG_SUSPEND")
        run_rust_case(PRELUDE + body + MAIN, "s2idle_keep_gpu", cfg=cfg + ("CONFIG_POWER_SUPPLY",))
        run_rust_case(PRELUDE + body + MAIN, "s2idle_keep_gpu modular", cfg=cfg + ("CONFIG_POWER_SUPPLY_MODULE",))
        absent = """
fn main() {
    exercise(|_| {}, |_| {}, STANDBY, (0, 1, 1, 0));
    exercise(|_| {}, |_| {}, HIBERNATE, (0, 1, 1, 0));
    exercise(|s| s.keep = 2, |_| {}, STANDBY, (1, 0, 0, 0));
}
"""
        run_rust_case(PRELUDE + body + MAIN.split("fn main()")[0] + absent,
                      "s2idle_keep_gpu unavailable", cfg=cfg)


if __name__ == "__main__":
    unittest.main()
