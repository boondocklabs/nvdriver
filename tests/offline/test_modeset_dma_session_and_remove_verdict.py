# SPDX-License-Identifier: MIT
"""Exercise the actual Rust DMA lifetime table and check the PCI remove wiring."""

from pathlib import Path
import subprocess
import tempfile
import unittest


NATIVE = Path(__file__).resolve().parents[2] / "kernel-open" / "nvidia"


class ModesetDmaSession(unittest.TestCase):
    def test_session_verdict_isolation_reset_capacity_and_replacement(self):
        with tempfile.TemporaryDirectory() as tmp:
            binary = Path(tmp) / "sessions"
            subprocess.run(["rustc", "--edition=2024", "--test", str(NATIVE / "modeset_sessions.rs"),
                            "-o", str(binary)], check=True)
            subprocess.run([str(binary)], check=True)

    def test_pci_remove_propagates_runtime_and_firmware_stop_outcomes(self):
        pci = (NATIVE / "pci_driver_native.rs").read_text()
        self.assertIn("modeset_exports::note_gpu_probe(", pci)
        remove = pci.split('fn remove(pdev:', 1)[1]
        self.assertLess(remove.index("drain_before_remove("), remove.index("note_gpu_quiescence("))
        self.assertLess(remove.index("nv_rs_gpu_pm_suspend_cleanup("), remove.index("note_gpu_quiescence("))
        self.assertRegex(remove, r"note_gpu_quiescence\(gpu_id,\s*binding.session_id\(\),\s*stop == 0 && cleanup == 0")
        self.assertLess(remove.index("note_gpu_quiescence("), remove.index("unmap_device_dma("))

    def test_retirement_and_retry_consider_original_binding(self):
        dma = (NATIVE / "modeset_dma.rs").read_text()
        retained = (NATIVE / "modeset_retained.rs").read_text()
        self.assertIn("may_release_dma(handle.gpu, dma.session)", dma)
        self.assertIn("may_release_dma(gpu, dma.session)", retained)
        self.assertIn("nv_rs_modeset_dma_gpu_current_session(gpu) != dma.session", retained)
        self.assertIn("nv_rs_modeset_dma_gpu_session_stop_confirmed(gpu, dma.session)", retained)


if __name__ == "__main__":
    unittest.main()
