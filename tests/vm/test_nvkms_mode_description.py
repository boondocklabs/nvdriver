# SPDX-License-Identifier: MIT
"""Check CTA descriptions in an indexed reply, including non-CTA modes."""
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "offline"))
from native_fixture import KERNEL, run_rust_case


class ModeDescription(unittest.TestCase):
    def test_indexed_mode(self):
        source = (KERNEL / "nvidia-modeset/nvkms_modes_native.rs").read_text()
        timing = KERNEL.parent / "src/nvidia/src/nvkms/mode_timing.rs"
        text = source[source.index("struct CText"):source.index("struct InfoRequest")]
        run_rust_case(f"""
#![allow(dead_code)]
#[path="{timing}"] mod timing;
use timing::*;
use core::fmt::{{self, Write}};
""" + text + r"""
fn main(){
    for (vic, flags, description) in [
        (0, 0, ""),
        (1, 0, ""),
        (16, 0, "CTA-861G:# 16: 1920x1080x 59.940Hz/P"),
        (5, MODE_FLAG_INTERLACE, "CTA-861G:#  5: 1920x1080x 59.940Hz/I")
    ] {
        let mut reply = [0;512];
        reply[236]=1;
        reply[301]=0xa5;
        describe(&NvkmsModeTiming{hdisplay:1920,vdisplay:1080,refresh_mhz:59940,
            cta_vic:vic,flags,..Default::default()}, &mut reply);
        assert_eq!(&reply[56..66],b"1920x1080\0");
        assert_eq!(&reply[237..237+description.len()],description.as_bytes());
        assert_eq!(reply[237+description.len()],0);
        assert_eq!((reply[236],reply[301]),(1,0xa5));
    }
}
""", "nvkms_mode_description")
