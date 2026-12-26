"""Run the native C9 surface checks without a display."""
from pathlib import Path
import os
import subprocess
import tempfile
import unittest

SRC = Path(__file__).resolve().parents[2] / "kernel-open/nvidia-modeset"


class C9CoreDefaults(unittest.TestCase):
    def test_window_address(self):
        code = (SRC / "modeset_hw_commit_native.rs").read_text()
        start = code.index("fn window_address(")
        function = code[start:code.index("\n}", start) + 2]
        main = """
const EIO: i32 = -5;
struct Memory { is_vidmem: u8, vram_resolved: bool, vram_offset: u64 }
fn main() {
    for class in [0xc97e, 0xca7e] {
        let mut mem = Memory { is_vidmem: 1, vram_resolved: false, vram_offset: 0 };
        assert_eq!(window_address(class, Some(&mem), 0x1000, 0), Err(-5));
        mem.vram_resolved = true;
        assert_eq!(window_address(class, Some(&mem), 0, 0), Ok(Some(0)));
        assert_eq!(window_address(class, Some(&mem), 0, 4096), Ok(Some(4096)));
        mem.vram_offset = u64::MAX;
        assert_eq!(window_address(class, Some(&mem), 0, 1), Err(-22));
        mem.is_vidmem = 0;
        assert_eq!(window_address(class, Some(&mem), 0, 0), Ok(None));
        assert_eq!(window_address(class, None, 0x4000, 16), Ok(Some(0x4010)));
    }
    assert_eq!(window_address(0xc67e, None, 0, 0), Ok(Some(0)));
}
"""
        with tempfile.TemporaryDirectory() as tmp:
            binary = Path(tmp) / "address"
            subprocess.run([os.environ.get("RUSTC", "rustc"), "--edition=2021",
                            "-o", str(binary), "-"], input=function + main, text=True, check=True)
            subprocess.run([str(binary)], check=True)
        enable = code.split("fn kms_hw_commit_head_native(", 1)[1].split("let have_surface =", 1)[1]
        self.assertLess(enable.index("window_address("), enable.index("window_stream("))

    def test_memory_sources(self):
        code = (SRC / "modeset_memory_native.rs").read_text()
        self.assertIn("vram_resolved: false", code)
        self.assertEqual(code.count(".vram_resolved = true"), 3)
        for source in ("packet.offset", "vram.offset", "info.offset"):
            self.assertRegex(code, rf"(\w+)\.vram_offset = {source};\s+\1\.vram_resolved = true;")

    def test_modesets_never_arm_crc(self):
        session = (SRC / "modeset_display_session_native.rs").read_text()
        self.assertRegex(session, r"if caps.core_channel_class < 0xc97d \{\s+self.crc_notifiers\[")
        code = (SRC / "modeset_hw_commit_native.rs").read_text()
        enable = code.split("fn core_channel(", 1)[1].split("fn core_cursor(", 1)[0]
        self.assertNotIn("SET_CONTEXT_DMA_CRC", enable)
        self.assertNotIn("SET_CRC_CONTROL", enable)


if __name__ == "__main__":
    unittest.main()
