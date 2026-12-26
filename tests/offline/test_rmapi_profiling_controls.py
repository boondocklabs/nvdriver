"""Clearing NVLink error counters must remain privileged with unprivileged profiling."""

import unittest

from native_fixture import KERNEL, function, run_rust_case


class ProfilingControls(unittest.TestCase):
    def test_clearing_nvlink_counters_needs_an_administrator(self):
        source = (KERNEL / "nvidia/rmapi_ioctl_native.rs").read_text()
        self.assertRegex(
            source,
            r"if !admin && nv_rs_unpriv_profiling\(\) && profiling_request\(req.command, top\)"
            r"\s*\{\s*admin = true;",
        )
        run_rust_case("""
const CONTROL: u32 = 0x2a;
const ALLOC: u32 = 0x2b;
struct Buffer<'a> { data: &'a [u32; 4], len: usize }
impl Buffer<'_> {
    fn word(&self, offset: usize) -> u32 {
        assert!(offset + 4 <= self.len && offset % 4 == 0);
        self.data[offset / 4]
    }
}
""" + function(source, "profiling_request") + """
fn main() {
    for (ctrl, allowed) in [
        (0x2080_3051, false), // Clear NVLink error counters
        (0x2080_3050, true),  // Adjacent read
        (0xb0cc_0101, true),  // Profiler class
        (0x2080_1201, false), // Unrelated control
    ] {
        let words = [0, 0, ctrl, 0xb0cc];
        let mut top = Buffer { data: &words, len: 16 };
        assert_eq!(profiling_request(CONTROL, &top), allowed);
        assert!(profiling_request(ALLOC, &top));
        top.len = 11;
        assert!(!profiling_request(CONTROL, &top));
        assert!(!profiling_request(ALLOC, &top));
    }
}
""", "rmapi_profiling_controls")


if __name__ == "__main__":
    unittest.main()
