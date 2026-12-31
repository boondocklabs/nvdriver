"""Compile native DMA-BUF, GPUDirect and FD lifetime code against CPU-only Linux mocks."""
from pathlib import Path
import unittest

from native_fixture import KERNEL, function, run_rust_case


def section(text, start, end):
    begin = text.index(start)
    return text[begin:text.index(end, begin)]


class DmabufP2pHostTests(unittest.TestCase):
    def test_aer_disconnect_does_not_reuse_prior_cutoff(self):
        gate = (KERNEL / "nvidia/dmabuf_gate.rs").read_text()
        run_rust_case("#![allow(dead_code)]\nmod gate {\n" + gate + r"""
}
fn main() {
    use gate::*;
    let mut gate = Gate::EMPTY;
    gate.disconnect(20);
    gate.disconnect(10);
    assert!(gate.unavailable(20, false));
    gate.restore(BLOCK_AER_DISCONNECT);
    gate.disconnect(10);
    assert!(gate.unavailable(10, false));
    assert!(!gate.unavailable(11, false));
}
""", "dmabuf_disconnect_cutoff")

    def test_dmabuf_p2p_export_map_mmap_revoke_and_p2p(self):
        driver = KERNEL / "nvidia"
        p2p = (driver / "p2p_native.rs").read_text()
        dma = (driver / "dmabuf_native.rs").read_text()
        vram = (driver / "dmabuf_vram_native.rs").read_text()
        abi = (driver / "dmabuf_vram_abi.rs").read_text()
        rm = (driver / "rmapi_dmabuf.rs").read_text()
        uvm = (driver / "uvm_device_native.rs").read_text()
        fixture = Path(__file__).with_suffix(".rs").read_text()
        # Only replace kernel API types and callback tables. Exercise the
        # original Rust bodies, including the unified build's BAR1 policy.
        fixture = fixture.replace("// PAGE_TABLE", section(p2p, "const P2P_PAGE_SIZE:", "macro_rules!"))
        fixture = fixture.replace("// RAW_EXPORT", section(dma, "fn err_ptr<", 'unsafe extern "C" fn attach(')
                                  + section(dma, 'pub unsafe extern "C" fn nv_rs_dmabuf_export_bar1(', "macro_rules!"))
        fixture = fixture.replace("// PENDING", section(rm, "pub(crate) struct Pending", 'unsafe extern "C" {'))
        fixture = fixture.replace("// UVM_EXPORT", section(uvm, "#[repr(C)]\nstruct VramRequest", '\n}')
                                  + "\n}\n" + function(uvm, "export_vram"))
        fixture = fixture.replace("// ABI", abi[abi.index("pub(crate) const MAX_OBJECTS:"):])
        suspend = (driver / "dmabuf_suspend.rs").read_text()
        gate = (driver / "dmabuf_gate.rs").read_text()
        suspend = suspend.replace('#[path = "dmabuf_gate.rs"]\nmod gate;', "mod gate {\n" + gate + "\n}")
        fixture = fixture.replace("// SUSPEND", "mod suspend {\n" + suspend + "\n}")
        fixture = fixture.replace("// VRAM", "\n".join((
            section(vram, "const EINVAL:", "#[cfg(not(nv_rs_unified))]"),
            section(vram, "#[derive(Clone, Copy)]\nstruct Gem {", "kernel::sync::global_lock!"),
            section(vram, "fn flush_unpins()", "struct VmaOps("),
            section(vram, 'unsafe extern "C" fn mmap(', "static OPS:"),
            vram[vram.index("fn remove_in_progress("):],
        )))
        run_rust_case(fixture.replace("#[no_mangle]", "#[unsafe(no_mangle)]"),
                      "dmabuf_p2p_export_map_mmap_revoke", cfg=("nv_rs_unified",))


if __name__ == "__main__":
    unittest.main()
