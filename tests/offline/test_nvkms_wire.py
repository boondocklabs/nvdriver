"""Exercise the production per-file NVKMS wire policy without a GPU."""
from pathlib import Path
import subprocess
import tempfile
import unittest


class Wire(unittest.TestCase):
    def test_wire(self):
        source = Path(__file__).resolve().parents[2] / "kernel-open/nvidia-modeset/nvkms_wire.rs"
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "wire.rs"
            root.write_text(f'const EINVAL:i32 = -22;\n#[path="{source}"] mod wire;\n')
            binary = root.with_suffix("")
            subprocess.run(["rustc", "--edition=2021", "--test", root, "-o", binary], check=True)
            subprocess.run([binary], check=True)
