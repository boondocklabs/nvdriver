"""Exercise the native PMU's Xid 48 reporter for every GV100 subpartition."""

import unittest
import re
from pathlib import Path
from _pmu_bringup_harness import compile_and_run

from native_fixture import KERNEL, function, run_rust


PMU = KERNEL.parent / "src/nvidia/kernel/pmu_bringup.rs"

# Redirect only the kernel's log sink. The formatter and caller are production Rust.
FIXTURE = r"""
mod kernel { pub use std::{fmt, print as pr_err}; }
mod nv_rs_core {
    pub mod gpu {
        pub mod hbm_clock {
            pub enum HbmBackoffReason { EccDbe, EccSbe }
        }
    }
}
mod rmapi_node {
    use super::nv_rs_core::gpu::hbm_clock::HbmBackoffReason;
    pub fn signal_hbm_instability(gpu: u32, reason: HbmBackoffReason) {
        assert_eq!(gpu, 0x8100);
        assert!(matches!(reason, HbmBackoffReason::EccDbe));
    }
}
struct LockedGpuRegisters(u32);
struct HbmEccHistory;
fn poll_and_publish_ecc(regs: &mut LockedGpuRegisters, _: &mut HbmEccHistory, seed_only: bool) -> HbmEccPoll {
    assert!(!seed_only);
    HbmEccPoll { sbe: 11, dbe: 7, risen_subps: regs.0, delta_dbe: 3, new_sbe: false }
}
fn main() {
    for mask in (0..32).map(|i| 1u32 << i).chain([u32::MAX, 0]) {
        report_hbm_ecc_backoff(&mut LockedGpuRegisters(mask), &mut HbmEccHistory, 0x8100, 82);
    }
}
"""


class EccDbeXidLine(unittest.TestCase):
    def test_each_place_all_places_and_none(self):
        source = PMU.read_text(encoding="utf-8")
        formatter = source[source.index("struct EccLocations("):source.index("fn ecc_dbe_xid_log(")]
        poll = source[source.index("struct HbmEccPoll {"):source.index("fn report_hbm_ecc_backoff(")]
        program = "\n".join((FIXTURE, formatter, function(source, "ecc_dbe_xid_log"),
                             poll, function(source, "report_hbm_ecc_backoff")))
        out = run_rust(program, cfg=("nv_rs_unified",))
        places = [f"{i // 2}/{i % 2}" for i in range(32)]
        self.assertEqual(out.splitlines(), [
            "NVRM: Xid (GPU:0x00008100): 48, An uncorrectable double bit error (DBE) has been detected on GPU in the "
            f"framebuffer at partition/subpartition {place} (delta=3 total_dbe=7 total_sbe=11 hbm_ndiv=82)"
            for place in (*places, ",".join(places), "unknown")])

    def test_caller_seeds_and_updates_per_subpartition_history(self):
        source = " ".join(PMU.read_text(encoding="utf-8").split())
        self.assertIn("let history = init_hbm_ecc(field!(io, hbm_ecc)); "
                      "poll_and_publish_ecc(io.registers, history, true);", source)
        self.assertIn("ecc.take_dbe_increases(&mut history.dbe)", source)
        self.assertIn("report_hbm_ecc_backoff( regs, hbm_ecc,", source)

    def test_per_partition_backoff(self):
        source = PMU.read_text(encoding="utf-8")
        items = ("struct HbmEccHistory", "struct HbmEccPoll", "fn init_hbm_ecc",
                 "fn report_hbm_ecc_backoff", "fn poll_and_publish_ecc")
        poll = "\n".join(
            re.search(rf"(?m)^{item}[^{{]*\{{[\s\S]*?\n\}}", source).group() for item in items
        )
        start = source[source.index("fn runtime_init_tick_aux("):source.index("struct RuntimeP0State {")]
        seed = "poll_and_publish_ecc(io.registers, history, true)"
        seeds_bracket_raise = (start.index(seed) < start.index("runtime_hbm_startup(")
                               < start.index("seed_power_cap_gov(") < start.rindex(seed))
        fixture = Path(__file__).with_suffix(".rs").read_text(encoding="utf-8")
        fixture = fixture.replace("/* POLL */", poll).replace("/* STARTUP_SEEDS */ false", str(seeds_bracket_raise).lower())
        compile_and_run(fixture, "hbm_ecc_backoff")



if __name__ == "__main__":
    unittest.main()
