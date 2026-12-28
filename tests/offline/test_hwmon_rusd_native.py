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
        run_rust("""
#![allow(dead_code)]
use core::ffi::c_ulong;
const ENODATA:i32 = -61;
const ENODEV:i32 = -19;
fn pins_mode() -> u32 { 0 }
fn jiffies() -> u64 { 1000 }
mod bindings {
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
