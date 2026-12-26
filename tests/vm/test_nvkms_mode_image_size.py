"""Check the Rust DTD parser and native NvModeTimings image dimensions."""

from pathlib import Path
import subprocess
import tempfile
import unittest

if __package__:
    from .cc_helper import run_probe
else:
    from cc_helper import run_probe

ROOT = Path(__file__).resolve().parents[2]
MODES = ROOT / "src/nvidia/src/nvkms"
ENCODER = ROOT / "kernel-open/nvidia-modeset/nvkms_modes_native.rs"
RUST_PROBE = """
use std::io::{Read, Write};
const EINVAL: i32 = -22;
#[allow(dead_code)]
mod modes;
#[allow(dead_code)]
mod le;
use modes::*;
unsafe trait AsBytes: Sized {
    fn as_bytes(&self) -> &[u8] {
        // SAFETY: Implementors have no padding or uninitialized bytes.
        unsafe { std::slice::from_raw_parts(std::ptr::from_ref(self).cast(), size_of::<Self>()) }
    }
}
// STOCK_TIMING
fn main() {
    let mut dtd = [0; 18];
    std::io::stdin().read_exact(&mut dtd).unwrap();
    let timing = modes::parse_dtd(&dtd, 520, 320, true).unwrap();
    let wire = StockTiming::encode(&timing);
    std::io::stdout().write_all(wire.as_bytes()).unwrap();
}
"""


class DetailedTimingImageSizeTest(unittest.TestCase):
    def test_stock_wire_records(self):
        source = ENCODER.read_text()
        start = source.rindex("#[repr(C)]", 0, source.index("struct StockTiming {"))
        encoder = source[start:source.index("    fn decode(", start)] + "}"
        program = RUST_PROBE.replace("// STOCK_TIMING", encoder)
        with tempfile.TemporaryDirectory() as tmp:
            tmp = Path(tmp)
            (tmp / "modes.rs").symlink_to(MODES / "modes.rs")
            (tmp / "mode_timing.rs").symlink_to(MODES / "mode_timing.rs")
            (tmp / "le.rs").symlink_to(MODES.parent / "le.rs")
            (tmp / "probe.rs").write_text(program)
            subprocess.run(["rustc", "--edition=2024", tmp / "probe.rs", "-o", tmp / "probe"],
                           check=True)
            dtd = bytearray.fromhex("02 3a 80 18 71 38 2d 40 58 2c 45 00 00 00 00 00 00 1e")
            # Stock 580.178.04 NvModeTimings for 1920x1080p60 at 148.5 MHz.
            wire = bytearray.fromhex(
                "20 ee d9 08 00 00 00 00 60 ea 00 00 80 07 d8 07 "
                "04 08 98 08 00 00 38 04 3c 04 41 04 65 04 00 00 "
                "00 00 00 00 01 00 01 00 00 00 00 00 00 00 00 00"
            )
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
                    wire[30:34] = bytes.fromhex(size_mm)
                    res = run_probe(
                        tmp / "probe", f"stock_wire_records[{image}]",
                        input=bytes(dtd), capture_output=True,
                    )
                    self.assertEqual(res.stdout, wire)


if __name__ == "__main__":
    unittest.main()
