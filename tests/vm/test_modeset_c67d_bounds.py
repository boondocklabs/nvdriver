"""Exercise the Rust bounds and cursor method encodings without a display."""
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

SOURCE = Path(__file__).resolve().parents[2] / "kernel-open/nvidia-modeset"


def function(path, name):
    source = (SOURCE / path).read_text()
    start = source.index(f"fn {name}(")
    return source[start:source.index("\n}", start) + 2]


class CoreBoundsTests(unittest.TestCase):
    def test_recorded_method_payloads(self):
        commit = "modeset_hw_commit_native.rs"
        functions = [
            function(commit, "core_usage_bounds"),
            function(commit, "cursor_control_disabled"),
            function("modeset_pushbuffer_native.rs", "nvdisp_cursor_size_code"),
        ]
        main = """
fn main() {
    for class in [0xc67d, 0xc77d] {
        for width in [640, 1920, 3840, 16384] {
            assert_eq!(core_usage_bounds(class, width),
                       (0x0e, 0x1011_0000 | (width + 22), 0x1014));
        }
        assert_eq!(cursor_control_disabled(class), 0xcf);
    }
    for (size, index) in [(32, 0), (64, 1), (128, 2), (256, 3)] {
        assert_eq!(nvdisp_cursor_size_code(size), index);
    }
    assert_eq!(core_usage_bounds(0xc37d, 1920), (0x3ffff, 0x120000, 4));
    assert_eq!(cursor_control_disabled(0xc37d), 0);
}
"""
        with tempfile.TemporaryDirectory() as tmp:
            binary = Path(tmp) / "bounds"
            subprocess.run(
                [os.environ.get("RUSTC", "rustc"), "--edition=2024", "-Dwarnings",
                 "-o", str(binary), "-"], input="\n".join([*functions, main]),
                text=True, check=True,
            )
            subprocess.run([binary], check=True)


if __name__ == "__main__":
    unittest.main()
