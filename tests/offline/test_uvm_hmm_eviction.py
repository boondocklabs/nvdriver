"""Exercise the native PFN handoff with Linux page migration simulated."""
import unittest
from native_fixture import KERNEL, run_rust


class EvictionGuard(unittest.TestCase):
    def test_finalize_once_on_rollback_rejection_and_commit(self):
        src = (KERNEL / "nvidia/uvm_hmm.rs").read_text()
        trait = src[src.index("    trait Isolated {"):src.index("    impl Isolated for Setup")]
        guard = src[src.index("        struct Eviction {"):src.index("        // The registry")]
        run_rust("""
use core::ffi::c_ulong;
mod linux {
    use super::c_ulong;
    use std::sync::Mutex;

    pub const MIGRATE_PFN_MIGRATE: c_ulong = 2;
    pub static FINALIZED: Mutex<Vec<(c_ulong, c_ulong)>> = Mutex::new(Vec::new());

    pub unsafe fn migrate_device_pages(src: &mut c_ulong, dst: &mut c_ulong, n: usize) {
        assert_eq!(n, 1);
        assert_eq!(*src, 0x103);
        match *dst {
            0x201 => *src &= !MIGRATE_PFN_MIGRATE,
            0x301 => {}
            other => panic!("unexpected destination {other}"),
        }
    }

    pub unsafe fn migrate_device_finalize(src: &mut c_ulong, dst: &mut c_ulong, n: usize) {
        assert_eq!(n, 1);
        FINALIZED.lock().unwrap().push((*src, *dst));
    }
}
""" + trait + guard + """
fn main() {
    let isolated = || Eviction { src: 0x103, dst: 0 };
    drop(isolated());
    assert!(!isolated().install(0x201));
    assert!(isolated().install(0x301));
    assert_eq!(*linux::FINALIZED.lock().unwrap(),
        [(0x103, 0), (0x101, 0x201), (0x103, 0x301)]);
}
""")


if __name__ == "__main__":
    unittest.main()
