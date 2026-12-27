"""Test hrtimer and jiffy timer ownership against the supported Rust kernel API."""
import unittest
from timer_thread_fixture import exercise


class NanoTimerAdapterTests(unittest.TestCase):
    def test_nano_timer_lifecycle_and_cancel_race(self):
        exercise("nano_timer")


if __name__ == "__main__":
    unittest.main()
