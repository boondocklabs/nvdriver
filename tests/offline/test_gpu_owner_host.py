# SPDX-License-Identifier: MIT
"""Exercise native GPU owner admission, parameter validation and retry budgets."""
import unittest

from _pmu_bringup_harness import compile_and_run
from native_fixture import KERNEL, function, run_rust_case


class GpuOwnerHostTests(unittest.TestCase):
    def test_diagnostic_open_and_voltage(self):
        owner = (KERNEL / "nvidia/gpu_owner_native.rs").read_text()
        runtime = (KERNEL / "nvidia/gpu_runtime_native.rs").read_text()
        params = (KERNEL / "nvidia/gpu_owner_params.rs").read_text()
        queries = "".join(function(runtime, name, "    ") for name in
                          ("started", "has_task", "blocks_open"))
        run_rust_case(r"""
use std::{ptr, cell::UnsafeCell, sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, Ordering}};
const EBUSY:i32 = -16;
const ENODEV:i32 = -19;
static OPENS:AtomicU32 = AtomicU32::new(0);
static mut V100_P0_VOLT_UV:u32 = 0;
#[derive(Default)]
struct Runtime {
    stopping:AtomicBool, aer:AtomicBool, started:AtomicBool, task:AtomicPtr<()>, lock:UnsafeCell<bool>,
}
struct MutexGuard;
impl MutexGuard {
    fn try_lock(locked:*mut bool)->Option<Self> {
        // SAFETY: the stack owner pins this simulated lock through the call.
        (!unsafe{*locked}).then_some(Self)
    }
}
#[derive(Default)]
struct Owner {open_removing:AtomicBool, runtime:Runtime, key:UnsafeCell<u32>}
unsafe fn nv_rs_gpu_first_open(key:*mut u32)->i32 {
    assert!(!key.is_null());
    OPENS.fetch_add(1, Ordering::Relaxed);
    -5
}
impl Runtime {
""" + queries + "\n}\n" + function(owner, "open_gpu_locked") + function(params, "v100_p0_volt_uv") + r"""
fn main() {
    let mut o = Owner::default();
    *o.runtime.lock.get_mut() = true;
    assert_eq!(open_gpu_locked(&o), EBUSY);
    *o.runtime.lock.get_mut() = false;
    assert_eq!(open_gpu_locked(&o), -5);
    o.runtime.task.store(ptr::dangling_mut(), Ordering::Release);
    assert_eq!(open_gpu_locked(&o), EBUSY);
    o.runtime.started.store(true, Ordering::Release);
    assert_eq!(open_gpu_locked(&o), 0);
    for blocker in [&o.runtime.stopping, &o.runtime.aer] {
        blocker.store(true, Ordering::Release);
        assert_eq!(open_gpu_locked(&o), EBUSY);
        blocker.store(false, Ordering::Release);
    }
    o.open_removing.store(true, Ordering::Release);
    assert_eq!(open_gpu_locked(&o), ENODEV);
    assert_eq!(OPENS.load(Ordering::Relaxed), 1);
    for (input, expected) in [(0,0),(1,800000),(800000,800000),(900000,900000),
                              (1050000,1050000),(u32::MAX,1050000)] {
        // SAFETY: this single-threaded fixture owns the module parameter.
        unsafe { V100_P0_VOLT_UV = input };
        assert_eq!(v100_p0_volt_uv(), expected);
    }
}
""", "gpu_owner_open")

    def test_owner_pci_lease_and_identity(self):
        owner = (KERNEL / "nvidia/gpu_owner_native.rs").read_text()
        queries = "\n".join("unsafe " + function(owner, name) for name in (
            "owner_pci_get", "nv_rs_pci_bdf", "nv_rs_pci_gpu_id", "nv_rs_pci_dsn"
        ))
        run_rust_case(r"""
#![allow(non_camel_case_types)]
use std::{ffi::c_void, ptr};
mod bindings {
    pub struct pci_bus { pub number:u8 }
    pub struct pci_dev { pub bus:*mut pci_bus, pub devfn:u32, pub refs:u32 }
    pub unsafe fn pci_get_dsn(_: *mut pci_dev) -> u64 { 0x1234_5678_9abc_def0 }
}
struct Owner { pci:*mut c_void }
unsafe fn lease_get(raw:*mut c_void)->bool {
    // SAFETY: the caller owns the mock device for the duration of the test.
    let Some(pci) = (unsafe {raw.cast::<bindings::pci_dev>().as_mut()}) else { return false; };
    if pci.refs==0 { return false; }
    pci.refs+=1;
    true
}
unsafe fn nv_rs_pci_pdev(raw:*mut c_void)->*mut c_void {raw}
unsafe fn nv_rs_pci_gsp_domain(_: *mut c_void)->u32 {0x1234}
""" + queries + r"""
fn main() {
    let mut bus = bindings::pci_bus{number:0x6a};
    let mut dev = bindings::pci_dev{bus:&raw mut bus,devfn:(17<<3)|5,refs:0};
    let mut owner = Owner{pci:(&raw mut dev).cast()};
    let mut bdf=(0,0,0,0);
    // SAFETY: the owner, device, bus and output fields are retained by this stack frame.
    unsafe {
        assert!(owner_pci_get(ptr::null_mut()).is_null());
        assert!(owner_pci_get(&raw mut owner).is_null());
        assert_eq!(nv_rs_pci_gpu_id(ptr::null_mut()),u32::MAX);
        assert_eq!(nv_rs_pci_dsn(ptr::null_mut()),0);
        dev.refs=1;
        let lease=owner_pci_get(&raw mut owner);
        assert_eq!(lease,owner.pci);
        assert_eq!(dev.refs,2);
        assert!(nv_rs_pci_bdf(lease,&mut bdf.0,&mut bdf.1,&mut bdf.2,&mut bdf.3));
        assert_eq!(bdf,(0x1234,0x6a,17,5));
        assert_eq!(nv_rs_pci_gpu_id(lease),0x1234_6a11);
        assert_eq!(nv_rs_pci_dsn(lease),0x1234_5678_9abc_def0);
        dev.refs-=1;
        assert_eq!(dev.refs,1);
    }
}
""", "gpu_owner_pci_lease")

    def test_clock_and_power_overrides(self):
        source = (KERNEL / "nvidia/gpu_overrides.rs").read_text()
        controls = source[source.index("static CONFIGURED:"):source.index('unsafe extern "C" fn run(')]
        fields = source[source.index("pub(crate) fn stop()"):source.index('unsafe extern "C" fn write_control')]
        compile_and_run(r"""
#![allow(non_upper_case_globals,non_camel_case_types)]
use std::{ptr, sync::{Mutex, atomic::{AtomicBool, AtomicU32, Ordering}}};
use nv_rs_core::gpu::{gsp_clk_offset as clk, hbm_clock as maps};
use b as bindings;
static ALLOW: AtomicBool = AtomicBool::new(false);
fn allowed() -> bool { ALLOW.load(Ordering::Acquire) }
static DELAYS: Mutex<Vec<u32>> = Mutex::new(Vec::new());
static CANCELLED: AtomicU32 = AtomicU32::new(0);
mod b {
    use super::*;
    pub const EINVAL:u32 = 22;
    pub const EPERM:u32 = 1;
    pub static mut __this_module:() = ();
    pub const system_percpu_wq:() = ();
    pub const wq_misc_consts_WORK_CPU_UNBOUND:u32 = 0;
    pub type delayed_work = u32;
    pub unsafe fn kernel_param_lock(_: *mut ()) {}
    pub unsafe fn kernel_param_unlock(_: *mut ()) {}
    pub unsafe fn mod_delayed_work_on(_:i32,_:(),_:*mut delayed_work,ms:u32) {
        assert_eq!(ms, 0);
    }
    pub unsafe fn queue_delayed_work_on(_:i32,_:(),_:*mut delayed_work,ms:u32)->bool {
        DELAYS.lock().unwrap().push(ms);
        true
    }
    pub unsafe fn __msecs_to_jiffies(ms:u32)->u32 { ms }
    pub unsafe fn cancel_delayed_work_sync(_: *mut delayed_work) {
        CANCELLED.fetch_add(1, Ordering::Relaxed);
    }
}
mod ga10x {
    pub struct LaptopTgpSnapshot {
        pub gen_id:u32, pub allow_override:bool, pub raw_target_mw:u32,
        pub failclosed_epoch:u32, pub budget_gen:u32,
    }
}
mod pci_adapter_native {
    pub struct Bdf {pub domain:u16, pub bus:u8, pub slot:u8, pub function:u8}
}
""" + controls + fields + r"""
fn set(f:Field, bytes:&[u8])->Result<(),i32> { locked(|s| f.set(s,bytes)) }
#[test]
fn controls() {
    locked(|s| s.live = true);
    assert!(!configured());
    for v in [b"209".as_slice(), b"5001", b"4294967296", b"-1"] {
        assert_eq!(set(Field::Ceiling, v), Err(-22));
    }
    for v in [b"0".as_slice(), b"210", b"5000\n"] { set(Field::Ceiling, v).unwrap(); }
    assert!(configured());
    assert_eq!(set(Field::Gpc,b"-2147483649"), Err(-22));
    assert_eq!(set(Field::Memory,b"2147483648"), Err(-22));
    set(Field::Gpc,b"-30").unwrap();
    set(Field::Memory,b"+50").unwrap();
    set(Field::Map(0),b"0000:01:00.0=-100").unwrap();
    set(Field::Map(2),b"01:00.0=1500").unwrap();
    assert_eq!(set(Field::Map(0),b"01:00.0=20,"), Err(-22));
    assert_eq!(set(Field::Map(2),b"01:00.0=-1"), Err(-22));
    assert_eq!(set(Field::Map(1),&[b'0';256]), Err(-22));
    let (seq,target) = clock_targets(Some(pci_adapter_native::Bdf {
        domain:0, bus:1, slot:0, function:0
    }));
    assert_eq!(seq, 7);
    assert_eq!((target.gpc_offset_mhz,target.mem_offset_mhz,target.gpc_max_mhz), (-100,50,1500));
    for _ in 0..8 { retry_clock(); }
    assert_eq!(std::mem::take(&mut *DELAYS.lock().unwrap()), [250,500,1000,2000,4000]);
    assert_eq!(set(Field::Target,b"1"), Err(-1));
    assert_eq!(set(Field::Target,b"1000001"), Err(-22));
    assert!(!tgp_snapshot().allow_override);
    ALLOW.store(true,Ordering::Release);
    set(Field::Target,b"85000").unwrap();
    let snapshot = tgp_snapshot();
    assert_eq!((snapshot.raw_target_mw,snapshot.gen_id,snapshot.budget_gen), (85000,1,1));
    transition(false,true);
    transition(false,true);
    let failed = tgp_snapshot();
    assert_eq!((failed.failclosed_epoch,failed.budget_gen), (2,2));
    transition(false,false);
    assert_eq!(tgp_snapshot().budget_gen, 3);
    DELAYS.lock().unwrap().clear();
    for _ in 0..7 { retry_tgp(false); }
    assert_eq!(std::mem::take(&mut *DELAYS.lock().unwrap()), [250,500,1000,2000,4000,5000,5000]);
    ALLOW.store(false,Ordering::Release);
    assert_eq!(tgp_snapshot().raw_target_mw,0);
    stop();
    retry_tgp(true);
    assert!(DELAYS.lock().unwrap().is_empty());
    assert_eq!(CANCELLED.load(Ordering::Relaxed),2);
}
""", "gpu_owner_controls")


if __name__ == "__main__":
    unittest.main()
