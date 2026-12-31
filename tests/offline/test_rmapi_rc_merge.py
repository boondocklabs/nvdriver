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
        (32, 1, 0x20, (3, 3, 0x22)),
        (80, 1, 0x20, (3, 3, 0x22)),
    ] {
        let mut first = Fault { xid, mask:1, detail, warp_esr, ..Fault::EMPTY };
        let (detail, warp_esr) = match xid {
            31 => (0x8000, 0x10100),
            13 => (0x55, 0x66),
            _ => (2, 2),
        };
        let second = Fault { mask:2, detail, warp_esr, ..first };
        assert!(!first.merge(Fault { generation:1, ..second }, true));
        assert_eq!(first.merge(second, true), xid != 31);
        assert_eq!((first.mask, first.detail, first.warp_esr), expected);
        assert_eq!(first.detail_word(), u64::from(expected.0) << 32 | u64::from(expected.1));
    }
    let xids = [8, 13, 31, 32, 48, 80];
    for xid in xids {
        let mut first = Fault { generation: 1, instance: 1, xid, ..Fault::EMPTY };
        let second = Fault { mask: 1, detail: 1, warp_esr: 1, ..first };
        assert!(!first.merge(Fault { instance: 2, ..second }, true));
        assert!(!first.merge(Fault { generation: 2, ..second }, true));
        for other in xids {
            if other != xid {
                assert!(!first.merge(Fault { xid: other, ..second }, true));
            }
        }
        assert_eq!((first.xid, first.detail_word(), first.warp_esr), (xid, 0, 0));
    }
    let mut mmu = Fault { xid: 31, instance: 1, restarts: 5, ..Fault::EMPTY };
    assert!(!mmu.merge(Fault { detail: 1, ..mmu }, true));
    assert!(!mmu.merge(Fault { mask: 1, ..mmu }, true));
    assert!(mmu.merge(Fault { warp_esr: 6, ..mmu }, true));
    let mut diag = Fault { instance: 0, ..mmu };
    assert!(diag.merge(Fault { restarts: 6, ..diag }, true));
    assert!(!mmu.merge(Fault { restarts: 6, ..mmu }, true));
    assert_eq!(mmu.restarts, 5);
    let nack = Fault { xid: 13, detail: 42, warp_esr: 0x20, ..Fault::EMPTY };
    let real = Fault { detail: 21, warp_esr: 0xe, restarts: 4, ..nack };
    let mut gv100 = nack;
    assert!(gv100.merge(real, true));
    assert!(gv100.merge(nack, true));
    assert_eq!((gv100.warp_esr, gv100.detail, gv100.restarts), (0xe, 21, 4));
    let mut pascal = nack;
    assert!(pascal.merge(real, false));
    assert_eq!((pascal.warp_esr, pascal.detail), (0x20, 42));
    let mut no_esr = Fault { warp_esr: 0, ..real };
    assert!(no_esr.merge(nack, true));
    assert_eq!(no_esr.warp_esr, 0);
}
""", "rmapi_rc_merge")
