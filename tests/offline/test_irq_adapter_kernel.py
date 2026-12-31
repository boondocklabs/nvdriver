"""Exercise IRQ admission, top-half dispatch and teardown against Rust kernel mocks."""
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

from native_fixture import KERNEL


class IrqAdapterKernel(unittest.TestCase):
    def test_irq_adapter_kernel_mode_paths(self):
        with tempfile.TemporaryDirectory() as td:
            binary = Path(td) / "irq_tests"
            subprocess.run([
                os.environ.get("RUSTC") or "rustc", "--edition=2024", "--cfg", "nv_rs_irq_host",
                "--test", "-D", "warnings", KERNEL / "nvidia/irq_native.rs", "-o", binary,
            ], check=True, timeout=60)
            subprocess.run([binary, "--quiet"], check=True, timeout=10)
