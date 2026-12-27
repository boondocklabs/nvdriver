"""Exercise the native wall clock, monotonic clock and allocator."""
import unittest

from native_fixture import KERNEL, run_rust
from timer_thread_fixture import exercise


class ClockAdapterTests(unittest.TestCase):
    def test_clock_and_clock_store_adapters_host_unit(self):
        exercise("clock_store")
        source = (KERNEL.parent / "tests/system-time/fixture.rs").read_text()
        source = source.replace("../../kernel-open", str(KERNEL)).replace(
            'unreachable!("the fixture uses only the real-time clock")', '0x1234_5678_abcdef')
        source = source.replace("fn main() {", """fn main() {
            assert_eq!(clock::nv_rs_clock_monotonic_ns(), 0x1234_5678_abcdef);
            assert_eq!(clock::nv_rs_clock_tick_resolution_ns(), 1_000_000);
        """)
        self.assertEqual(run_rust(source, cfg=("nv_rs_clock_host",)).strip(), "35")


if __name__ == "__main__":
    unittest.main()
