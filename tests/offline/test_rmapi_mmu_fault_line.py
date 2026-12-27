"""Compile the native deferred Xid formatter and verify its public log records."""

import unittest
from native_fixture import KERNEL, function, run_rust_case


TEXT = (
    "MMU Fault: ENGINE GRAPHICS GPC0 GPCCLIENT_T1_0 faulted @ 0xde_adbe0000. "
    "Fault is of type FAULT_PDE ACCESS_TYPE_WRITE"
)
TAIL = "notified=1 gr_st=0xa ctx=0xb eng=0xc)"


class MmuFaultLine(unittest.TestCase):
    def test_lines_of_the_deferred_worker(self):
        source = (KERNEL / "nvidia/rmapi_pgraph_rc.rs").read_text()
        fault = source[source.index("pub(crate) struct Fault {"):source.index("impl Fault {")]
        line = source[source.index("struct FaultLine"):source.index("fn log_fault(")]
        self.assertIn("mmu_fault_text(gpu, va, fault.warp_esr, &mut mmu)", source)
        self.assertIn("let va = fault.detail_word();", source)
        program = (
            "#[derive(Clone, Copy)]\n" + fault
            + "impl Fault { " + function(source, "detail_word", "    ") + "}\n"
            + line + FIXTURE.replace("MMU_TEXT", TEXT)
        )
        prefix = "NVRM: Xid (PCI:0000:0a:00.0): "
        self.assertEqual(run_rust_case(program, "mmu_fault_line").splitlines(), [
            prefix + f"31, Channel 00000008, TSG 3, {TEXT} (info=0x10100 inst=0x12345000 {TAIL}",
            prefix + f"13, Channel 00000008, TSG 3, ExDetail 0xdeadbe0000 warp_esr=0x10100 (inst=0x12345000 {TAIL}",
            prefix + "32, Channel 00000008, TSG 3, PBDMA error pbdma_mask=0x10100 "
            + f"intr0=0xde intr1=0xadbe0000 (inst=0x12345000 {TAIL}",
        ])


FIXTURE = r"""
mod kernel { pub use core::fmt; }
mod rmapi_node {
    pub struct FaultRecovery {
        pub channel: u32, pub tsg: u32, pub diag: [u32; 3], pub notified: u32,
    }
}
fn main() {
    let recovery = rmapi_node::FaultRecovery {
        channel: 8, tsg: 3, diag: [10,11,12], notified: 1,
    };
    for xid in [31, 13, 32] {
        let fault = Fault {
            generation: 7, restarts: 5, instance: 0x12345000, xid, mask: 0xde,
            detail: 0xadbe0000, warp_esr: 0x10100,
        };
        assert_eq!(fault.detail_word(), 0xdeadbe0000);
        assert_eq!((fault.generation, fault.restarts), (7, 5));
        println!("{}", FaultLine { gpu: 0xa00, fault, result: &recovery, mmu: "MMU_TEXT" });
    }
}
"""

if __name__ == "__main__":
    unittest.main()
