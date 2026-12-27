#!/usr/bin/env python3
"""Check the Rust CUDA parity suite retargets pre-Volta PTX without changing its body."""
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SUITE = ROOT / "tools" / "cuda_parity_suite.rs"

@unittest.skipUnless(shutil.which("rustc"), "needs rustc")
class CudaParitySuiteArchTests(unittest.TestCase):
    def test_ptx_retargeting(self):
        with tempfile.TemporaryDirectory() as tmp:
            exe = Path(tmp) / "tests"
            build = subprocess.run(["rustc", "--edition=2021", "--test", str(SUITE), "-o", str(exe)],
                                   capture_output=True, text=True, check=False, timeout=60)
            self.assertEqual(build.returncode, 0, build.stderr)
            run = subprocess.run([str(exe), "ptx_target"], capture_output=True, text=True, check=False, timeout=60)
            self.assertEqual(run.returncode, 0, run.stdout + run.stderr)

    def test_device_arch_and_wmma_gate(self):
        text = SUITE.read_text()
        self.assertIn("let wmma_skipped = cc_major < 7;", text)
        self.assertIn("if !wmma_skipped {", text)
        self.assertIn("wmma_shfl_skipped", text)
        self.assertIn("coop_skipped", text)
        self.assertIn('c"compute_%d%d"', text)
        self.assertIn("ptx_for_device(PTX_SHMEM_ATOMIC, cc_major, cc_minor)", text)

if __name__ == "__main__":
    unittest.main()
