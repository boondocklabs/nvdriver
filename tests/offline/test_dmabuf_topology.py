"""Peer DMA topology checks apply only to the default warning policy."""
import unittest
from native_fixture import KERNEL, function, run_rust


class Topology(unittest.TestCase):
    def test_override(self):
        src = (KERNEL / "nvidia/dmabuf_vram_native.rs").read_text()
        run_rust(function(src, "topology_allowed") + """
fn main() {
    for mode in [0, 3, u32::MAX] {
        let mut checks = 0;
        assert!(topology_allowed(mode, || checks += 1));
        assert_eq!(checks, 1);
    }
    assert!(topology_allowed(1, || panic!("forced allow")));
    assert!(!topology_allowed(2, || panic!("forced refusal")));
}
""")
