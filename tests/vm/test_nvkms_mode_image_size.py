"""Check the Rust DTD parser and native NvModeTimings image dimensions."""

from pathlib import Path
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
MODES = ROOT / "src/nvidia/src/nvkms"
ENCODER = ROOT / "kernel-open/nvidia-modeset/nvkms_modes_native.rs"
RUST_PROBE = """
use std::io::{Read, Write};
const EINVAL: i32 = -22;
#[allow(dead_code)]
mod modes;
fn main() {
    let mut dtd = [0; 18];
    std::io::stdin().read_exact(&mut dtd).unwrap();
    let timing = modes::parse_dtd(&dtd, 520, 320, true).unwrap();
    let mut output = [0u8; 4];
    output[..2].copy_from_slice(&timing.image_size_mm[0].to_le_bytes());
    output[2..].copy_from_slice(&timing.image_size_mm[1].to_le_bytes());
    std::io::stdout().write_all(&output).unwrap();
}
"""


class DetailedTimingImageSizeTest(unittest.TestCase):
    def test_stock_wire_records(self):
        source = ENCODER.read_text()
        self.assertIn("image_size_mm: mode.image_size_mm", source)
        self.assertIn("offset_of!(StockTiming, image_size_mm) == 30", source)
        with tempfile.TemporaryDirectory() as tmp:
            tmp = Path(tmp)
            (tmp / "modes.rs").symlink_to(MODES / "modes.rs")
            (tmp / "mode_timing.rs").symlink_to(MODES / "mode_timing.rs")
            (tmp / "probe.rs").write_text(RUST_PROBE)
            subprocess.run(["rustc", "--edition=2024", tmp / "probe.rs", "-o", tmp / "probe"],
                           check=True)
            dtd = bytearray.fromhex("02 3a 80 18 71 38 2d 40 58 2c 45 00 00 00 00 00 00 1e")
            for image, size_mm in [
                ("01 00 00", "01 00 00 00"),
                ("02 00 00", "02 00 00 00"),
                ("03 00 00", "03 00 00 00"),
                ("04 00 00", "04 00 00 00"),
                ("10 09 00", "00 00 00 00"),
                ("20 12 00", "20 00 12 00"),
                ("4b 4a 21", "4b 02 4a 01"),
            ]:
                with self.subTest(image=image):
                    dtd[12:15] = bytes.fromhex(image)
                    self.assertEqual(subprocess.check_output([tmp / "probe"], input=dtd),
                                     bytes.fromhex(size_mm))


if __name__ == "__main__":
    unittest.main()
