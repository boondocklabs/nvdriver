# SPDX-License-Identifier: MIT
import unittest

from native_fixture import KERNEL, function, run_rust


class TestModesetCursorOff(unittest.TestCase):
    def test_cursor_off_updates_cached_state(self):
        src = (KERNEL / "nvidia-modeset/modeset_hw_commit_native.rs").read_text()
        run_rust(function(src, "cursor_control_disabled") + """
fn main() {
    assert_eq!(cursor_control_disabled(0xc37d), 0);
    assert_eq!(cursor_control_disabled(0xc57d), 0xcf);
    assert_eq!(cursor_control_disabled(0xca7d), 0xcf);
}
""")
        self.assertIn("cursor_control_disabled(", function(src, "core_cursor"))
        self.assertIn("handle: cursor.map_or(0,", src)
        changed = src.index("else if state.cursor != cursor_state")
        emit = src.index("core_cursor(display, commit", changed)
        self.assertGreater(src.index("state.cursor = cursor_state", changed), emit)
