"""The rt failure log samples noisy NOT_SUPPORTED pairs separately (#2354)."""

import unittest

from native_fixture import KERNEL, function, run_rust_case


class RtLogFilterTests(unittest.TestCase):
    def test_noisy_unsupported_polls_use_separate_rate_limit(self):
        source = (KERNEL / "nvidia/rmapi_trace.rs").read_text()
        runtime = function(source, "runtime")
        self.assertIn("if sample_unsupported(command, id, status)", runtime)
        self.assertIn("if !limited(6)", runtime)
        self.assertIn("if index == 6", source)
        self.assertIn("b::__msecs_to_jiffies(60_000)", source)
        self.assertIn("(*limit).burst = 1", source)
        run_rust_case(function(source, "sample_unsupported") + "\n" +
                      function(source, "report_control") + """
fn main() {
    for (cmd, id) in [(0x2b, 0xc639), (0x2b, 0xc640), (0x2a, 0x2080a61d), (0x2a, 0x2080852f)] {
        assert!(sample_unsupported(cmd, id, 0x56));
        assert!(!sample_unsupported(cmd ^ 1, id, 0x56));
        for status in [0x1f, 0x40] {
            assert!(!sample_unsupported(cmd, id, status));
            assert!(report_control(id, status, 0));
        }
    }
    assert!(!report_control(0x2080012f, 0x56, 0));
    assert!(!sample_unsupported(0x2a, 0x2080a618, 0x56));
    assert!(report_control(0x2080a618, 0x56, 0));
    assert!(!sample_unsupported(0x2b, 0xc637, 0x56));
}
""", "rt_filter")


if __name__ == "__main__":
    unittest.main()
