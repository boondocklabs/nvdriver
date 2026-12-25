"""Exercise both PCI error-recovery checks with the native worker harness."""
import unittest
from test_runtime_owner_trace import run_owner


class AerRuntimeStart(unittest.TestCase):
    def test_aer_recovering_blocks_runtime_start_fast_and_locked(self):
        run_owner(True)
