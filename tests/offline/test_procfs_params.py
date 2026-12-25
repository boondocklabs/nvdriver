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
                        src, "-o", cls.fixture], check=True)

    @classmethod
    def tearDownClass(cls):
        cls._tmp.cleanup()

    def render(self, mode):
        return subprocess.run([str(self.fixture), mode], check=True,
                              capture_output=True, text=True).stdout

    def golden(self, name):
        return (GOLD / name).read_text()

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
            ).stdout.strip()
            self.assertEqual(got, expected, f"mode={cfg} uid={uid} gid={gid}")

        native = ROOT / "kernel-open"
        for path in ("nvidia/rmapi_kernel_init.rs", "nvidia/rmapi_pci_node.rs",
                     "nvidia/uvm_device_native.rs", "nvidia/modeset_exports.rs"):
            self.assertIn("params::initial_mode()", (native / path).read_text())
        self.assertIn("PRIMARY.mode = nv_rs_device_file_initial_mode()",
                      (native / "nvidia-modeset/nvkms_device_native.rs").read_text())
