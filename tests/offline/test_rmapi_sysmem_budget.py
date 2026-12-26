"""Check the native RMAPI memory ceilings and per-GPU floor (stock divergence SD-162)."""

import unittest

from native_fixture import KERNEL, function, run_rust_case


class SysmemBudget(unittest.TestCase):
    def test_driver_pages_may_take_the_combined_ceiling(self):
        source = (KERNEL / "nvidia/rmapi_globals.rs").read_text()
        funcs = "\n".join(function(source, name) for name in (
            "nv_rs_rmapi_total_max_pages", "nv_rs_rmapi_memory_max_pages",
        ))
        run_rust_case(FIXTURE + funcs, "rmapi_sysmem_budget")


FIXTURE = r"""
use std::cell::Cell;
mod b { pub const PAGE_SHIFT: u32 = 12; }
const MAX_GPUS: usize = 32;
const GIB: u64 = 1 << (30 - b::PAGE_SHIFT);
thread_local! {
    static RAM: Cell<u64> = const { Cell::new(32_082_172 / 4) };
    static RUNTIME: Cell<bool> = const { Cell::new(true) };
    static LIVE: Cell<usize> = const { Cell::new(1) };
}
struct Node { live: bool }
unsafe fn gpu_node(index: usize) -> *const Node {
    if index < LIVE.get() { &Node { live: true } } else { &Node { live: false } }
}
fn ram_pages() -> u64 { RAM.get() }
unsafe fn nv_rs_runtime_engines() -> bool { RUNTIME.get() }

fn main() {
    // An 18 GiB host-visible allocation on a 32 GiB laptop. Include its DMA
    // address and scatterlist metadata plus 1 GiB already used by the driver.
    let ceiling = ram_pages() - ram_pages() / 8;
    assert_eq!(nv_rs_rmapi_total_max_pages(), ceiling);
    assert_eq!(nv_rs_rmapi_memory_max_pages(), ceiling);
    let pages = 18 * GIB;
    let needed = pages + pages / 512 + pages / 128 + 2 + GIB;
    assert!(needed <= ceiling && 28 * GIB > ceiling);

    RUNTIME.set(false);
    for (live, budget) in [(1, GIB / 4), (2, GIB / 2), (0, GIB / 4)] {
        LIVE.set(live);
        assert_eq!(nv_rs_rmapi_memory_max_pages(), budget);
    }

    // The per-GPU floor may exceed the independently enforced combined cap.
    RUNTIME.set(true);
    RAM.set(2 * GIB);
    LIVE.set(8);
    assert_eq!(nv_rs_rmapi_memory_max_pages(), 2 * GIB);
    assert_eq!(nv_rs_rmapi_total_max_pages(), 2 * GIB - 2 * GIB / 8);
}
"""


if __name__ == "__main__":
    unittest.main()
