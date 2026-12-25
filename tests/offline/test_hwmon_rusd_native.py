# SPDX-License-Identifier: MIT
import unittest

from native_fixture import KERNEL, run_rust


class RusdSnapshotTest(unittest.TestCase):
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
    let mut cache = Snapshot::EMPTY;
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
