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
    let mut data = Vec::new();
    std::io::stdin().read_to_end(&mut data).unwrap();
    let timing = if data.len() == 18 {
        modes::parse_dtd(&data, 520, 320, true).unwrap()
    } else {
        let mut mode = modes::NvkmsModeTiming::default();
        assert_eq!(modes::validate_mode_index_from_edid(&data, 0, &mut mode), 0);
        mode
    };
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
                           check=True, timeout=60)
            dtd = bytearray.fromhex("02 3a 80 18 71 38 2d 40 58 2c 45 00 00 00 00 00 00 1e")
            # Stock 580.178.04 NvModeTimings for 1920x1080p60 at 148.5 MHz.
            wire = bytearray.fromhex(
                "20 ee d9 08 00 00 00 00 60 ea 00 00 80 07 d8 07 "
                "04 08 98 08 00 00 38 04 3c 04 41 04 65 04 00 00 "
                "00 00 00 00 01 00 01 00 00 00 00 00 00 00 00 00"
            )
            def check(label, descriptor, expected):
                with self.subTest(case=label):
                    res = run_probe(tmp / "probe", f"stock_wire_records[{label}]",
                                    input=bytes(descriptor), capture_output=True)
                    self.assertEqual(res.stdout, bytes(expected))

            for image, size_mm in [
                ("01 00 00", "01 00 00 00"),
                ("02 00 00", "02 00 00 00"),
                ("03 00 00", "03 00 00 00"),
                ("04 00 00", "04 00 00 00"),
                ("10 09 00", "00 00 00 00"),  # Exact 16:9 pair
                ("20 12 00", "20 00 12 00"),  # 32 x 18 mm
                ("4b 4a 21", "4b 02 4a 01"),  # 587 x 330 mm
            ]:
                dtd[12:15] = bytes.fromhex(image)
                wire[30:34] = bytes.fromhex(size_mm)
                check(image, dtd, wire)

            # Same converter with 540-line fields. Both 1080i DTDs use
            # 562 whole lines per field and report vTotal 1124 at +28.
            for rate, descriptor, expected in [
                (60, "01 1d 80 18 71 1c 16 20 58 2c 25 00 0f 28 21 00 00 9e",
                 "10 f7 6c 04 00 00 00 00 60 ea 00 00 80 07 d8 07 "
                 "04 08 98 08 00 00 38 04 3c 04 46 04 64 04 0f 02 "
                 "28 01 01 00 01 00 01 00 00 00 00 00 00 00 00 00"),
                (50, "01 1d 80 d0 72 1c 16 20 10 2c 25 80 10 09 00 00 00 9e",
                 "10 f7 6c 04 00 00 00 00 50 c3 00 00 80 07 90 09 "
                 "bc 09 50 0a 00 00 38 04 3c 04 46 04 64 04 00 00 "
                 "00 00 01 00 01 00 01 00 00 00 00 00 00 00 00 00"),
            ]:
                check(f"1080i{rate}", bytes.fromhex(descriptor), bytes.fromhex(expected))

            # DisplayID Type VII has a 1 kHz clock. R580 _nv003325kms
            # computes refresh before rounding to 10 kHz. _nv000614kms
            # also preserves the exact VGA clock via _nv000578kms.
            edid = bytearray(256)
            edid[:8] = bytes.fromhex("00 ff ff ff ff ff ff 00")
            edid[18:20] = bytes([1, 4])
            edid[38:54] = bytes([1] * 16)
            edid[126] = 1
            edid[127] = -sum(edid[:127]) & 255
            edid[128:136] = bytes([0x70, 0x20, 23, 0, 0, 0x22, 1, 20])
            for clock, tail, hz, mhz in [
                (148494, "047f07170157802b0037042c0003800400", 148490000, 59998),
                (148495, "047f07170157802b0037042c0003800400", 148500000, 59998),
                (25175, "047f029f000f005f00df012c0009000100", 25175000, 59940),
                (25176, "047f029f000f005f00df012c0009000100", 25180000, 59943),
            ]:
                edid[136:156] = (clock - 1).to_bytes(3, "little") + bytes.fromhex(tail)
                edid[156] = -sum(edid[129:156]) & 255
                edid[255] = -sum(edid[128:255]) & 255
                with self.subTest(clock=clock):
                    res = run_probe(tmp / "probe", f"displayid[{clock}]",
                                    input=bytes(edid), capture_output=True)
                    self.assertEqual(res.stdout[:12], hz.to_bytes(8, "little") + mhz.to_bytes(4, "little"))


if __name__ == "__main__":
    unittest.main()
