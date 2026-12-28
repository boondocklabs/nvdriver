# SPDX-License-Identifier: MIT
"""Run the native SR-IOV BAR1 policy with both resize helper signatures."""
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]


class SriovBar1Test(unittest.TestCase):
    def test_physical_function_keeps_firmware_size(self):
        with tempfile.TemporaryDirectory() as directory:
            binary = Path(directory) / "fixture"
            for resize in ([], ["--cfg", "nv_rs_pci_resize_exclude"]):
                with self.subTest(resize=resize):
                    subprocess.run(
                        [os.environ.get("RUSTC", "rustc"), "--edition=2024", "--test", "-Dwarnings",
                         "--cfg", "nv_rs_rebar_host", "--cfg", "CONFIG_VGA_ARB", "--cfg", "CONFIG_PCI_IOV",
                         *resize, ROOT / "tests/pci-mock/rebar_fixture.rs", "-o", binary],
                        check=True, timeout=60,
                    )
                    subprocess.run([binary], check=True, timeout=30)


if __name__ == "__main__":
    unittest.main()
