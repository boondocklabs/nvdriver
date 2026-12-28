"""Run native interval callbacks and the GPU teardown walk with scripted PTE and TLB failures."""

from pathlib import Path
import unittest
from native_fixture import KERNEL, function, run_rust_case


class HmmEndInvalidate(unittest.TestCase):
    def test_retry_deadline_batching_and_partial_clears(self):
        hmm = (KERNEL / "nvidia/uvm_hmm.rs").read_text()
        root = KERNEL.parent / "src/nvidia"
        node = (root / "kernel/uvm_node.rs").read_text()
        fixture = Path(__file__).with_suffix(".rs").read_text()
        start = hmm.index("fn end_gpu<'a>")
        stop = hmm.index("\n    }", start)
        run_rust_case(
            fixture.replace("MIGRATION_SOURCE", str(root / "src/uvm/hmm_migration.rs"))
            .replace("// INVALIDATE", "unsafe " + function(hmm, "invalidate", "    "))
            .replace("// EPOCH", function(hmm, "migration_epoch", "    "))
            .replace("// CHECK", function(hmm, "migration_invalidated", "    "))
            .replace("// BATCH", "pub(crate) " + hmm[start:stop + 6])
            .replace("// WALK", "unsafe " + function(node, "unmap_hmm_gpu")),
            "uvm_hmm_end_invalidate",
        )


if __name__ == "__main__":
    unittest.main()
