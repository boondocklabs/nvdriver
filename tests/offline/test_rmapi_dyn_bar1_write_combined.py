"""Exercise registration, partial rollback and final release in the Rust BAR1 adapter."""
import unittest
from native_fixture import KERNEL, function, run_rust_case


class DynamicBar1(unittest.TestCase):
    def test_registration_follows_the_mapping(self):
        src = (KERNEL / "nvidia/rmapi_bar1_dynamic.rs").read_text()
        register = function(src, "register")
        self.assertLess(register.index("entry.register_wc()"), register.index("KBox::into_raw(entry)"))
        run_rust_case("""
use std::sync::Mutex;
static EVENTS: Mutex<Vec<i64>> = Mutex::new(Vec::new());
static FAIL: Mutex<u64> = Mutex::new(0);
struct Segment { io_phys: u64, io_bytes: u64 }
struct Scatter([Segment;3]);
impl Scatter { fn segments(&self) -> &[Segment] { &self.0 } }
struct Mapping { scatter: Scatter, wc_registered: bool }
mod b {
    use super::*;
    pub unsafe fn arch_io_reserve_memtype_wc(addr:u64, size:u64) -> i32 {
        assert_eq!(size, addr * 4096);
        EVENTS.lock().unwrap().push(addr as i64);
        i32::from(*FAIL.lock().unwrap() == addr)
    }
    pub unsafe fn arch_io_free_memtype_wc(addr:u64, size:u64) {
        assert_eq!(size, addr * 4096);
        EVENTS.lock().unwrap().push(-(addr as i64));
    }
}
impl Mapping {
""" + function(src, "register_wc", "    ") + """
}
impl Drop for Mapping {
""" + function(src, "drop", "    ").replace('#[cfg(target_arch = "x86_64")]', "") + """
}
fn main() {
    for (fail, expected) in [(0,vec![1,2,3,-1,-2,-3]),(1,vec![1]),
                             (2,vec![1,2,-1]),(3,vec![1,2,3,-2,-1])] {
        *FAIL.lock().unwrap() = fail;
        let scatter = Scatter([1,2,3].map(|io_phys| Segment {io_phys, io_bytes: io_phys*4096}));
        let mut m = Mapping { scatter, wc_registered:false };
        m.register_wc();
        assert_eq!(m.wc_registered,fail == 0);
        drop(m);
        assert_eq!(std::mem::take(&mut *EVENTS.lock().unwrap()),expected);
    }
}
""", "rmapi_dyn_bar1_write_combined")


if __name__ == "__main__":
    unittest.main()
