# SPDX-License-Identifier: MIT
import unittest

from native_fixture import KERNEL, run_rust


class VirtualVblank(unittest.TestCase):
    def test_deadline_skips_missed_ticks_and_rejects_early_work(self):
        src = (KERNEL / "nvidia-modeset/modeset_vblank_native.rs").read_text()
        clock = src[src.index("fn frame_ticks("):src.index("const ABSOLUTE:")]
        run_rust(clock + """
fn main() {
    let hz = 1_000_000_000;
    assert_eq!(frame_ticks(148500, 2200, 1125, 0, hz), Some(16_666_667));
    assert_eq!(frame_ticks(148500, 2200, 1125, 16, hz), Some(8_333_333));
    assert_eq!(frame_ticks(148500, 2200, 1125, 32, hz), Some(33_333_333));
    assert_eq!(frame_ticks(148500, 2200, 1125, 0, 250), Some(4));
    assert_eq!(frame_ticks(0, 2200, 1125, 0, hz), None);
    assert_eq!(frame_ticks(1, 65536, 1, 0, hz), None);
    let mut clock = VirtualClock { deadline: 100, period: 10 };
    assert!(!clock.tick(99, true));
    assert!(clock.tick(100, true));
    assert_eq!(clock.deadline, 110);
    assert!(clock.tick(147, true));
    assert_eq!(clock.deadline, 150);
    assert!(!clock.tick(147, true));
    assert!(clock.tick(151, false));
    assert_eq!(clock.deadline, 0);
    assert!(!clock.tick(200, true));
}
""")
