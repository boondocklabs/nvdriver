# SPDX-License-Identifier: MIT
"""Run Rust runtime PM and sleep policy with Linux callback fixtures.

System PM and hibernation use the full Rust fixture in test_s2idle_keep_gpu.
"""
import unittest

from native_fixture import KERNEL, function, run_rust_case


class PciDriverPmHostTests(unittest.TestCase):
    def test_sleep_save_parameter(self):
        source = (KERNEL / "nvidia/gpu_owner_params.rs").read_text()
        mode = source[source.index("#[derive(Clone, Copy, PartialEq, Eq)]\n#[repr(i32)]\npub(crate) enum SleepSave"):
                      source.index("#[cfg(nv_rs_unified)]\nstatic SLEEP_SAVE_OPS")]
        run_rust_case(r"""
#![allow(non_camel_case_types)]
use std::{ffi::{c_char,CStr},ptr};
mod bindings {
    use super::*;
    pub const EINVAL:u32 = 22;
    #[derive(Copy,Clone)]
    pub struct Argument {pub arg:*mut ()}
    #[derive(Copy,Clone)]
    pub struct kernel_param {pub __bindgen_anon_1: Argument}
    pub unsafe fn param_set_bool(s:*const c_char, kp:&kernel_param)->i32 {
        // SAFETY: Linux would receive a NUL-terminated module argument.
        let on = match unsafe {CStr::from_ptr(s)}.to_bytes() {
            b"on" | b"yes" | b"Y" | b"true" => true,
            b"off" | b"no" | b"N" | b"false" => false,
            _ => return -22,
        };
        // SAFETY: the adapter points the descriptor at the temporary bool.
        unsafe {kp.__bindgen_anon_1.arg.cast::<bool>().write(on)};
        0
    }
}
""" + mode + r"""
fn main() {
    let param = bindings::kernel_param {__bindgen_anon_1:
        bindings::Argument {arg:(&raw mut SLEEP_SAVE_VRAM).cast()}};
    // SAFETY: this is a single-threaded sysfs parameter fixture.
    unsafe {
        assert_eq!(SLEEP_SAVE_VRAM as i32,0);
        assert_eq!(set_sleep_save_vram(ptr::null(),&param),0);
        assert_eq!(SLEEP_SAVE_VRAM as i32,1);
        for (arg,val) in [(c"0",0),(c"1",1),(c"2",2),(c"2\n",2),(c"0\n",0),
             (c"on",1),(c"yes",1),(c"Y",1),(c"true",1),(c"off",0),(c"no",0),(c"N",0),(c"false",0)] {
            assert_eq!(set_sleep_save_vram(arg.as_ptr(), &param),0);
            assert_eq!(SLEEP_SAVE_VRAM as i32,val);
        }
        for bad in [c"3",c"02",c"10",c"x",c"1foo",c"2 ",c"2\n\n",c"2\r\n",c"0x1",c"-1",c"",c"bad"] {
            assert_eq!(set_sleep_save_vram(bad.as_ptr(),&param),-22);
            assert_eq!(SLEEP_SAVE_VRAM as i32,0);
        }
    }
}
""", "sleep_save_vram_param", cfg=("nv_rs_unified",))

    def test_runtime_pm_suspend_resume(self):
        source = (KERNEL / "nvidia/pci_driver_native.rs").read_text()
        runtime = "\n".join("unsafe " + function(source, name, "    ")
                            for name in ("runtime_suspend", "runtime_resume"))
        runtime += "\n".join(function(source, name, "    ")
                             for name in ("prepare_peer_suspend", "verified_ready"))
        run_rust_case(r"""
#![allow(non_camel_case_types,dead_code,unused_unsafe)]
use std::{cell::RefCell,sync::atomic::AtomicBool,ptr};
const EAGAIN:i32=-11;
const EIO:i32=-5;
const EBUSY:i32=-16;
const FROM_SYSTEM:u32=4;
const QUARANTINE_PERMANENT:u32=2;
#[derive(Default)]
struct State {
    absent:bool, asleep:bool, busy:bool, lost:bool, quarantined:bool, restart_error:bool,
    drain_error:bool, commit_error:bool, decision:i32, power_error:i32, flags:u32, log:Vec<&'static str>,
}
thread_local! {static STATE: RefCell<State> = RefCell::new(State::default());}
fn state<T>(op: impl FnOnce(&mut State)->T)->T {STATE.with_borrow_mut(op)}
fn log(event:&'static str) {state(|s|s.log.push(event))}
mod bindings {pub type device = ();}
mod ga10x {pub fn asleep(_:u32)->bool {super::state(|s|s.asleep)}}
mod gpu_owner_native {
    use super::*;
    pub fn pm_parked(_: &())->&AtomicBool {static PARKED:AtomicBool=AtomicBool::new(true);&PARKED}
}
struct Device(*mut ());
fn drain_deadline() -> usize {42}
mod bar1 {
    use super::*;
    pub fn pm_bar1_begin(_:u32)->(u64,u64) {log("bar1-begin");(5,6)}
    pub fn revoke_runtime_userd(_:u32,lost:bool)->i32 {assert!(lost);log("revoke");0}
    pub fn revoke_runtime_userd_bounded(_:u32,lost:bool,deadline:usize)->i32 {
        assert!(!lost);assert_eq!(deadline,42);log("bar1-drain");0
    }
    pub fn rollback_pm_bar1_bounded(_:u32,deadline:usize,active:bool,g:u64,seq:u64) {
        assert_eq!((deadline,active,g,seq),(42,true,5,6));log("bar1-rollback")
    }
    pub fn commit_pm_bar1_suspend(_:u32){log("bar1-commit")}
    pub fn runtime_userd_ready(_:u32,verified:bool) {assert!(verified);log("ready")}
    pub fn block_pm_bar1_admission(_:u32){log("bar1-block")}
    pub fn restore_bar1_suspend(_:u32){log("bar1-restore")}
}
mod dmabuf {
    use super::*;
    pub fn block_pdev_pm(_:*mut ())->u64 {log("dma-block");4}
    pub fn quiesce_pdev_bounded(_:*mut (),deadline:usize,permanent:bool)->Result<(),i32> {
        assert_eq!((deadline,permanent),(42,false));log("dma-drain");
        state(|s|if s.drain_error {Err(EBUSY)} else {Ok(())})
    }
    pub fn restore_pdev_bounded(_:*mut (),deadline:usize,g:u64) {
        assert_eq!((deadline,g),(42,4));log("dma-rollback")
    }
    pub fn commit_pdev_suspend_bounded(_:*mut (),deadline:usize)->Result<(),i32> {
        assert_eq!(deadline,42);log("dma-commit");
        state(|s|if s.commit_error {Err(EBUSY)} else {Ok(())})
    }
    pub fn restore_pdev(_:*mut ()){log("dma-restore")}
}
impl Device {fn dev(&self)->*mut () {ptr::dangling_mut()}}
struct BoundGpu {owner:*mut (), state:*mut (), pci:Device}
enum ResumeError {Runtime(i32)}
impl ResumeError {fn log(&self,_:*mut ()) {log("failed")}}
impl BoundGpu {
    fn from_device(dev:*mut ())->Option<Self> {
        state(|s|(!s.absent).then_some(Self{owner:dev,state:dev,pci:Device(dev)}))
    }
    fn gpu_id(&self)->u32 {9}
    fn power_down(&self,runtime:bool)->i32 {
        assert!(runtime); log("d3"); state(|s|s.power_error)
    }
    fn runtime_active(&self)->bool {true}
    fn rollback_power(&self,disable:bool) {log(if disable {"disable"} else {"rollback"})}
    fn restore_pci(&self,_:u32)->Result<bool,ResumeError> {log("d0");Ok(state(|s|s.lost))}
    fn restart_runtime(&self,_:u32,_:bool)->Result<(),ResumeError> {
        log("restart");
        if state(|s|s.restart_error) {Err(ResumeError::Runtime(-1))} else {Ok(())}
    }
}
fn schedule_runtime_error(_: &BoundGpu,_:u32){log("retry")}
fn nv_rs_gpu_owner_trylock_diagnostic_open(_:*mut ())->bool { !state(|s|s.busy) }
fn nv_rs_gpu_owner_unlock_diagnostic_open(_:*mut ()) {log("unlock")}
fn nv_rs_gpu_pm_runtime_suspend(_:*mut (),active:bool,_:&AtomicBool)->i32 {
    assert!(active);state(|s|s.decision)
}
fn nv_rs_gpu_pm_verify_alive(_:*mut ())->i32 {state(|s|i32::from(s.lost))}
fn nv_rs_rmapi_revoke_runtime_userd(_:u32,_:bool){log("revoke")}
fn nv_rs_gpu_owner_pci_get(owner:*mut ())->*mut (){owner}
fn nv_rs_pci_revoke_bus_master_for_suspend(_:*mut ()){log("no_dma")}
fn nv_rs_pci_put(_:*mut ()){log("put")}
fn nv_rs_gpu_pm_mark_suspend_teardown_skipped(_:u32){log("skipped")}
fn nv_rs_gpu_owner_runtime_stop_bounded(_:*mut (),ms:u32){assert_eq!(ms,10000);log("bounded")}
fn nv_rs_gpu_owner_runtime_stop(_:*mut ()){log("stop")}
fn nv_rs_gpu_pm_suspend_cleanup(_:u32,_:bool){log("cleanup")}
fn nv_rs_pci_advance_suspend_dma_gen(_:*mut ()){log("generation")}
fn nv_rs_gpu_pm_quarantine_state(_:u32)->u32 {state(|s|if s.quarantined {2} else {0})}
fn nv_rs_gpu_pm_retry_retained_cleanup(_:u32){log("retained")}
fn nv_rs_gpu_pm_runtime_resume_begin(_:*mut (),flags:&mut u32)->i32 {
    state(|s|{*flags=s.flags;s.decision})
}
fn nv_rs_rmapi_runtime_userd_ready(_:u32,_:bool){log("ready")}
fn nv_rs_rmapi_engine_events_later(){log("events")}
fn nv_rs_gpu_pm_runtime_resume_finish(_:*mut ()){log("finish")}
fn nv_rs_modeset_notify_resume(_:u32){log("modeset")}
""" + runtime + r"""
fn main(){
    // SAFETY: the fixture retains the mock device during synchronous PM callbacks.
    let suspend=|| unsafe {runtime_suspend(ptr::dangling_mut())};
    let resume=|| unsafe {runtime_resume(ptr::dangling_mut())};
    let reset=||state(|s|*s=State{decision:1,..State::default()});
    let check=|want:&[&str]|state(|s|assert_eq!(std::mem::take(&mut s.log),want));
    reset();state(|s|s.absent=true);assert_eq!(suspend(),0);assert_eq!(resume(),0);
    reset();state(|s|s.asleep=true);assert_eq!(suspend(),EBUSY);
    reset();state(|s|s.busy=true);assert_eq!(suspend(),EBUSY);
    check(&[]);
    for (decision,want) in [(0,0),(EAGAIN,EAGAIN),(-1,EIO)] {
        reset();state(|s|s.decision=decision);assert_eq!(suspend(),want);check(&["unlock"]);
    }
    reset();state(|s|s.drain_error=true);assert_eq!(suspend(),EBUSY);
    check(&["dma-block","bar1-begin","bar1-drain","dma-drain","dma-rollback","bar1-rollback","finish","unlock"]);
    reset();state(|s|s.commit_error=true);assert_eq!(suspend(),EBUSY);
    check(&["dma-block","bar1-begin","bar1-drain","dma-drain","dma-commit","dma-rollback","bar1-rollback","finish","unlock"]);
    reset();assert_eq!(suspend(),0);check(&["dma-block","bar1-begin","bar1-drain","dma-drain","dma-commit","bar1-commit","stop","cleanup","generation","put","d3","unlock"]);
    assert_eq!(resume(),0);check(&["d0","ready","restart","finish","bar1-restore","dma-restore"]);
    reset();state(|s|s.lost=true);assert_eq!(suspend(),0);
    check(&["revoke","no_dma","put","skipped","bounded","d3","unlock"]);
    assert_eq!(resume(),0);check(&["d0","ready","restart","events","finish","bar1-restore","dma-restore"]);
    reset();state(|s|s.flags=FROM_SYSTEM);assert_eq!(resume(),0);
    check(&["d0","ready","restart","finish","bar1-restore","dma-restore","modeset"]);
    reset();state(|s|s.quarantined=true);assert_eq!(resume(),EIO);check(&["retained","rollback"]);
    reset();state(|s|s.restart_error=true);assert_eq!(resume(),EIO);
    check(&["d0","ready","restart","failed","bar1-block","disable","retry"]);
    reset();state(|s|s.power_error=EIO);assert_eq!(suspend(),EBUSY);
    state(|s|s.restart_error=true);assert_eq!(suspend(),EIO);
}
""", "runtime_pm", cfg=("nv_rs_unified",))
