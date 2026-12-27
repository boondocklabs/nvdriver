"""Exercise native Rust thread storage, lock flags and task references."""
import unittest
from timer_thread_fixture import exercise


class ThreadStateAdapterTests(unittest.TestCase):
    def test_thread_state_adapter_host_unit(self):
        exercise("thread_state")


if __name__ == "__main__":
    unittest.main()
