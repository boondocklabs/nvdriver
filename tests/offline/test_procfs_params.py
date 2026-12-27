"""Exercise native procfs callbacks with host printf and mock module options."""
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
GOLD = ROOT / "tests/procfs-params"
BIND_HOST_PATHS = re.compile(r"/run/\.containerenv|/\.dockerenv|/(?:dev|sys|proc)/")


@unittest.skipUnless(shutil.which("rustc"), "requires rustc")
class ProcfsParams(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls._tmp = tempfile.TemporaryDirectory()
        cls.fixture = Path(cls._tmp.name) / "fixture"
        native = ROOT / "kernel-open/nvidia"
        proc = (native / "rmapi_proc_native.rs").read_text()
        owner = (native / "gpu_owner_params.rs").read_text()
        callbacks = proc[proc.index('unsafe extern "C" fn show_params'):proc.index('unsafe extern "C" fn show_registry')]
        callbacks = callbacks.replace("bindings::seq_printf(\n            seq,", "bindings::printf(")
        mode = owner[owner.index("pub(crate) fn initial_mode"):].split("\n}", 1)[0] + "\n}"
        src = cls.fixture.with_suffix(".rs")
        src.write_text((GOLD / "fixture.rs").read_text() + callbacks + mode)
        subprocess.run(["rustc", "--edition=2024", "--cfg", "nv_rs_unified",
                        src, "-o", cls.fixture], check=True, timeout=120)

    @classmethod
    def tearDownClass(cls):
        cls._tmp.cleanup()

    def render(self, mode):
        return subprocess.run([str(self.fixture), mode], check=True,
                              capture_output=True, text=True, timeout=120).stdout

    def golden(self, name):
        return (GOLD / name).read_text()

    def test_driver_version_precedence_and_termination(self):
        from native_fixture import function, run_rust

        source = (ROOT / "kernel-open/nvidia/rmapi_proc_gpu.rs").read_text()
        run_rust("""
mod rmapi_kernel_init {
    pub static mut PROFILE_VERSION: [u8; 32] = [0; 32];
}
mod rmapi_node {
    pub fn copy_active_version(out: &mut [u8; 64]) -> usize {
        out[..6].copy_from_slice(b"621.73");
        6
    }
}
mod proc_gpu {
    use std::ptr;
    #[allow(non_upper_case_globals)]
    pub static mut nv_rs_rmapi_gsp_abi: u32 = 580;
    pub static mut READY: bool = false;
    struct NodeLock;
    impl NodeLock {
        fn uninterruptible() -> Self { Self }
        fn state(&self) -> *mut u8 {
            if unsafe { READY } { ptr::dangling_mut() } else { ptr::null_mut() }
        }
    }
    pub """ + function(source, "active_driver_version") + """
}
fn main() {
    fn check(expected: &str) {
        let version = proc_gpu::active_driver_version();
        assert_eq!(std::ffi::CStr::from_bytes_until_nul(&version).unwrap().to_bytes(),
                   expected.as_bytes());
    }
    check("580.178.04");
    unsafe { proc_gpu::nv_rs_rmapi_gsp_abi = 620 };
    check("620.73.04");
    unsafe { rmapi_kernel_init::PROFILE_VERSION = [b'7'; 32] };
    check(&"7".repeat(32));
    unsafe { proc_gpu::READY = true };
    check("621.73");
}
""", cfg=("nv_rs_unified",))

    def test_params_with_nvdriver_defaults(self):
        self.assertEqual(self.render("default"), self.golden("params-default.golden"))

    def test_params_follow_nvdriver_options(self):
        self.assertEqual(self.render("options"), self.golden("params-options.golden"))

    def test_params_match_stock_except_modify_device_files(self):
        stock = self.golden("params-stock-580.golden").splitlines()
        ours = self.render("stock-options").splitlines()
        self.assertIn("ModifyDeviceFiles: 1", stock)
        self.assertIn("ModifyDeviceFiles: 0", ours)
        keep = lambda lines: [l for l in lines if not l.startswith("ModifyDeviceFiles: ")]
        self.assertEqual(keep(ours), keep(stock))
        # 35 nv_parms DWORDs, then the 7 string parameters
        self.assertEqual(len(ours), 42)

    def test_params_follow_the_driver_profile(self):
        keep = lambda lines: [l for l in lines if not l.startswith("ModifyDeviceFiles: ")]
        for profile, gold, dwords in (("615", "params-stock-615.golden", 39), ("620", "params-stock-620.golden", 40),
                                      ("621", "params-stock-620.golden", 40)):
            with self.subTest(profile=profile):
                stock = self.golden(gold).splitlines()
                ours = self.render(f"stock-options-{profile}").splitlines()
                self.assertIn("ModifyDeviceFiles: 1", stock)
                self.assertIn("ModifyDeviceFiles: 0", ours)
                self.assertEqual(keep(ours), keep(stock))
                # the nv_parms DWORDs, then 8 string parameters (RegistryBinaryFilePerDevice is new in 615)
                self.assertEqual(len(ours), dwords + 8)

    def test_readmes(self):
        self.assertEqual(self.render("warnings-readme"), self.golden("warnings-README.golden"))
        self.assertEqual(self.render("patches-readme"), self.golden("patches-README.golden"))

    def test_device_file_params_and_initial_devnode_mode(self):
        out = self.render("device-file-options").splitlines()
        self.assertIn("DeviceFileUID: 1000", out)
        self.assertIn("DeviceFileGID: 44", out)
        # 07660 masked to rw bits (0660 = 432 decimal)
        self.assertIn("DeviceFileMode: 432", out)

        zero_out = self.render("device-file-zero").splitlines()
        self.assertIn("DeviceFileUID: 0", zero_out)
        self.assertIn("DeviceFileGID: 0", zero_out)
        self.assertIn("DeviceFileMode: 0", zero_out)

        cases = [
            ("0666", "0", "0", "0666"),
            ("0", "0", "0", "0600"),
            ("0111", "0", "0", "0600"),
            ("0400", "0", "0", "0400"),
            ("0600", "0", "0", "0600"),
            ("0660", "0", "0", "0660"),
            ("07777", "0", "0", "0666"),
            ("0666", "0", "44", "0600"),
            ("0666", "1000", "0", "0600"),
            ("0660", "1000", "44", "0600"),
        ]
        for cfg, uid, gid, expected in cases:
            got = subprocess.run(
                [str(self.fixture), "devnode-mode", cfg, uid, gid],
                check=True,
                capture_output=True,
                text=True,
                timeout=120,
            ).stdout.strip()
            self.assertEqual(got, expected, f"mode={cfg} uid={uid} gid={gid}")

        native = ROOT / "kernel-open"
        for path in ("nvidia/rmapi_kernel_init.rs", "nvidia/rmapi_pci_node.rs",
                     "nvidia/uvm_device_native.rs", "nvidia/modeset_exports.rs"):
            self.assertIn("params::initial_mode()", (native / path).read_text())
        self.assertIn("PRIMARY.mode = nv_rs_device_file_initial_mode()",
                      (native / "nvidia-modeset/nvkms_device_native.rs").read_text())
