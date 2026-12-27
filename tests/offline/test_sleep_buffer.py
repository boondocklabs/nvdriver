"""Exercise native sleep-buffer DMA, allocation failure and concurrent release."""
from pathlib import Path
import unittest

from native_fixture import KERNEL, run_rust_case


class SleepBufferAdapterTests(unittest.TestCase):
    def test_sleep_buffer_semantics_faults_and_concurrency(self):
        # Share the PCI/DMA mocks with the CE suspend and restore test.
        fixture = Path(__file__).with_name("sleep_buffer_fixture.rs").read_text()
        mocks = fixture[:fixture.index("fn main() {")]
        mocks = mocks.replace('#[path = "../../', f'#[path = "{KERNEL.parent}/')
        cases = Path(__file__).with_name("sleep_buffer_faults.rs").read_text()
        for shift in (12, 14, 16):
            with self.subTest(host_page_shift=shift):
                program = mocks.replace("PAGE_SHIFT: u32 = 12;", f"PAGE_SHIFT: u32 = {shift};")
                run_rust_case(program + cases, f"sleep_buffer_{shift}")


if __name__ == "__main__":
    unittest.main()
