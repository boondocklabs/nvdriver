# SPDX-License-Identifier: MIT
"""Check R580 per-head target validation and error reporting."""
import unittest

from native_fixture import KERNEL, function, run_rust


class SetModeTargets(unittest.TestCase):
    def test_validate_selected_targets_and_return_status(self):
        source = (KERNEL / "nvidia-modeset/nvkms_modes_native.rs").read_text()
        run_rust("""
type Status=Result<(),i32>;
const EPERM:i32=-1;
""" + function(source, "set_mode_status") + """
fn main() {
    let mut r=[0;2048];
    assert_eq!(set_mode_status(2,[1;5],4,|_,_|panic!(),|_|panic!(),&mut r),Err(EPERM));
    assert_eq!(r[0],1);
    r.fill(0);
    assert_eq!(set_mode_status(1,[0x1f,3,4,0,1],3,|h,b| h!=2 || b!=u32::MAX,
        |b| b==1 || b==2,&mut r), Err(EPERM));
    assert_eq!((r[0],r[8],r[16],r[16+0x1f0],r[16+0x3e0]),(0,1,0,2,7));
    r.fill(0);
    assert_eq!(set_mode_status(1,[0x2,4,3,4,4],2,|h,b| h==1 && b<=2,|b| b<=2,&mut r),Ok(()));
    assert_eq!(r,[0;2048]);
    assert_eq!(set_mode_status(1,[0x1,4,0,0,0],4,|_,_| false,|_| false,&mut r), Err(EPERM));
    assert_eq!(r[16],7);
}
""")
