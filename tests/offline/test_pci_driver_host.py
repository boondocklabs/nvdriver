# SPDX-License-Identifier: MIT
"""Probe, remove, AER, and registration paths of the Rust PCI driver."""
import unittest

from native_fixture import KERNEL, function, run_rust_case


FIXTURE = r"""
#![allow(non_camel_case_types,non_upper_case_globals,unused_unsafe,unused_variables,dead_code)]
extern crate self as kernel;
use std::{cell::RefCell,ffi::{c_char,c_void,CStr},mem::MaybeUninit,ptr};
#[macro_export]
macro_rules! pr_warn { ($($t:tt)*) => {} }
macro_rules! dev_log { ($($t:tt)*) => {()} }
#[derive(Default)]
struct State {
    blocked:bool, fail:&'static str, events:Vec<&'static str>, asleep:bool,
    unpublished:bool, deferred:bool, busy:bool, owner:*mut c_void,
}
thread_local! {static STATE: RefCell<State> = RefCell::new(State::default());}
fn state<T>(op:impl FnOnce(&mut State)->T)->T {STATE.with_borrow_mut(op)}
fn event(name:&'static str)->i32 {
    state(|s|{s.events.push(name);if name==s.fail {-5} else {0}})
}
fn reset(fail:&'static str){state(|s|*s=State{fail,..State::default()})}
fn check(expected:&[&str]) {
    state(|s|assert_eq!(std::mem::take(&mut s.events),expected))
}
const ENODEV:i32=-19;
static mut PCI_TARGET:*const c_char=c"*".as_ptr();
struct Driver {driver: ()}
static mut DRIVER:Driver=Driver{driver:()};
struct Key;
impl Key {fn get(&self)->*mut () {ptr::dangling_mut()} fn as_ptr(&self)->*mut () {self.get()}}
macro_rules! static_lock_class {() => {Key}}
static AER_BOOT_WAIT:(Key,)=(Key,);
mod bindings {
    use super::*;
    pub static mut __this_module:()=();
    pub fn __init_waitqueue_head(_:*mut (),_:*const c_char,_:*mut ()){}
    pub fn __pci_register_driver(_:*mut Driver,_:*mut (),_:*const c_char)->i32 {event("pci+")}
    pub fn pci_unregister_driver(_:*mut Driver){event("pci-");}
    pub struct pci_device_id;
    pub const ENODEV:u32=19;
    pub type pci_channel_state_t=u32;
    pub type pci_ers_result_t=u32;
    pub const pci_channel_io_perm_failure:u32=5;
    pub const pci_ers_result_PCI_ERS_RESULT_DISCONNECT:u32=2;
    pub const pci_ers_result_PCI_ERS_RESULT_NEED_RESET:u32=1;
    #[derive(Default)]
    pub struct device {}
    #[derive(Default)]
    pub struct pci_dev {
        pub dev:device, pub vf:u32, pub class:u32, pub vendor:u16,pub device:u16,
        pub subsystem_vendor:u16,pub subsystem_device:u16,
    }
    impl pci_dev {pub fn is_virtfn(&self)->u32 {self.vf}}
    pub fn dev_get_drvdata(_:*mut device)->*mut c_void {state(|s|s.owner)}
    pub fn dev_set_drvdata(_:*mut device,owner:*mut c_void) {state(|s|s.owner=owner)}
    pub fn pci_clear_master(_:*mut pci_dev){event("no-dma");}
    pub fn udelay(n:u32){assert_eq!(n,1)}
}
use bindings::{pci_dev, device};
mod acpi_power_native {
    use super::*;
    pub fn init(){event("acpi+");}
    pub fn exit(){event("acpi-");}
    pub fn register(_:*mut pci_dev,_:u32)->i32 {event("acpi")}
    pub fn unregister(_:*mut pci_dev){event("unacpi");}
}
mod retained_native {
    use super::*;
    pub fn init(){}
    pub fn blocked(_:*mut device)->bool {state(|s|s.blocked)}
    pub fn register(_:*mut ())->i32 {event("retained+")}
    pub fn unregister(_:*mut ()){event("retained-");}
}
mod power {
    use super::*;
    pub fn register()->i32 {event("pm+")}
    pub fn unregister(){event("pm-");}
}
mod pci_adapter_native {
    pub mod rtd3 {
        use super::super::*;
        pub fn init(){}
        pub fn register(_:*mut pci_dev,_:*mut ())->Result<(),i32> {status(event("rtd3"))}
        pub fn retire(_:*mut pci_dev){event("retire");}
        pub fn arm(_:*mut device){event("arm");}
        pub fn disarm(_:*mut device){event("disarm");}
    }
    pub mod ordering {pub fn drain(){crate::event("drain");}}
    pub use crate::nv_rs_pci_put;
}
mod uvm_device_native {
    pub mod workers {
        pub fn flush_hmm_reclaim(){crate::event("hmm-flush");}
        pub fn stop_backing_reclaim(){crate::event("stop-reclaim");}
    }
}
mod gpu_owner_native {
    pub use crate::nv_rs_gpu_owner_pci_get;
    pub struct Owner;
    pub mod runtime {
        pub fn drain_before_remove(_: &super::Owner) -> i32 {crate::event("join")}
    }
    impl Owner {
        pub fn session_id(&self)->u64 {42}
        pub fn set_rm_minor(&self,n:i32){assert_eq!(n,0);}
        pub fn close_access(&self){crate::event("closed");}
        pub fn take_modeset_resume(&self) {} pub fn set_aer_drained(&self,ok:bool) {crate::event(if ok {"drained"} else {"draining"});}}
}
fn drain_deadline()->usize {77}
mod dmabuf {
    use super::*;
    pub const BLOCK_AER:u32=1;
    pub const BLOCK_ALL:u32=15;
    pub fn register_block_pdev(_:*mut pci_dev)->Result<(),i32> {status(event("block+"))}
    pub fn unregister_block_pdev(_:*mut pci_dev){event("block-");}
    pub fn block_pdev_reason(_:*mut pci_dev,reason:u32,set:bool) {
        assert_eq!(reason,if set {BLOCK_AER} else {BLOCK_ALL});
        event(if set {"block"} else {"clear"});
    }
    pub fn quiesce_pdev_bounded(_:*mut pci_dev,d:usize,permanent:bool)->Result<(),i32> {
        assert_eq!((d,permanent),(77,false));status(event("drain-dma"))
    }
    pub fn commit_pdev_suspend_bounded(_:*mut pci_dev,d:usize)->Result<(),i32> {
        assert_eq!(d,77);status(event("commit-dma"))
    }
    pub fn invalidate_pdev_nowait(_:*mut pci_dev){event("invalidate");}
}
mod bar1 {
    use super::*;
    pub fn block_pm_bar1_admission(_:u32){event("bar1-block");}
    pub fn runtime_retirement_pending(_:u32)->bool {state(|s|s.fail=="retiring")}
    pub fn schedule_revoke_lost(_:u32){event("lost");}
    pub fn revoke_runtime_userd_bounded(_:u32,lost:bool,d:usize)->i32 {
        assert_eq!(d,77);event(if lost {"lost-revoke"} else {"bar1-drain"})
    }
    pub fn commit_pm_bar1_suspend_bounded(_:u32,d:usize)->i32 {assert_eq!(d,77);event("bar1-commit")}
}
mod binding {
    pub fn has_vram_publisher(vendor:u16,device:u16)->bool {vendor==0x10de && device==0x1dba}
}
mod modeset_exports {
    use super::*;
    pub fn note_gpu_probe(_:*mut pci_dev,id:u32,session:u64) {
        assert_eq!((id,session),(7,42));event("session+");
    }
    pub fn note_gpu_quiescence(id:u32,session:u64,clean:bool)->bool {
        assert_eq!((id,session),(7,42));event(if clean {"clean"} else {"quarantine"});true
    }
}
mod gsp_bringup {
    pub fn nv_rs_gpu_pm_suspend_cleanup(id:u32,remove:bool)->i32 {
        assert_eq!((id,remove),(7,true));crate::event("cleanup")
    }
}
mod modeset_ffi {pub fn nv_rs_modeset_unregister_gpu(_:u32){crate::event("modeset-");}}
mod entry_gate {pub fn open(_:*mut crate::device){crate::event("gate");}}
mod ga10x {
    use super::*;
    pub fn asleep(_:u32)->bool {state(|s|s.asleep)}
    pub fn sleep_restore(_:u32,powered:bool){assert!(!powered);event("discard");}
    pub fn sleep_reserve(_:u32,reserve:bool){assert!(!reserve);event("unreserve");}
}
mod rmapi_node {
    use super::*;
    pub fn nv_rs_rmapi_hwmon_registered(id:u32){assert_eq!(id,7);}
    pub fn defer_pci_dma_unmap(_:*mut c_void)->bool {state(|s|s.deferred)}
}
mod rmapi_ioctl_native {
    pub mod rmapi_pci_node {
        use super::super::*;
        pub fn add_owned(_:*mut pci_dev,_:u32,_:*mut c_void)->i32 {event("node+")}
        pub fn remove_pci_node(_:*mut pci_dev)->Option<u32> {
            event("node-");state(|s|s.unpublished.then_some(7))
        }
        pub fn unmap_device_dma(_:*mut device){event("unmap");}
        pub fn release_unpublished_telemetry(_:u32){event("telemetry-");}
    }
}
fn nv_rs_pci_init_retained(){}
fn nv_rs_gpu_owner_queue_init()->i32 {event("queue+")}
fn nv_rs_gpu_owner_queue_destroy(){event("queue-");}
pub fn nv_rs_gpu_owner_pci_get(owner:*mut c_void)->*mut c_void {owner}
pub fn nv_rs_pci_put(_:*mut c_void){event("put");}
fn nv_rs_pci_gpu_id(_:*mut c_void)->u32 {7}
fn nv_rs_pci_mark_removed(_:*mut c_void){event("removed");}
fn nv_rs_gpu_owner_remove(_:*mut c_void){event("owner-");}
fn nv_rs_gpu_owner_register_open(_:*mut c_void)->i32 {event("open")}
fn nv_rs_pci_get(_:*mut c_void)->bool {true}
fn nv_rs_pci_admitted(_:u8,_:u32,_:u16,_:u16,_:u16,_:u16,_:bool)->bool {event("admit")==0}
fn nv_rs_pci_open(dev:*mut c_void,out:&mut *mut c_void)->i32 {*out=dev;event("lease")}
fn nv_rs_pci_read32(_:*mut c_void,off:u64,out:&mut u32)->i32 {
    *out=0x16000000;
    event(match off {0=>"boot0",4=>"boot1",0xa00=>"boot42",_=>panic!()})
}
fn nv_rs_gpu_owner_create(dev:*mut c_void,_:&ProbeInfo,out:&mut *mut c_void)->i32 {*out=dev;event("owner+")}
fn nv_rs_rmapi_node_gpu_reader(_:*mut c_void,_:Option<fn()>,_:Option<fn()>,_:*mut c_void)->i32 {event("reader")}
fn rmapi_read(){}
fn rmapi_put(){}
fn nv_rs_hwmon_register_dev(_:*mut c_void,_:u32)->i32 {event("hwmon+")}
fn nv_rs_hwmon_unregister_dev(_:*mut c_void){event("hwmon-");}
struct VramRemoval;
fn nv_rs_vram_export_remove(_:*mut pci_dev,_:*mut VramRemoval){event("vram-");}
fn nv_rs_vram_export_remove_done(_:*mut VramRemoval){event("vram-done");}
fn nv_rs_gpu_owner_runtime_stop_bounded(_:*mut c_void,ms:u32)->bool {
    assert!(matches!(ms,3000|10000));event("stop")==0
}
fn nv_rs_gpu_owner_set_aer_recovering(_:*mut c_void,set:bool){assert!(set);event("aer");}
fn nv_rs_gpu_owner_trylock_diagnostic_open(_:*mut c_void)->bool {!state(|s|s.busy)}
fn nv_rs_gpu_owner_unlock_diagnostic_open(_:*mut c_void){event("unlock");}
fn nv_rs_pci_revoke_bus_master_for_suspend(_:*mut c_void){event("revoke");}
fn nv_rs_gpu_pm_mark_suspend_teardown_skipped(id:u32){assert_eq!(id,7);event("skipped");}
"""


class PciDriverHostTests(unittest.TestCase):
    def test_pci_driver_probe_sriov_remove_shutdown_and_aer(self):
        src = (KERNEL / "nvidia/pci_driver_native.rs").read_text()
        info = src[src.index("struct ProbeInfo {"):].split("\n}",1)[0] + "\n}"
        lease = src[src.index("struct ProbeLease("):src.index('unsafe extern "C" fn rmapi_read(')]
        dev = "struct Device(*mut pci_dev); impl Device {fn targeted(&self)->bool {true}\n"
        dev += "\n".join(function(src, name, "    ") for name in ("dev", "owner", "gpu_id", "probe_info")) + "}"
        body = "\n".join(function(src, name) for name in
                         ("probe_device", "nv_rs_pci_driver_register", "nv_rs_pci_driver_unregister"))
        for name in ("probe", "remove", "shutdown", "aer_error_detected", "aer_disconnect"):
            body += "\nunsafe " + function(src, name)
        for level in ("info", "warn", "err"):
            body = body.replace(f"bindings::_dev_{level}(", "dev_log!(")
        run_rust_case(FIXTURE + info + dev + lease + body + r"""
fn main() {
    for (fail,want) in [
        ("queue+", &["queue+"][..]),
        ("pci+", &["queue+","acpi+","pci+","acpi-","queue-"]),
        ("retained+", &["queue+","acpi+","pci+","retained+","pci-","acpi-","queue-"]),
        ("pm+", &["queue+","acpi+","pci+","retained+","pm+","retained-","pci-","acpi-","queue-"]),
    ] {
        reset(fail); assert_eq!(nv_rs_pci_driver_register(),-5);check(want);
    }
    reset(""); assert_eq!(nv_rs_pci_driver_register(),0);
    check(&["queue+","acpi+","pci+","retained+","pm+"]);
    let mut p=pci_dev::default();
    p.vf=1;
    // SAFETY: the test retains this mock PCI function through all callbacks.
    unsafe {
        assert_eq!(probe(&mut p,ptr::null()),-19);
        p.vf=0;
        state(|s|s.blocked=true);
        assert_eq!(probe(&mut p,ptr::null()),-19);
        check(&[]);
        for (failure,tail) in [
            ("boot1",&["boot1","removed","put"][..]),
            ("owner+",&["owner+","removed","put","block-"]),
            ("rtd3",&["rtd3","unacpi","owner-","block-"]),
            ("open",&["open","retire","unacpi","owner-","block-"]),
        ] {
            reset(failure);
            assert_eq!(probe(&mut p,ptr::null()),-5);
            state(|s|assert!(s.events.ends_with(tail)));
        }
        reset("reader");
        assert_eq!(probe(&mut p,ptr::null()),0);
        check(&["admit","lease","boot0","boot1","boot42","block+","owner+","acpi","rtd3","open",
                "session+","node+","reader","put","hwmon+","arm"]);
        assert_eq!(aer_error_detected(&mut p,0),1);
        check(&["put","no-dma","draining","aer","block","bar1-block","unlock","stop","no-dma",
                "bar1-drain","drain-dma","bar1-commit","commit-dma","drained"]);
        for failure in ["retiring","bar1-drain","drain-dma","bar1-commit","commit-dma"] {
            state(|s|s.fail=failure);
            assert_eq!(aer_error_detected(&mut p,0),2);
            state(|s|{
                assert!(s.events.ends_with(&["lost","invalidate"]));
                assert!(!s.events.contains(&"drained"));s.events.clear();
            });
        }
        state(|s|{s.fail="";s.busy=true});
        assert_eq!(aer_error_detected(&mut p,5),2);
        check(&["put","no-dma","draining","aer","block","bar1-block","revoke","put","put",
                "skipped","stop","no-dma","lost-revoke","invalidate"]);
        state(|s|{s.busy=false;s.fail="stop"});
        assert_eq!(aer_error_detected(&mut p,0),2);
        check(&["put","no-dma","draining","aer","block","bar1-block","unlock","stop","closed","no-dma","lost","invalidate"]);
        shutdown(&mut p);check(&["put","modeset-","stop","no-dma"]);
        state(|s|{s.asleep=true;s.unpublished=true});
        remove(&mut p);
        check(&["gate","disarm","unacpi","vram-","hwmon-","put","put","discard","put",
               "unreserve","node-","put","join","cleanup","clean","unmap","put","retire","clear","block-","owner-","telemetry-","vram-done","hmm-flush"]);
        remove(&mut p);check(&["gate"]);
        reset("");assert_eq!(probe(&mut p,ptr::null()),0);
        state(|s|{s.events.clear(); s.deferred=true; s.fail="join";});
        remove(&mut p);
        check(&["gate","disarm","unacpi","vram-","hwmon-","put","put","unreserve","node-",
               "put","join","cleanup","quarantine","put","retire","clear","block-","owner-","vram-done","hmm-flush"]);
    }
    nv_rs_pci_driver_unregister();
    check(&["pm-","stop-reclaim","retained-","pci-","acpi-","queue-","drain"]);
}
""", "pci_probe_remove_aer", cfg=("nv_rs_unified","CONFIG_PM_SLEEP"))
