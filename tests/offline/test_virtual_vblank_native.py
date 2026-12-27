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
    let mut stopped = VirtualClock { deadline: 100, next_frame: 0, period: 0 };
    assert_eq!(stopped.tick(100, true), Tick::Frame);
    assert_eq!(stopped.deadline, 0);
    let mut clock = VirtualClock { deadline: 100, next_frame: 0, period: 10 };
    assert_eq!(clock.tick(99, true), Tick::Early);
    assert_eq!(clock.tick(100, true), Tick::Frame);
    assert_eq!(clock.deadline, 110);
    assert_eq!(clock.tick(147, true), Tick::Frame);
    assert_eq!(clock.deadline, 150);
    assert_eq!(clock.tick(147, true), Tick::Early);
    assert_eq!(clock.tick(151, false), Tick::Frame);
    assert_eq!(clock.deadline, 0);
    assert_eq!(clock.tick(200, true), Tick::Early);

    // Never postpone a one-shot or signal DRM with the old cadence.
    clock.deadline = 250;
    clock.set_period(300, 20, true);
    assert_eq!(clock.period, 1_000_000);
    assert_eq!(clock.deadline, 250);
    assert_eq!(clock.tick(300,true), Tick::Waiters);
    assert_eq!(clock.deadline, 1_000_300);
    assert_eq!(clock.tick(1_000_299,true), Tick::Early);
    assert_eq!(clock.tick(1_000_300,true), Tick::Frame);
    clock.set_period(1_000_400, 16_000_000, true);
    clock.cancel_waiters(true);
    assert_eq!(clock.deadline,17_000_400);
    assert_eq!(clock.next_frame,0);
    clock.cancel_waiters(false);
    assert_eq!(clock.tick(100_000_000,true), Tick::Early);
    clock.deadline=200;
    clock.set_period(100,5_000_000,true);
    assert_eq!(clock.tick(200,false), Tick::Waiters);
    assert_eq!((clock.deadline,clock.next_frame),(0,0));
}
""")
