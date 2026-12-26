"""Exercise native UVM registration against mock kernel bindings."""
from pathlib import Path
import re
import subprocess
import tempfile
import unittest

SOURCE = Path(__file__).resolve().parents[2] / "kernel-open/nvidia/uvm_device_native.rs"

FIXTURE = r"""
use std::ptr;
struct Kobj { parent: *mut Kobj }
struct Mkobj { kobj: Kobj }
struct Module { mkobj: Mkobj }
static mut DEVICE: u8 = 0;
static mut SYSFS_NVIDIA_UVM_LINKED: bool = false;
fn arg(i: usize) -> i32 { std::env::args().nth(i).unwrap().parse().unwrap() }
fn nv_rs_rmapi_owns_standard_nodes() -> bool { arg(1) != 0 }
mod workers { pub fn stop_backing_reclaim() {} }
mod procfs {
    pub static mut WATCHING: bool = false;
    pub unsafe fn init() { unsafe { WATCHING = true; } }
    pub unsafe fn shutdown() { unsafe { assert!(WATCHING); WATCHING = false; } }
}
mod bindings {
    use super::*;
    #[allow(non_upper_case_globals)]
    pub static mut __this_module: Module = Module { mkobj: Mkobj { kobj: Kobj { parent: ptr::null_mut() } } };
    pub static mut CALLS: i32 = 0;
    pub fn misc_register(_: *mut u8) -> i32 {
        assert!(unsafe { procfs::WATCHING });
        arg(4)
    }
    pub unsafe fn sysfs_create_link_nowarn(_: *mut Kobj, _: *mut Kobj, name: *const i8) -> i32 {
        unsafe {
            assert_eq!(std::ffi::CStr::from_ptr(name), c"nvidia_uvm");
            CALLS += 1;
        }
        arg(3)
    }
}
fn main() {
    unsafe {
        let mut parent = Kobj { parent: ptr::null_mut() };
        bindings::__this_module.mkobj.kobj.parent = &raw mut parent;
        if arg(2) != 0 { UVM_SYSFS_COMPAT = false; }
        let status = init();
        assert_eq!(procfs::WATCHING as u8, (status == 0) as u8);
        println!("rc={} linked={} calls={} param={}", status, SYSFS_NVIDIA_UVM_LINKED as u8,
                 bindings::CALLS as i32, UVM_SYSFS_COMPAT as u8);
    }
}
fn init() -> i32 {
    unsafe {
"""

class UvmSysfsCompatDefault(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.source = SOURCE.read_text()
        cls.tmp = tempfile.TemporaryDirectory()
        cls.dir = Path(cls.tmp.name)
        src = cls.dir / "fixture.rs"
        start = cls.source.index("procfs::init();")
        end = cls.source.index("\n}", start)
        default = next(line for line in cls.source.splitlines() if line.startswith("static mut UVM_SYSFS_COMPAT:"))
        src.write_text(default + "\n" + FIXTURE + cls.source[start:end] + "\n}")
        cls.binary = cls.dir / "fixture"
        subprocess.run(["rustc", "--edition=2024", "--cfg", "nv_rs_unified",
                        "--cfg", "CONFIG_PROC_FS", src, "-o", cls.binary], check=True)

    @classmethod
    def tearDownClass(cls):
        cls.tmp.cleanup()

    def run_init(self, owns, disable=False, link_result=0, misc_result=0):
        proc = subprocess.run([str(self.binary), str(int(owns)), str(int(disable)),
                               str(link_result), str(misc_result)],
                              check=True, capture_output=True, text=True)
        fields = dict(item.split("=") for item in proc.stdout.split())
        return {key: int(value, 0) for key, value in fields.items()}

    def test_default_links_nvidia_uvm_when_nvdriver_owns_major_195(self):
        state = self.run_init(owns=1)
        self.assertEqual(state, {"rc": 0, "linked": 1, "calls": 1, "param": 1})

    def test_explicit_disable_keeps_link_off(self):
        state = self.run_init(owns=1, disable=True)
        self.assertEqual(state, {"rc": 0, "linked": 0, "calls": 0, "param": 0})

    def test_link_stays_off_when_stock_owns_major_195(self):
        state = self.run_init(owns=0)
        self.assertEqual(state, {"rc": 0, "linked": 0, "calls": 0, "param": 1})

    def test_failed_link_leaves_state_unlinked(self):
        state = self.run_init(owns=1, link_result=-17)
        self.assertEqual(state, {"rc": 0, "linked": 0, "calls": 1, "param": 1})

    def test_misc_register_failure_skips_link(self):
        state = self.run_init(owns=1, misc_result=-16)
        self.assertEqual(state, {"rc": -16, "linked": 0, "calls": 0, "param": 1})

    def test_param_description_documents_default_enabled(self):
        match = re.search(r'parm=uvm_sysfs_compat:([^"]+)', self.source)
        self.assertIsNotNone(match)
        self.assertIn("default 1", match.group(1))
        self.assertRegex(self.source, r"(?s)UVM_SYSFS_COMPAT_PARAM:.*?perm:\s*0o444")
