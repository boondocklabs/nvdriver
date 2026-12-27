"""Offline tests for the GPU architecture that three CUDA reference programs compile for.

Each program is built together with a small stand-in for the CUDA libraries. The stand-in reports
a compute capability for the selected device and prints the architecture of what it is asked to
load or compile. Volta and newer must get what they always got, older GPUs their own architecture.
"""
from __future__ import annotations

import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

if __package__:
    from .cuda_probe_fixture import build_probe
else:
    from cuda_probe_fixture import build_probe


@unittest.skipUnless(shutil.which("rustc"), "needs rustc")
class CudaToolsPreVoltaTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.tmp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(cls.tmp.cleanup)

    def _arches(self, tool: str, cc: str, *args: str, **env: str) -> list[str]:
        exe = build_probe(tool, Path(self.tmp.name))
        run = subprocess.run([str(exe), *args], env={**os.environ, "CC_UNDER_TEST": cc, **env},
                             capture_output=True, text=True, timeout=10, check=False)
        return [line[len("arch:"):] for line in run.stderr.splitlines() if line.startswith("arch:")]

    def test_uvm_tools_retarget_every_module_to_the_selected_device(self) -> None:
        for tool, modules in (("uvm_prefetch_advise_test", 1), ("uvm_replayable_fault_test", 2)):
            for cc, want in (("52", "sm_52"), ("60", "sm_60"), ("61", "sm_61"), ("70", "sm_70"), ("86", "sm_70")):
                with self.subTest(tool=tool, cc=cc):
                    self.assertEqual(self._arches(tool, cc), [f".target {want}"] * modules)
                    self.assertEqual(self._arches(tool, cc, "0000:0a:00.0", BY_BDF="1"), [f".target {want}"] * modules)

    def test_training_compiles_for_the_device(self) -> None:
        for cc, nvrtc, want in (("60", "libnvrtc.so.12", "60"), ("52", "libnvrtc.so.11.2", "52"),
                                ("70", "libnvrtc.so.11.2", "70"), ("86", "libnvrtc.so.12", "70"),
                                ("86", "libnvrtc.so.13", "75")):
            with self.subTest(cc=cc, nvrtc=nvrtc):
                self.assertEqual(self._arches("cuda_ml_training_parity", cc, NVRTC=nvrtc),
                                 [f"--gpu-architecture=compute_{want}"])


if __name__ == "__main__":
    unittest.main()
