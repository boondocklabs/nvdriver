"""Exercise the Rust Vulkan probe's DRM identity selection without opening a GPU."""
import os
from pathlib import Path
import subprocess
import tempfile
import unittest


class VulkanSelectionTests(unittest.TestCase):
    def test_rust_device_selection(self):
        source = Path(__file__).resolve().parents[2] / "tools/vm/vulkan_smoke.rs"
        with tempfile.TemporaryDirectory() as tmp:
            probe = Path(tmp) / "selection"
            subprocess.run([os.environ.get("RUSTC", "rustc"), "--edition=2024", "--test",
                            str(source), "-o", str(probe)], check=True, timeout=60)
            subprocess.run([str(probe)], check=True, timeout=60)


if __name__ == "__main__":
    unittest.main()
