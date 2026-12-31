"""Exercise both NVKMS frequency checks with stock-format range fields."""

import sys
from pathlib import Path
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "offline"))
from native_fixture import KERNEL, function, run_rust_case  # noqa: E402


class FrequencyRangeTests(unittest.TestCase):
    def test_explicit_ranges_and_overrides(self):
        source = (KERNEL / "nvidia-modeset/nvkms_modes_native.rs").read_text()
        validation = source[source.index("#[repr(C)]\nstruct SyncRanges"):source.index("// NvModeTimings")]
        core = KERNEL.parent / "src/nvidia/src/nvkms"
        run_rust_case(f"""
#![allow(dead_code)]
#[path="{core}/mode_timing.rs"] mod timing;
use timing::*;
const EINVAL: i32 = -22;
""" + function((core / "modes.rs").read_text(), "validate_mode_timing") + """
unsafe trait AsBytes {fn as_bytes(&self)->&[u8] {unreachable!()}}
fn nv_rs_nvkms_edid_sync_limits(_: &[u8])->Option<[u32;4]>{None}
struct StockTiming { clock_hz:u64,refresh_mhz:u32,properties:[u8;14] }
fn wire(m:&NvkmsModeTiming)->StockTiming{
    StockTiming{clock_hz:u64::from(m.pixel_clock_khz)*1000, refresh_mhz:m.refresh_mhz,properties:[0;14]}
}
fn nv_rs_nvkms_mode_validate(mode: &NvkmsModeTiming, width: u32, height: u32, clock: u32) -> Result<(),i32> {
    validate_mode_timing(mode, width, height, clock)
}
""" + validation + """
fn main() {
    assert_eq!(size_of::<Validation>(), 176);
    assert_eq!(std::mem::offset_of!(Validation, _reserved), 8);
    assert_eq!(std::mem::offset_of!(Validation, horizontal), 16);
    assert_eq!(std::mem::offset_of!(Validation, vertical), 88);
    let mut params: Validation = unsafe { std::mem::zeroed() };
    let mut mode = NvkmsModeTiming {
        pixel_clock_khz: 25175, hdisplay: 640, hsync_start: 656, hsync_end: 752, htotal: 800,
        vdisplay: 480, vsync_start: 490, vsync_end: 492, vtotal: 525, refresh_mhz: 59940,
        ..Default::default()
    };
    assert!(params.accepts(&mode, &wire(&mode)));
    mode.htotal = 0;
    assert!(!params.accepts(&mode, &wire(&mode)));
    mode.htotal = 800;
    params.horizontal._flags = 1; params.vertical._flags = 3;
    params.horizontal.count = 1;
    params.horizontal.bounds[0] = [31500; 2];
    params.vertical.count = 1;
    params.vertical.bounds[0] = [60000; 2];
    for (rate, expected) in [(59940, true), (59400, false), (59401, true),
                             (60599, true), (60600, false)] {
        mode.refresh_mhz = rate;
        assert_eq!(params.accepts(&mode, &wire(&mode)), expected, "frequency {rate}");
    }
    mode.refresh_mhz = 59401;
    params.horizontal.bounds[0] = [50000; 2];
    assert!(!params.accepts(&mode, &wire(&mode)));
    params.horizontal.count = 2;
    params.horizontal.bounds[1] = [31500; 2];
    assert!(params.accepts(&mode, &wire(&mode)));
    params.horizontal.count = 9;
    assert!(!params.accepts(&mode, &wire(&mode)));
    params.horizontal._flags = 1; params.vertical._flags = 3;
    params.horizontal.count = 1;
    params._reserved = 1 << 2;
    assert!(params.accepts(&mode, &wire(&mode)));
    mode.refresh_mhz = 30000;
    assert!(!params.accepts(&mode, &wire(&mode)));
    params._reserved |= 1 << 3;
    assert!(params.accepts(&mode, &wire(&mode)));
    mode.htotal = 0;
    assert!(!params.accepts(&mode, &wire(&mode)));
}
""", "explicit_ranges_and_overrides")


if __name__ == "__main__":
    unittest.main()
