# SPDX-License-Identifier: MIT
from pathlib import Path
import unittest

from native_fixture import KERNEL, run_rust


class UvmMappingTests(unittest.TestCase):
    def test_fork_split_rollback_move_protection_and_semaphore(self):
        src = KERNEL / "nvidia"
        page = (src / "uvm_page_native.rs").read_text()
        protection = page[page.index("struct Protection("):page.index("/// Every published page")]
        fixture = Path(__file__).with_suffix(".rs").read_text()
        run_rust(fixture.replace("VMA_SOURCE", str(src / "uvm_vma.rs"))
                 .replace("// PROTECTION", protection))
