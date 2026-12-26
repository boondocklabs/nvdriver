import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "offline"))
from native_fixture import KERNEL, function, run_rust_case

class BootDisplayTests(unittest.TestCase):
    def test_disconnect_and_hotplug_do_not_redefine_boot_outputs(self):
        path = KERNEL / "nvidia-modeset"
        src = (path / "modeset_backend_native.rs").read_text()
        session = (path / "modeset_display_session_native.rs").read_text()
        probe = session[session.index("let mut boot_displays"):session.index("let mut heads = if self.num_heads")]
        run_rust_case("""
const DISP_COMMON: u32 = 2;
const GET_BOOT_DISPLAYS: u32 = 0x73011e;
struct Connector { dpy_id: u32 }
struct Display { boot_display_mask: u32 }
struct Device { display: Display }
struct StandaloneDisplay {
    device: *mut Device, connectors: [Connector; 3], count: usize, status: i32,
}
impl StandaloneDisplay { fn refresh_connectors(&self) -> i32 { self.status } }
unsafe fn kms_rm_control(client: u32, obj: u32, cmd: u32, data: *mut u32, len: u32) -> i32 {
    assert_eq!((obj, cmd, len), (DISP_COMMON, GET_BOOT_DISPLAYS, 8));
    unsafe { assert_eq!((*data, *data.add(1)), (0, 0)); *data.add(1) = 5; }
    client as i32
}
impl Display { fn probe(&mut self, client: u32) {
""" + probe + """
} }
unsafe """ + function(src, "kms_standalone_query_display") + """
fn main() {
    for status in [0, 1] {
        let mut dev = Device { display: Display { boot_display_mask: 0 } };
        dev.display.probe(status);
        let mut d = StandaloneDisplay { device: &raw mut dev, count: 3, status: 0,
            connectors: [1,2,4].map(|dpy_id| Connector { dpy_id }) };
        for count in [3, 0, 1, 3] {
            d.count = count;
            let mut words = [99u32; 8];
            assert_eq!(unsafe { kms_standalone_query_display(&mut d, words.as_mut_ptr()) }, 0);
            assert_eq!(words[..5], [(1 << count)-1, if status == 0 {5} else {0}, 99, 99, count as u32]);
            assert_eq!(words[5..5+count], [1,2,3][..count]);
        }
        d.status = -5;
        assert_eq!(unsafe { kms_standalone_query_display(&mut d, core::ptr::null_mut()) }, -5);
    }
}
""", "nvkms_boot_displays")


if __name__ == "__main__":
    unittest.main()
