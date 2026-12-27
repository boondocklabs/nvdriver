"""Offline tests for the GPU architecture that the CUDA programs for two or more GPUs load or compile.

Each program is built together with a small stand-in for the CUDA libraries that has two GPUs. The
stand-in reports a compute capability for each and prints the architecture of what the program loads
or compiles. Volta and newer must get what they always got, older GPUs their own architecture.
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
class CudaTwoGpuToolsPreVoltaTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.tmp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(cls.tmp.cleanup)

    def _arches(self, tool: str, cc0: str, cc1: str, **env: str) -> list[str]:
        exe = build_probe(tool, Path(self.tmp.name))
        run = subprocess.run([str(exe)], env={**os.environ, "CC0": cc0, "CC1": cc1, **env},
                             capture_output=True, text=True, timeout=10, check=False)
        self.assertEqual(run.returncode, 1, run.stderr)
        return [line[len("arch:"):] for line in run.stderr.splitlines() if line.startswith("arch:")]

    def test_each_gpu_loads_ptx_for_itself(self) -> None:
        for tool in ("cuda_p2p_cyclic_read_stress", "cuda_multigpu_parity", "cuda_vmm_p2p_parity"):
            for cc, want in ((("60", "60"), ("60", "60")), (("61", "60"), ("61", "60")),
                             (("52", "86"), ("52", "70")), (("70", "61"), ("70", "61")),
                             (("70", "70"), ("70", "70")), (("86", "90"), ("70", "70"))):
                with self.subTest(tool=tool, cc=cc):
                    self.assertEqual(self._arches(tool, *cc), [f".target sm_{arch}" for arch in want])

    def test_training_compiles_for_the_oldest_gpu(self) -> None:
        for cc, nvrtc, want in ((("60", "60"), "libnvrtc.so.12", "60"), (("61", "60"), "libnvrtc.so.12", "60"),
                                (("60", "61"), "libnvrtc.so.12", "60"), (("86", "52"), "libnvrtc.so.11.2", "52"),
                                (("70", "70"), "libnvrtc.so.11.2", "70"), (("86", "90"), "libnvrtc.so.12", "70"),
                                (("70", "86"), "libnvrtc.so.13", "75"), (("86", "90"), "libnvrtc.so.13", "75")):
            with self.subTest(cc=cc, nvrtc=nvrtc):
                self.assertEqual(self._arches("cuda_ddp_training_parity", *cc, NVRTC=nvrtc),
                                 [f"--gpu-architecture=compute_{want}"])


if __name__ == "__main__":
    unittest.main()
