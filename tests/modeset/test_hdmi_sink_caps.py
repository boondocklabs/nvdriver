# SPDX-License-Identifier: MIT
"""Exercise both HDMI Forum EDID formats, packed GSP caps and link limits."""
from pathlib import Path
import subprocess
import tempfile
import unittest


class HdmiSinkCapsTests(unittest.TestCase):
    def test_hdmi_scds_parsing_packing_and_scrambling_mode_filter(self):
        path = Path(__file__).resolve().parents[2] / "kernel-open/nvidia-modeset/hdmi_sink.rs"
        with tempfile.TemporaryDirectory() as work:
            src = Path(work) / "hdmi.rs"
            binary = src.with_suffix("")
            src.write_text(f'#[path="{path}"] mod hdmi;')
            subprocess.run(["rustc", "--edition=2024", "--test", src, "-o", binary], check=True)
            subprocess.run([binary], check=True)
