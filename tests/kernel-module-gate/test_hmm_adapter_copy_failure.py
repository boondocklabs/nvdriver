"""Run the native scan with device loss, channel refusal and per-page copy errors."""
import os
import sys
from pathlib import Path
import unittest

ROOT = Path(os.environ.get("NV_RS_TEST_ROOT", Path(__file__).resolve().parents[2])).resolve()
sys.path.insert(0, str(ROOT / "tests/offline"))
from native_fixture import function, run_rust  # noqa: E402


class HmmCopyFailure(unittest.TestCase):
    def test_device_loss_never_installs_an_empty_page(self):
        hmm = (ROOT / "kernel-open/nvidia/uvm_hmm.rs").read_text()
        copy = function(hmm, "copy_isolated", "    ") if "fn copy_isolated(" in hmm else ""
        self.assertIn("Some(pagemap::State::Active) => {}", copy)
        self.assertNotIn("setup.install(", copy)
        self.assertLess(copy.index("return Err(-(b::ENODEV"), copy.index("Reservation::prepare("))
        fault = function(hmm, "fault", "            ")
        self.assertLess(fault.index("!= Some(State::Active)"), fault.index("migrate_one("))
        self.assertIn("VM_FAULT_SIGBUS", fault[fault.index("!= Some(State::Active)"):fault.index("migrate_one(")])

    def test_eviction_pass(self):
        hmm = (ROOT / "kernel-open/nvidia/uvm_hmm.rs").read_text()
        drain = function(hmm, "drain", "        ")
        run_rust(r'''
use std::sync::atomic::{Ordering, AtomicU64};
use std::cell::RefCell;
mod b {
    pub const EIO:u32=5;
    pub const ENODEV:u32=19;
    pub unsafe fn msleep(_:u32) {}
}
mod hm { pub enum Outcome { Moved, Retry, Held, Rejected(i32) } }
mod uvm_node { pub unsafe fn hmm_frame_busy(_:u64,_:usize,_:u64)->bool { false } }
struct RmapiGuard;
struct UvmGuard;
impl UvmGuard { fn lock() -> Self { Self } }
struct Allocation { mm:usize, pages:Pages }
impl Allocation { fn address(&self,_:u64)->&AtomicU64 { static VA:AtomicU64=AtomicU64::new(0); &VA } }
struct Pages;
impl Pages { fn resident(&self)->std::ops::Range<u64> { 0..3 } }
struct Range;
impl Range { fn pfn(&self, index:u64)->Option<u64> { Some(index) } }
struct PageMap { range:Range, events:RefCell<Vec<u64>>, rc:i32 }
impl PageMap {
    unsafe fn evict(&self,_:&Allocation, index:u64,_:Option<&RmapiGuard>) -> Result<hm::Outcome,i32>{
        self.events.borrow_mut().push(index);
        if index != 0 { return Ok(hm::Outcome::Moved) }
        match self.rc {
            1 => Ok(hm::Outcome::Retry),
            2 => Ok(hm::Outcome::Held),
            -19 => Err(-19),
            rc => Ok(hm::Outcome::Rejected(rc)),
        }
    }
}
mod hmm { pub mod device { pub mod pagemap {
    use crate::*;
    pub(crate) ''' + drain + r'''
}}}
fn main() {
    let root = Allocation {mm:1, pages:Pages};
    for rc in [1,2,-19,-5,-22] {
        let map=PageMap {range:Range,events:RefCell::new(vec![]),rc};
        let left=hmm::device::pagemap::drain(&map, &root, None, &mut 1);
        let seen=map.events.into_inner();
        match rc {
            -19 => {assert_eq!(left,0);assert_eq!(seen,[0]);},
            -5 => assert_eq!(seen,[0,0]),
            _ => assert_eq!(seen,[0,1,2,0,1,2]),
        }
    }
}
''')


if __name__ == "__main__":
    unittest.main()
