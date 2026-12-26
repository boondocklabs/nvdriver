"""Exercise the native UVM module switch and kernel feature mask."""
import unittest
from native_fixture import KERNEL, function, run_rust


class ModuleConfig(unittest.TestCase):
    def test_switches_and_kernel_features(self):
        src = (KERNEL / "nvidia/uvm_device_native.rs").read_text()
        self.assertIn("module_config(UVM_ENABLE_VA_SPACE_MM, UVM_DISABLE_HMM)", src)
        self.assertIn("crate::uvm_node::set_module_config(bits)", src)
        self.assertNotIn("uvm_disable_hmm accepted", src)
        hmm = ("CONFIG_HMM_MIRROR", "CONFIG_DEVICE_PRIVATE", "CONFIG_MIGRATION",
               "nv_rs_migrate_device_range")
        mm = ("CONFIG_MMU_NOTIFIER",)
        cases = [((), 4096, 0), (mm, 4096, 1), (hmm, 4096, 2), (mm + hmm, 4096, 3),
                 (hmm, 65536, 0), (mm + hmm, 65536, 1)]
        for missing in hmm:
            cases.append((mm + tuple(f for f in hmm if f != missing), 4096, 1))
        for features, page_size, bits in cases:
            with self.subTest(features=features, page_size=page_size):
                page = "mod kernel { pub mod page { pub const PAGE_SIZE: usize = %d; } }\n" % page_size
                run_rust(page + function(src, "module_config") + """
fn main() {
    let kernel_features = """ + str(bits) + """;
    for (enable, disable, mask) in [
        (1,false,4), (0,false,0), (1,true,12),
        (0,true,8), (2,false,4), (-1,true,12)
    ] {
        assert_eq!(module_config(enable, disable), kernel_features | mask);
    }
}
""", cfg=features)


if __name__ == "__main__":
    unittest.main()
