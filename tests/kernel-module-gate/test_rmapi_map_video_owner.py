"""A user BAR1 map returns the pin owner from the file that holds its record.

`nv_rs_rmapi_os_map_video` and `nv_rs_rmapi_os_map_video_scatter` attach an mmap record to the device file they
`fget`. The record outlives the unmap and the free of the object, so Rust pins the memory for that file's owner
token. The token must come from the same `fget` as the record (`*owner = context->owner` next to the insert): a
second lookup of the descriptor can name another file after a `dup2`, which keys the pin to the wrong file or to no
file. A context with no owner token is refused before any record is made.
"""

import os
import re
import unittest
from pathlib import Path


ROOT = Path(os.environ.get("NV_RS_TEST_ROOT", Path(__file__).resolve().parents[2])).resolve()
from test_uvm_node_lock_order import rust_functions, without_comments

MMIO = ROOT / "kernel-open/nvidia/rmapi_mmio.rs"


class TestMapVideoOwner(unittest.TestCase):
    def test_map_records_return_the_owner_of_the_held_file(self):
        src = without_comments(MMIO.read_text(encoding="utf-8"))
        functions = dict(rust_functions(src))
        for name in ("nv_rs_rmapi_os_map_video", "nv_rs_rmapi_os_map_video_scatter"):
            with self.subTest(name=name):
                self.assertRegex(src, rf"fn {name}\([^)]*address: \*mut u64,\s*owner: \*mut u64,")
                body = functions[name]
                self.assertEqual(body.count("MappingFile::open("), 1)
                insertion = re.search(r"nv_rs_file_map_insert_io(?:_scatter)?\(file.owner\(\)", body)
                self.assertIsNotNone(insertion)
                self.assertIn("owner.write(file.owner())", body[insertion.end():])
                self.assertNotIn("nv_rs_rmapi_fd_owner", body)

    def test_mapping_file_resolves_once_and_rejects_zero_owner(self):
        src = without_comments(MMIO.read_text(encoding="utf-8"))
        body = dict(rust_functions(src))["open"]
        self.assertEqual(body.count("b::fget("), 1)
        self.assertRegex(body, r"if \(\*context\).owner == 0 \{\s*return Err\(INVALID_STATE\)")


if __name__ == "__main__":
    unittest.main()
