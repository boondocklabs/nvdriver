"""Check deferred recovery coalescing in the native Rust fault queue."""
import unittest

from native_fixture import KERNEL, run_rust_case


class RcMergeTests(unittest.TestCase):
    def test_merge_rules(self):
        source = (KERNEL / "nvidia/rmapi_pgraph_rc.rs").read_text()
        fault = source[source.index("#[derive(Clone, Copy)]"):source.index("struct Request")]
        run_rust_case(fault.rsplit("#[derive", 1)[0] + """
fn main() {
    for (xid, detail, warp_esr, expected) in [
        (31, 0x4000, 0x80, (1, 0x4000, 0x80)),
        (13, 0, 0, (3, 0x55, 0x66)),
        (32, 1, 1, (3, 3, 3)),
    ] {
        let mut first = Fault { xid, mask:1, detail, warp_esr, ..Fault::EMPTY };
        let (detail, warp_esr) = match xid {
            31 => (0x8000, 0x10100),
            13 => (0x55, 0x66),
            _ => (2, 2),
        };
        let second = Fault { mask:2, detail, warp_esr, ..first };
        assert!(!first.merge(Fault { generation:1, ..second }));
        assert!(first.merge(second));
        assert_eq!((first.mask, first.detail, first.warp_esr), expected);
    }
}
""", "rmapi_rc_merge")
