"""Exercise the native UVM module switch and kernel feature mask."""
import unittest
from native_fixture import KERNEL, function, run_rust


class ModuleConfig(unittest.TestCase):
    def test_switches_and_kernel_features(self):
        src = (KERNEL / "nvidia/uvm_device_native.rs").read_text()
        self.assertIn("module_config(UVM_ENABLE_VA_SPACE_MM, UVM_DISABLE_HMM)", src)
        self.assertIn("nv_rs_uvm_set_module_config(bits)", src)
        hmm = ("CONFIG_HMM_MIRROR", "CONFIG_DEVICE_PRIVATE", "nv_rs_migrate_device_range")
        mm = ("CONFIG_MMU_NOTIFIER",)
        for features, bits in [((), 0), (mm, 1), (hmm, 2), (mm + hmm, 3),
                               (hmm[:2], 0), (hmm[1:], 0), (hmm[::2], 0)]:
            with self.subTest(features=features):
                run_rust(function(src, "module_config") + """
fn main() {
    let kernel_features = """ + str(bits) + """;
    for (enable, disable, mask, notice) in [
        (1,false,4,false), (0,false,0,false), (1,true,12,true),
        (0,true,8,true), (2,false,4,false), (-1,true,12,true)
    ] {
        assert_eq!(module_config(enable, disable), (kernel_features | mask, notice));
    }
}
""", cfg=features)


if __name__ == "__main__":
    unittest.main()
