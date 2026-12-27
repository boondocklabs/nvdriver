"""Exercise native UVM registration against mock kernel bindings."""
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
SOURCE = ROOT / "kernel-open/nvidia/uvm_device_native.rs"

FIXTURE = r"""
extern crate self as kernel;
#[macro_export]
macro_rules! pr_warn { ($($args:tt)*) => { let _ = format_args!($($args)*); } }
use std::{ptr, mem::MaybeUninit};
mod gpu_owner_native {
    pub mod params { pub fn initial_mode() -> u16 { 0o600 } }
}
mod rmapi_ioctl_native {
    pub unsafe fn devnode_class() -> *mut () {
        if super::arg(5) == 1 { std::ptr::null_mut() } else { std::ptr::dangling_mut() }
    }
}
struct Kobj { parent: *mut Kobj }
struct Mkobj { kobj: Kobj }
struct Module { mkobj: Mkobj }
struct Device { mode: u16 }
static mut DEVICE: Device = Device { mode: 0 };
static mut FOPS: u8 = 0;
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
    pub static mut MISC: i32 = 0;
    pub static mut PUBLISHED: bool = false;
    pub static mut REGION: bool = false;
    pub static mut ADDED: bool = false;
    pub static mut MISC_GONE: bool = false;
    pub static mut LINK_GONE: bool = false;
    pub const ENOMEM: u32 = 12;
    #[allow(non_camel_case_types)]
    pub type dev_t = u32;
    #[allow(non_camel_case_types)]
    pub struct cdev { pub owner: *mut Module }
    pub fn misc_register(_: *mut Device) -> i32 {
        unsafe {
            assert!(procfs::WATCHING && !REGION && !ADDED && !PUBLISHED);
            MISC += 1;
        }
        arg(4)
    }
    pub unsafe fn misc_deregister(p: *mut Device) {
        unsafe {
            assert!(MISC == 1 && !MISC_GONE && !PUBLISHED);
            assert_eq!(p, &raw mut DEVICE);
            MISC_GONE = true;
        }
    }
    pub unsafe fn alloc_chrdev_region(n: &mut u32, first: u32, count: u32, name: *const i8) -> i32 {
        unsafe {
            assert!(procfs::WATCHING && !REGION);
            assert_eq!(std::ffi::CStr::from_ptr(name), c"nvidia-uvm");
            assert_eq!((first, count), (0, 2));
            if arg(5) == 2 { return -16; }
            *n = 510 << 20;
            REGION = true;
            0
        }
    }
    pub unsafe fn unregister_chrdev_region(n: u32, count: u32) {
        unsafe {
            assert_eq!((n, count), (510 << 20, 2));
            assert!(REGION && !ADDED && !PUBLISHED);
            REGION = false;
        }
    }
    pub unsafe fn cdev_init(p: *mut cdev, ops: *const u8) {
        assert_eq!(ops, &raw const FOPS);
        assert_eq!(p, &raw mut UVM_CDEV);
        assert!(unsafe { REGION });
    }
    pub unsafe fn cdev_add(p: *mut cdev, n: u32, count: u32) -> i32 {
        unsafe {
            assert_eq!((*p).owner, &raw mut __this_module);
            assert_eq!((n, count), (510 << 20, 1));
            assert!(REGION && !ADDED);
            if arg(5) == 3 { return -16; }
            ADDED = true;
            0
        }
    }
    pub unsafe fn cdev_del(p: *mut cdev) {
        unsafe {
            assert_eq!(p, &raw mut UVM_CDEV);
            assert!(!PUBLISHED && ADDED);
            ADDED = false;
        }
    }
    pub unsafe fn device_create(class: *mut (), _: *mut (), n: u32, _: *mut (), name: *const i8) -> *mut () {
        unsafe {
            assert!(ADDED && !class.is_null());
            assert_eq!(n, 510 << 20);
            assert_eq!(std::ffi::CStr::from_ptr(name), c"nvidia-rs-uvm");
            if arg(5) == 4 { return (-12isize) as *mut (); }
            PUBLISHED = true;
            ptr::dangling_mut()
        }
    }
    pub unsafe fn device_destroy(class: *mut (), n: u32) {
        unsafe {
            assert!(PUBLISHED && !class.is_null());
            assert_eq!(n, 510 << 20);
            PUBLISHED = false;
        }
    }
    pub unsafe fn sysfs_remove_link(_: *mut Kobj, name: *const i8) {
        unsafe {
            assert_eq!(std::ffi::CStr::from_ptr(name), c"nvidia_uvm");
            assert!(!LINK_GONE && CALLS == 1);
            LINK_GONE = true;
        }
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
        println!("rc={} linked={} calls={} param={} mode={} chardev={} misc={}", status, SYSFS_NVIDIA_UVM_LINKED as u8,
                 bindings::CALLS as i32, UVM_SYSFS_COMPAT as u8, DEVICE.mode as u16,
                 bindings::PUBLISHED as u8, bindings::MISC as i32);
        if status == 0 {
            let linked = SYSFS_NVIDIA_UVM_LINKED;
            unregister();
            assert!(bindings::LINK_GONE == linked && !SYSFS_NVIDIA_UVM_LINKED);
            assert!(bindings::MISC_GONE == (bindings::MISC == 1));
        }
        assert!(!bindings::ADDED && !bindings::PUBLISHED && !bindings::REGION);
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
        start = cls.source.index("{ DEVICE.mode =")
        cdev = cls.source[cls.source.index("// Reserve stock's UVM"):cls.source.index("fn module_config(")]
        stop = cls.source.index("unsafe fn unregister()")
        unregister = cls.source[stop:cls.source.index("\n}", stop) + 2]
        end = cls.source.index("\n}", start)
        default = next(line for line in cls.source.splitlines() if line.startswith("static mut UVM_SYSFS_COMPAT:"))
        src.write_text(default + "\n" + FIXTURE + cls.source[start:end] + "\n}\n" + cdev + unregister)
        cls.binary = cls.dir / "fixture"
        subprocess.run(["rustc", "--edition=2024", "--cfg", "nv_rs_unified",
                        "--cfg", "CONFIG_PROC_FS", src, "-o", cls.binary], check=True)

    @classmethod
    def tearDownClass(cls):
        cls.tmp.cleanup()

    def run_init(self, owns, disable=False, link_result=0, misc_result=0, fail_step=0):
        proc = subprocess.run([str(self.binary), str(int(owns)), str(int(disable)),
                               str(link_result), str(misc_result), str(fail_step)],
                              check=True, capture_output=True, text=True)
        fields = dict(item.split("=") for item in proc.stdout.split())
        return {key: int(value, 0) for key, value in fields.items()}

    def test_default_links_nvidia_uvm_when_nvdriver_owns_major_195(self):
        state = self.run_init(owns=1)
        self.assertEqual(state, {"rc": 0, "linked": 1, "calls": 1, "param": 1, "mode": 0o600, "chardev": 1, "misc": 0})

    def test_explicit_disable_keeps_link_off(self):
        state = self.run_init(owns=1, disable=True)
        self.assertEqual(state, {"rc": 0, "linked": 0, "calls": 0, "param": 0, "mode": 0o600, "chardev": 0, "misc": 1})

    def test_link_stays_off_when_stock_owns_major_195(self):
        state = self.run_init(owns=0)
        self.assertEqual(state, {"rc": 0, "linked": 0, "calls": 0, "param": 1, "mode": 0o600, "chardev": 0, "misc": 1})

    def test_failed_link_leaves_state_unlinked(self):
        state = self.run_init(owns=1, link_result=-17)
        self.assertEqual(state, {"rc": 0, "linked": 0, "calls": 1, "param": 1, "mode": 0o600, "chardev": 1, "misc": 0})

    def test_failed_character_device_falls_back_to_the_misc_device(self):
        for fail_step, step in enumerate(("class", "region", "cdev", "device"), 1):
            with self.subTest(step=step):
                state = self.run_init(owns=1, fail_step=fail_step)
                self.assertEqual(state, {"rc": 0, "linked": 1, "calls": 1, "param": 1, "mode": 0o600,
                                         "chardev": 0, "misc": 1})
                state = self.run_init(owns=1, fail_step=fail_step, misc_result=-16)
                self.assertEqual(state, {"rc": -16, "linked": 0, "calls": 0, "param": 1, "mode": 0o600,
                                         "chardev": 0, "misc": 1})

    def test_scripts_know_the_node_in_both_subsystems(self):
        for name in ("tools/install_desktop_boot.sh", "packaging/arch/62-nvdriver-dev.rules"):
            rules = re.findall(r'(?m)^SUBSYSTEM=="([^"]*)", KERNEL=="([^"]*)"', (ROOT / name).read_text())
            subsystems = {sub for subs, kernel in rules if "nvidia-rs-uvm" in kernel.split("|") for sub in subs.split("|")}
            self.assertEqual(subsystems, {"misc", "nvidia-rs-compat"}, name)
        for sub in ("misc", "nvidia-rs-compat"):
            self.assertIn(f"/sys/class/{sub}/nvidia-rs-uvm", (ROOT / "tools/dev_mode.sh").read_text())
            self.assertRegex((ROOT / "tools/ioctl_capture/capture_stock.sh").read_text(),
                             rf"udevadm trigger --action=add .*--subsystem-match={sub}\b")
            trigger = (ROOT / "tools/install_desktop_boot.sh").read_text().split(f"--subsystem-match={sub} ", 1)[1]
            self.assertIn("--sysname-match='nvidia-rs-uvm'", trigger.split("|| true", 1)[0])

    def test_dev_mode_status_reports_an_older_installed_rule(self):
        rule = self.dir / "installed.rules"
        script = self.dir / "tools/dev_mode.sh"
        script.parent.mkdir()
        script.write_text((ROOT / "tools/dev_mode.sh").read_text().replace(
            "RULE=/etc/udev/rules.d/62-nvdriver-dev.rules", f"RULE={rule}"))
        source = "packaging/arch/62-nvdriver-dev.rules"
        (self.dir / source).parent.mkdir(parents=True)
        current = (ROOT / source).read_text()
        (self.dir / source).write_text(current)
        # tools/dev_health.sh takes ": on" for a rule that covers every node.
        for installed, on in ((None, False), (current, True), (current.replace("|nvidia-rs-compat", ""), False)):
            if installed is not None:
                rule.write_text(installed)
            out = subprocess.run(["sh", str(script), "status"], check=True, capture_output=True, text=True).stdout
            self.assertEqual(": on" in out, on, out)

    def test_namespace_launcher_takes_the_node_for_ours(self):
        subprocess.run([sys.executable, str(ROOT / "tools/rmapi_namespace_launcher.py"), "--self-check"],
                       check=True, capture_output=True, text=True)

    def test_param_description_documents_default_enabled(self):
        match = re.search(r'parm=uvm_sysfs_compat:([^"]+)', self.source)
        self.assertIsNotNone(match)
        self.assertIn("default 1", match.group(1))
        self.assertRegex(self.source, r"(?s)UVM_SYSFS_COMPAT_PARAM:.*?perm:\s*0o444")
