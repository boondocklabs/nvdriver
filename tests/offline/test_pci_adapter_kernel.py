# SPDX-License-Identifier: MIT
"""Run the Rust PCI lease, DMA, PM, BAR access and ordering fixtures."""
from pathlib import Path
import subprocess
import unittest

ROOT = Path(__file__).resolve().parents[2]


class PciAdapterKernelTests(unittest.TestCase):
    def test_native_bridge(self):
        # Use the same feature combinations and checked host rlibs as validation.
        subprocess.run(["sh", "tools/test_pci_bridge.sh"], cwd=ROOT, check=True, timeout=420)


if __name__ == "__main__":
    unittest.main()
