#!/usr/bin/env python3
"""Exercise the native bridge allocator and compare the Rust export set with the standalone link."""
from __future__ import annotations

from pathlib import Path
import re
import sys
import unittest
from unittest.mock import patch

REPO_ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(REPO_ROOT / "tools"))
from build_parity_ledger import strip_rust_comments  # noqa: E402
from native_fixture import function, run_rust  # noqa: E402

UVM_EXPORTS = REPO_ROOT / "kernel-open/nvidia/uvm_exports.rs"
UVM_FFI_RS = REPO_ROOT / "src/nvidia/kernel/uvm_interface_ffi.rs"
NVIDIA_MAKEFILE = REPO_ROOT / "src/nvidia/Makefile"


def uvm_keep_symbols(makefile: str) -> set[str]:
    # Collapse recipe continuations and ignore both full-line and shell comments.
    recipes = "\n".join(line.partition("#")[0] for line in
                        makefile.replace("\\\n", " ").splitlines() if line.startswith("\t"))
    keep_lists = re.findall(r"\$\(foreach name,([^,]+),\s*-u nv_rs_\$\(name\)\)", recipes)
    return {f"nv_rs_{name}" for keep in keep_lists for name in keep.split()
            if name.startswith("uvm_iface_")}


class UvmIfaceExportsTests(unittest.TestCase):
    def test_commented_definition_or_export_breaks_parity(self):
        read_text = Path.read_text
        mutations = (
            (UVM_EXPORTS, "export_uvm_symbol!(nv_rs_uvm_iface_register_gpu);", "// {}"),
            (UVM_FFI_RS, 'pub unsafe extern "C" fn nv_rs_uvm_iface_register_gpu(', "/* /* nested */ {} */"),
        )
        for path, target, comment in mutations:
            with self.subTest(target=target):
                original = read_text(path, encoding="utf-8")
                line = next(line for line in original.splitlines() if line.startswith(target))
                mutated = original.replace(line, comment.format(line), 1)

                def read_mutated(file, *args, _mutated=mutated, _path=path, **kwargs):
                    return _mutated if file == _path else read_text(file, *args, **kwargs)

                with patch.object(Path, "read_text", read_mutated), self.assertRaisesRegex(AssertionError, "diverged"):
                    self.test_uvm_iface_symbol_parity()

    def test_only_active_linker_keep_entries_count(self):
        sample = (
            "# $(foreach name,uvm_iface_commented,-u nv_rs_$(name))\n"
            "OTHER := uvm_iface_unrelated\n"
            "\t$(LD) $(foreach name,uvm_iface_one \\\n"
            "\tuvm_iface_two,-u nv_rs_$(name)) # uvm_iface_inline_comment\n"
        )
        self.assertEqual(uvm_keep_symbols(sample), {"nv_rs_uvm_iface_one", "nv_rs_uvm_iface_two"})

    def test_uvm_iface_symbol_parity(self) -> None:
        exports = strip_rust_comments(UVM_EXPORTS.read_text(encoding="utf-8"), block_comment_gap=" ")
        rust_src = strip_rust_comments(UVM_FFI_RS.read_text(encoding="utf-8"), block_comment_gap=" ")
        mk_src = NVIDIA_MAKEFILE.read_text(encoding="utf-8")

        symbols = set(re.findall(r"export_uvm_symbol!\(\s*(nv_rs_uvm_iface_\w+)\s*\)", exports))
        rust_fns = set(
            re.findall(
                r'pub\s+(?:unsafe\s+)?extern\s+"C"\s+fn\s+(nv_rs_uvm_iface_\w+)\s*\(',
                rust_src,
            )
        )
        mk_u = uvm_keep_symbols(mk_src)

        self.assertGreaterEqual(len(symbols), 76)
        self.assertEqual(symbols, rust_fns, "uvm_exports.rs and uvm_interface_ffi.rs diverged")
        self.assertEqual(symbols, mk_u, "uvm_exports.rs and src/nvidia/Makefile -u list diverged")

    def test_free_pages_exact(self):
        body = function(UVM_FFI_RS.read_text(), "free_bridge_pages")
        run_rust(body + r'''
mod kernel {
    pub mod bindings {
        pub static CALLS: std::sync::Mutex<Vec<(usize, usize)>> = std::sync::Mutex::new(Vec::new());
        pub unsafe fn free_pages_exact(ptr: *mut u8, size: usize) {
            CALLS.lock().unwrap().push((ptr.addr(), size));
        }
    }
}
fn main() {
    for (ptr, len) in [(0, 0), (0, 4096), (4096, 0), (0x12340000, 65536)] {
        free_bridge_pages(ptr, len);
    }
    assert_eq!(*kernel::bindings::CALLS.lock().unwrap(), [(0x12340000, 65536)]);
}
''', cfg=("nv_rs_unified",))


if __name__ == "__main__":
    unittest.main()
