"""The RM trace decodes complete failing control, allocation and heap replies."""
import unittest
from native_fixture import KERNEL, function, run_rust_case

FIXTURE = r"""
fn main() {
    let mut top = [0; 0xbc];
    for (i, chunk) in top.chunks_exact_mut(4).enumerate() {
        chunk.copy_from_slice(&(0x1000 + 4 * i as u32).to_ne_bytes());
    }
    assert_eq!(failure(0x4a, &top[..0xb8]), Some((0x1000, 0x1008, 0x1014)));
    assert_eq!(failure(0x4a, &top[..0xb7]), None);
    top[0x14..0x18].fill(0);
    assert_eq!(failure(0x4a, &top), None);
    assert_eq!(failure(0x2a, &top[..0x20]), Some((0x1000, 0x1008, 0x101c)));
    assert_eq!(failure(0x2b, &top[..0x30]), Some((0x1000, 0x100c, 0x1028)));
    assert_eq!(failure(0x2b, &top[..0x20]), Some((0x1000, 0x100c, 0x101c)));
    assert_eq!(failure(0x29, &top), None);
}
"""


class RmOpStatus(unittest.TestCase):
    def test_decodes_each_request(self):
        text = (KERNEL / "nvidia/rmapi_trace.rs").read_text()
        run_rust_case(function(text, "failure") + FIXTURE, "rmapi_rm_op_status")


if __name__ == "__main__":
    unittest.main()
