# SPDX-License-Identifier: MIT
import unittest
from pathlib import Path
from native_fixture import KERNEL, run_rust


class RuntimePower(unittest.TestCase):
    def test_retire_during_wake_and_late_close_after_rebind(self):
        fixture = Path(__file__).with_suffix(".rs").read_text()
        src = KERNEL / "nvidia/rtd3.rs"
        run_rust(fixture.replace("RTD3_SOURCE", str(src)), cfg=("CONFIG_PM",))
