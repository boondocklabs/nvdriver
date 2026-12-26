"""Check the standalone modeset's delayed-work period with public DRM timings."""

from fractions import Fraction
from pathlib import Path
import subprocess
import tempfile
import unittest

if __package__:
    from .cc_helper import run_probe
else:
    from cc_helper import run_probe

SOURCE = Path(__file__).resolve().parents[2] / "kernel-open/nvidia-modeset/modeset_vblank_native.rs"


class VblankPeriodTests(unittest.TestCase):
    def test_cta_fields_and_kernel_timer_resolution(self):
        source = SOURCE.read_text()
        start = source.index("fn frame_ticks(")
        end = source.index("\n}", start) + 2
        with tempfile.TemporaryDirectory() as tmp:
            checks = []
            # CTA VIC 32, 33, 16, 5, 63, 1, plus double-scan and sub-tick periods.
            modes = [(2750, 1125, 74250, 0, 24), (2640, 1125, 74250, 0, 25),
                     (2200, 1125, 148500, 0, 60), (2200, 1125, 74250, 16, 60),
                     (2200, 1125, 297000, 0, 120), (800, 525, 25175, 0, Fraction(25175, 420)),
                     (2200, 1125, 148500, 32, 30), (1000, 1000, 1200000, 0, 1200)]
            for hz in (100, 250, 300, 1000):
                for h, v, clock, flags, refresh in modes:
                    with self.subTest(hz=hz, refresh=refresh, flags=flags):
                        expected = int(Fraction(hz, 1) / refresh + Fraction(1, 2))
                        checks.append(f"assert_eq!(frame_ticks({clock},{h},{v},{flags},{hz}), Some({max(1, expected)}));")
                for missing in [(0, 1125, 148500), (2200, 0, 148500), (2200, 1125, 0)]:
                    h, v, clock = missing
                    checks.append(f"assert_eq!(frame_ticks({clock},{h},{v},0,{hz}), None);")
            binary = Path(tmp) / "period"
            program = source[start:end] + "fn main() {" + "\n".join(checks) + "}"
            subprocess.run(["rustc", "--edition=2024", "-", "-o", binary], input=program,
                           text=True, check=True)
            run_probe(binary, "modeset_vblank_period", cwd=tmp)


if __name__ == "__main__":
    unittest.main()
