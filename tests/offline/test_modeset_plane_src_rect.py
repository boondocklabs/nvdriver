# SPDX-License-Identifier: MIT
import unittest

from native_fixture import KERNEL, function, run_rust


class TestModesetPlaneSrcRect(unittest.TestCase):
    def test_compiled_src_rect_resolution_and_atomic_check(self):
        src = (KERNEL / "nvidia-modeset/modeset_hw_commit_native.rs").read_text()
        run_rust(function(src, "dimensions") + function(src, "source_rect") + """
struct Commit { src_x:u32, src_y:u32, src_w:u32, src_h:u32, fb_width:u32, fb_height:u32 }
fn main() {
    let mut c = Commit { src_x:0, src_y:0, src_w:0, src_h:0, fb_width:3840, fb_height:1080 };
    assert_eq!(source_rect(&c), Ok((0, (1080 << 16) | 3840)));
    c.src_x = 1920;
    assert_eq!(source_rect(&c), Err(-22));
    c.src_w = 1920;
    assert_eq!(source_rect(&c), Ok((1920, (1080 << 16) | 1920)));
    c.src_y = 10;
    assert_eq!(source_rect(&c), Err(-22));
    c.src_h = 1070;
    assert_eq!(source_rect(&c), Ok(((10 << 16) | 1920, (1070 << 16) | 1920)));
    for bad in [0x10000, u32::MAX] {
        c.src_y = bad;
        assert_eq!(source_rect(&c), Err(-22));
        c.src_y = 0;
        c.src_x = bad;
        assert_eq!(source_rect(&c), Err(-22));
        c.src_x = 0;
    }
    c.fb_width = 0x8000;
    c.src_w = 0x8000;
    assert_eq!(source_rect(&c), Err(-22));
    c.src_w = 0x7fff;
    assert!(source_rect(&c).is_ok());
    c.fb_width = 0x1_0000;
    assert_eq!(source_rect(&c), Err(-22));
    c.fb_width = 0;
    c.src_w = 0;
    assert_eq!(source_rect(&c), Err(-22));
}
""")
        drm = (KERNEL / "nvidia-drm/drm_atomic_native.rs").read_text()
        self.assertIn("(s.src_x | s.src_y | s.src_w | s.src_h) & 0xffff != 0", drm)
        self.assertIn("!gem::framebuffer::primary_pitch_valid(s.fb)", function(drm, "plane_check"))
        fb = (KERNEL / "nvidia-drm/drm_framebuffer_native.rs").read_text()
        run_rust(function(fb, "pitch_aligned") + function(fb, "primary_pitch_fits") + """
fn main() {
    for pitch in [0,1,63,65,129] { assert!(!pitch_aligned(pitch)); }
    for pitch in [64,128,7680,13760,15424,0x7ffc0] {
        assert!(primary_pitch_fits(pitch, true));
        assert!(primary_pitch_fits(pitch, false));
    }
    for pitch in [0,32,13792,15392] {
        assert!(!primary_pitch_fits(pitch, true));
        assert!(!primary_pitch_fits(pitch, false));
    }
    for pitch in [0x80000,0xffff_ffc0] {
        assert!(!primary_pitch_fits(pitch, true));
        assert!(primary_pitch_fits(pitch, false));
    }
}
""")
        for dim in "xywh":
            self.assertIn(f"commit.src_{dim} = state.src_{dim} >> 16", drm)

    def test_window_channel_programs_point_in_and_cropped_size(self):
        src = (KERNEL / "nvidia-modeset/modeset_hw_commit_native.rs").read_text()
        window = function(src, "window")
        for method, index in [("POINT_IN0", 0), ("CROPPED_SIZE_IN", 1), ("SIZE_OUT", 1)]:
            self.assertIn(f"(WIN_SET_{method}, crop.{index})", window)
