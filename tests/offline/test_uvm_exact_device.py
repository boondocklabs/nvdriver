"""Offline tests for exact PCI BDF device selection in UVM test tools (#2201)."""
from __future__ import annotations

import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
PREFETCH_SRC = ROOT / "tools/uvm_prefetch_advise_test.rs"
FAULT_SRC = ROOT / "tools/uvm_replayable_fault_test.rs"

COMPILE_TIMEOUT = 60


class UvmExactDeviceTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.tmp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(cls.tmp.cleanup)
        cls.root = Path(cls.tmp.name)
        rustc = os.environ.get("RUSTC", "rustc")
        cls.bins = {}
        for name, src in (("prefetch", PREFETCH_SRC), ("fault", FAULT_SRC)):
            out = cls.root / name
            subprocess.run(
                [rustc, "--edition=2024", str(src), "-o", str(out)],
                check=True,
                timeout=COMPILE_TIMEOUT,
            )
            cls.bins[name] = out
        stub_src = Path(__file__).with_name("uvm_exact_device_cuda.rs")
        cls.libdir = cls.root / "lib"
        cls.libdir.mkdir()
        subprocess.run(
            [
                rustc, "--edition=2024", "--crate-type=cdylib", "-Dwarnings",
                str(stub_src), "-o", str(cls.libdir / "libcuda.so.1"),
            ],
            check=True,
            timeout=COMPILE_TIMEOUT,
        )

    def _run_tool(self, name: str, *args: str) -> subprocess.CompletedProcess[str]:
        env = {**os.environ, "LD_LIBRARY_PATH": str(self.libdir)}
        env.pop("LD_PRELOAD", None)
        env["DYLD_LIBRARY_PATH"] = str(self.libdir)
        return subprocess.run(
            [str(self.bins[name]), *args],
            env=env,
            capture_output=True,
            text=True,
            check=False,
            timeout=5,
        )

    def test_missing_bdf_fails_without_gpu0_fallback(self) -> None:
        for name in ("prefetch", "fault"):
            with self.subTest(tool=name):
                res = self._run_tool(name, "ffff:ff:1f.7")
                self.assertEqual(res.returncode, 1, msg=res.stderr)
                self.assertIn("cuda_loaded", res.stderr)
                report = json.loads(res.stdout)
                self.assertEqual(
                    report,
                    {
                        "passed": False,
                        "failed_call": "cuDeviceGetByPCIBusId(&dev, bdf)",
                        "status": 101,
                    },
                )
                self.assertIn("requested:ffff:ff:1f.7", res.stderr)
                self.assertNotIn("ordinal:", res.stderr)
                self.assertNotIn("context:", res.stderr)

    def test_valid_bdf_selects_requested_device(self) -> None:
        for name in ("prefetch", "fault"):
            with self.subTest(tool=name):
                res = self._run_tool(name, "0000:0a:00.0")
                self.assertEqual(res.returncode, 1, msg=res.stderr)
                self.assertIn("cuda_loaded", res.stderr)
                report = json.loads(res.stdout)
                self.assertEqual(report["failed_call"], "cuCtxCreate(&ctx, 0, dev)")
                self.assertIn("requested:0000:0a:00.0", res.stderr)
                self.assertIn("context:7", res.stderr)
                self.assertNotIn("ordinal:", res.stderr)

    def test_empty_bdf_argument_is_rejected(self) -> None:
        for name, args, expected_err in (
            ("prefetch", ("",), "empty PCI BDF argument"),
            ("prefetch", ("", "0000:0a:00.0"), "empty PCI BDF argument"),
            ("fault", ("",), "usage:"),
        ):
            with self.subTest(tool=name, args=args):
                res = self._run_tool(name, *args)
                self.assertEqual(res.returncode, 2)
                self.assertIn(expected_err, res.stderr)
                self.assertNotIn("cuda_loaded", res.stderr)
                self.assertNotIn("requested:", res.stderr)
                self.assertNotIn("ordinal:", res.stderr)
                self.assertNotIn("context:", res.stderr)

    def test_omitted_bdf_uses_device_zero(self) -> None:
        for name in ("prefetch", "fault"):
            with self.subTest(tool=name):
                res = self._run_tool(name)
                self.assertEqual(res.returncode, 1, msg=res.stderr)
                self.assertIn("cuda_loaded", res.stderr)
                report = json.loads(res.stdout)
                self.assertEqual(report["failed_call"], "cuCtxCreate(&ctx, 0, dev)")
                self.assertIn("ordinal:0", res.stderr)
                self.assertIn("context:0", res.stderr)
                self.assertNotIn("requested:", res.stderr)


if __name__ == "__main__":
    unittest.main()
