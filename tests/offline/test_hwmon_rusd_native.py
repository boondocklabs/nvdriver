# SPDX-License-Identifier: MIT
import unittest

from native_fixture import KERNEL, run_rust


class RusdSnapshotTest(unittest.TestCase):
    def test_fan_selectors(self):
        src = (KERNEL / "nvidia/hwmon_native.rs").read_text()
        selectors = src[src.index("const FAN:"):src.index("const TEMP_INPUT:")]
        for features in [(), ("nv_rs_hwmon_energy64",)]:
            run_rust(selectors + """
fn main() {
    let fan = if cfg!(nv_rs_hwmon_energy64) {8} else {7};
    assert_eq!(fan_index(fan, 1, 0), Some(1));
    assert_eq!(fan_index(fan+1, 0, 0), Some(0));
    assert_eq!(fan_index(fan, 0, 0), None);
    assert_eq!(fan_index(fan+1, 0, 1), None);
}
""", cfg=features)

    def test_session_deadline_and_limits(self):
        src = (KERNEL / "nvidia/hwmon_native.rs").read_text()
        sample = src[src.index("#[repr(C)]\n#[derive(Default)]\nstruct Sample"):src.index("pub(crate) fn poll_ms")]
        state = src[src.index("#[cfg(not(nv_rs_unified))]\nconst VALID_SOURCE_AGE"):
                    src.index("#[derive(Clone, Copy)]\nenum Registration")]
        state = state[:state.index("fn with_worker(")] + state[state.index("struct Snapshot {"):]
        run_rust("""
#![allow(dead_code, non_camel_case_types, non_upper_case_globals)]
use std::ptr;
use core::ffi::c_ulong;
const ENODATA:i32 = -61;
const ENODEV:i32 = -19;
fn pins_mode() -> u32 { 0 }
fn jiffies() -> u64 { 1000 }
mod bindings {
    pub struct device;
    pub struct pci_dev { pub dev: device, pub error_state: u32 }
    pub const pci_channel_io_perm_failure: u32 = 3;
    pub unsafe fn __msecs_to_jiffies(ms:u32) -> u64 { ms as u64 }
    pub unsafe fn ktime_get() -> u64 { 1_000_000_000 }
}
""" + sample + state.replace("kernel::pr_warn!", "eprintln!") + """
fn main() {
    use Metric::*;
    // GP102 live polls publish temperature incrementally and return ENODEV.
    // Keep the previous power sample until its own TTL, never beyond it.
    let mut mirror = Snapshot::EMPTY;
    mirror.publish(&Sample {valid_mask: Temperature.bit() | Power.bit(), temp_mc: 31000,
                            power_uw: 28_000_000, ..Sample::default()}, 500);
    for now in [1000,1600,2200,2800] {
        let before = mirror.publications;
        mirror.publish(&Sample {valid_mask: Temperature.bit(), temp_mc: 42000,
                                ..Sample::default()}, now);
        mirror.finish_poll(ENODEV,&Sample::default(),before,now);
        assert_eq!(mirror.value(Temperature,now,2000),Ok(42000));
        if now == 1000 {assert!(mirror.recent(500));}
        let power = if now < 2500 {Ok(28_000_000)} else {Err(ENODATA)};
        assert_eq!(mirror.value(Power,now,2000),power);
    }
    mirror.publish(&Sample {valid_mask: Power.bit(), power_uw: 28_000_000,
                            ..Sample::default()}, 2800);
    assert_eq!(mirror.value(Power,2800,2000),Ok(28_000_000));
    mirror.finish_poll(-5,&Sample::default(),mirror.publications,3300);
    assert_eq!(mirror.value(Power,3300,2000),Err(ENODATA));
    assert_eq!(mirror.value(Temperature,3300,2000),Err(ENODATA));

    let mut cache = Snapshot::EMPTY;
    assert_eq!(cache.fan_value(0, 0, 2000), Err(ENODATA));
    cache.publish_fan(Some(300), Some(u32::MAX), 100);
    assert_eq!(cache.fan_value(0, 2099, 2000), Ok(255));
    assert_eq!(cache.fan_value(1, 2099, 2000), Ok(i32::MAX as i64));
    assert_eq!(cache.fan_value(1, 2100, 2000), Err(ENODATA));
    cache.publish_fan(Some(0), None, u64::MAX - 3);
    assert_eq!(cache.fan_value(0, 1, 2000), Ok(0));
    assert_eq!(cache.fan_value(1, 1, 2000), Err(ENODATA));
    cache.publish_fan(None, Some(0), 3);
    assert_eq!(cache.fan_value(0, 3, 2000), Err(ENODATA));
    assert_eq!(cache.fan_value(1, 3, 2000), Ok(0));
    cache.check_session(1);
    let mut s = Sample {
        valid_mask: VALID_SOURCE_AGE | VALID_LIMITS_LIVE | Power.bit() | TemperatureMax.bit(),
        source_time_ms: 900, source_deadline_ms: 1100, temp_max_mc: 83000, power_uw: 71000,
        ..Sample::default()
    };
    cache.finish_poll(0, &s, cache.publications, 1000);
    assert_eq!(cache.value(Power, 1000, 150), Ok(71000));
    assert_eq!(cache.value(TemperatureMax, 1050, 150), Err(ENODATA));
    cache.check_session(2);
    assert_eq!(cache.value(Power, 1000, 150), Err(ENODATA));
    cache.finish_poll(0, &s, cache.publications, 1000);
    s.valid_mask &= !TemperatureMax.bit();
    cache.finish_poll(0, &s, cache.publications, 1000);
    assert_eq!(cache.value(TemperatureMax, 1000, 150), Err(ENODATA));
    s.source_deadline_ms = 1000;
    cache.finish_poll(0, &s, cache.publications, 1000);
    assert_eq!(cache.value(Power, 1000, 150), Err(ENODATA));
    cache.publish(&Sample { valid_mask: Power.bit(), power_uw: 90000,
                            ..Sample::default() }, 1000);
    cache.check_session(3);
    assert_eq!(cache.value(Power, 1000, 150), Ok(90000));
    s.source_time_ms = u32::MAX - 1;
    s.source_deadline_ms = 5;
    let wrap = (1u64 << 32) * 1_000_000;
    assert_eq!(source_date(&s, wrap + 1), (3, wrap + 5_000_000));
}
""")

    def test_lookup_does_not_follow_gpu_replacement(self):
        from native_fixture import function
        src = (KERNEL / "nvidia/hwmon_native.rs").read_text()
        run_rust("""
use std::sync::atomic::{AtomicU64,Ordering};
struct Slot { key: AtomicU64, generation: AtomicU64 }
impl Slot {
""" + function(src, "serves", "    ") + """
}
""" + function(src, "key") + """
fn main() {
    let old = Slot { key: AtomicU64::new(key(7)), generation: AtomicU64::new(5) };
    let other = Slot { key: AtomicU64::new(0), generation: AtomicU64::new(0) };
    let ceiling=5;
    assert!(old.serves(key(7),ceiling));
    old.key.store(0,Ordering::Release);
    assert!(!old.serves(key(7),ceiling));
    for (i,slot) in [&old,&other].into_iter().enumerate() {
        let seq=6+i as u64;
        slot.generation.store(seq,Ordering::Relaxed);
        slot.key.store(key(8),Ordering::Release);
        assert!(!slot.serves(key(7),ceiling));
        slot.key.store(key(7),Ordering::Release);
        assert!(!slot.serves(key(7),ceiling));
        assert!(slot.serves(key(7),seq));
        slot.key.store(0,Ordering::Release);
        assert!(!slot.serves(key(7),seq));
    }
}
""")


class WorkerCacheTest(unittest.TestCase):
    def test_worker_admission_lifecycle_and_units(self):
        src = (KERNEL / "nvidia/hwmon_native.rs").read_text()
        pmu = (KERNEL.parent / "src/nvidia/kernel/pmu_bringup.rs").read_text()
        channels = pmu[pmu.index("pub(crate) enum HwmonChannel {"):]
        channels = channels[:channels.index("\n}") + 2]
        worker = src[src.index("#[derive(Clone, Copy)]\nstruct Acquisition"):src.index("fn with_worker(")]
        callbacks = src[src.index("fn worker_reset("):src.index("pub(crate) fn invalidate_temp_limits")]
        run_rust("""
#![allow(dead_code, non_camel_case_types, non_upper_case_globals)]
use std::{ptr, ffi::c_void, sync::atomic::{AtomicU64,Ordering}};
const MAX_SAMPLE_AGE_MS:u32=2000;
#[derive(Clone,Copy)]
""" + channels + """
mod bindings {
    #[repr(C)] pub struct device(pub u8);
    #[repr(C)] pub struct pci_dev {pub error_state:u32, pub dev: device}
    pub const pci_channel_io_perm_failure:u32=3;
    pub unsafe fn ktime_get()->u64 { 3_000_000_000 }
}
mod pci_adapter_native {
    pub unsafe fn nv_rs_pci_device(dev:*mut super::c_void)->*mut super::c_void { dev }
}
mod rmapi_engine {
    pub fn pci_is_removed(_: *mut super::c_void)->bool { false }
}
enum Metric {Voltage}
impl Metric {fn bit(self)->u32{1}}
struct Snapshot {worker:Worker, fan:[Option<u32>;2], valid:u32}
static mut CACHE:Snapshot = Snapshot { worker:Worker::EMPTY, fan:[None;2], valid:0 };
fn with_worker(parent:*mut bindings::device,f:impl FnOnce(&mut Snapshot)){
    if unsafe{CACHE.worker.parent==parent} {unsafe {f(&mut *(&raw mut CACHE))}}
}
fn with_gpu(gpu:u32,f:impl FnOnce(&mut Snapshot)){
    if gpu==3 {unsafe{f(&mut *(&raw mut CACHE))}}
}
fn read(ch:HwmonChannel)->Option<i64>{unsafe{(&*(&raw const CACHE.worker)).reading(ch)}}
""" + worker + callbacks + """
fn main() {
    use HwmonChannel::*;
    let mut pci=bindings::pci_dev{error_state:0,dev:bindings::device(0)};
    let dev=&raw mut pci.dev;
    unsafe{CACHE.worker.parent=dev;}
    let begin=nv_rs_hwmon_worker_begin;
    let publish=nv_rs_hwmon_worker_update;
    assert_eq!(begin(3,Power),0);
    worker_session_open(dev);
    let stale=begin(3,Hbm);
    let fresh=begin(3,Hbm);
    assert!(stale!=0 && stale!=fresh);
    publish(3,Hbm,stale,3_000_000_000,true,43);
    publish(3,Hbm,fresh,3_000_000_000,true,51);
    publish(3,Hbm,fresh,3_000_000_000,true,62);
    assert_eq!(read(Hbm),None);
    assert_eq!(begin(3,MaxAlarm),0);
    worker_ready(dev);
    assert_eq!(read(Hbm),Some(51000));
    nv_rs_hwmon_publish_gv100_thermal_limits(dev.cast(),82000,93000,true);
    for (ch,value,expected) in [(MaxAlarm,1,1),(Power,42,42000),(PcieExt,0,0),
        (PcieSlot,50,50000),(Die,-500,-500),(Hotspot,71000,71000)] {
        publish(3,ch,begin(3,ch),1_000_000_001,true,value);
        assert_eq!(read(ch),Some(expected));
        publish(3,ch,begin(3,ch),1_000_000_000,true,value);
        assert_eq!(read(ch),None);
    }
    let old=begin(3,Power);
    worker_stop(dev);
    worker_session_open(dev);
    worker_ready(dev);
    publish(3,Power,old,3_000_000_000,true,150);
    assert_eq!(read(Power),None);
    assert_eq!(read(Hbm),None);
    publish(3,Power,begin(3,Power),3_000_000_000,true,2);
    assert_eq!(read(Power),Some(2000));
    pci.error_state=bindings::pci_channel_io_perm_failure;
    assert_eq!(begin(3,Power),0);
    assert_eq!(read(Power),None);
    std::hint::black_box(pci.error_state);
}
""",cfg=("nv_rs_unified",))
