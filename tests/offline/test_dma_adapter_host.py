"""Run the real coherent DMA adapter with the Rust PCI and page simulators."""

from pathlib import Path
import subprocess
import tempfile
import unittest

from native_fixture import KERNEL


class DmaAdapterHostTests(unittest.TestCase):
    def _run_adapter(self, *cfg):
        # The native fixture covers platform devices, bad PRI addresses,
        # forged mapping tokens, barriers, failed quiescence and abandon.
        with tempfile.TemporaryDirectory() as tmp:
            binary = Path(tmp) / "dma"
            subprocess.run([
                "rustc", "--edition=2024", "--test", "--cfg", "nv_rs_dma_host", *cfg,
                KERNEL / "nvidia/dma_native.rs", "-o", binary,
            ], check=True, timeout=60)
            result = subprocess.run([binary, "--test-threads=1"], check=True, capture_output=True,
                                    text=True, timeout=30)
            self.assertIn("native_adapter_exercises_allocation_tokens_copies_barriers_and_teardown ... ok",
                          result.stdout)

    def test_dma_adapter_x86_mode(self):
        self._run_adapter("--cfg", "CONFIG_X86")

    def test_dma_adapter_non_x86_mode(self):
        self._run_adapter()


if __name__ == "__main__":
    unittest.main()
