"""The unified Rust crate must preserve host implementations beside declarations."""
import unittest
from pathlib import Path
from runpy import run_path


direct_import = run_path(str(Path(__file__).resolve().parents[2] / "tools/generate_unified_crate.py"))["direct_import"]


class UnifiedImports(unittest.TestCase):
    def test_only_declaration_is_replaced(self):
        host = """#[cfg(test)]
fn nv_rs_probe(name: &CStr) -> bool {
    assert!(!name.to_bytes().is_empty());
    true
}
"""
        decl = "#[cfg(not(test))]\nfn nv_rs_probe(name: &CStr) -> bool;"
        result = direct_import(host + decl, "nv_rs_probe", "native::nv_rs_probe")
        self.assertTrue(result.startswith(host))
        self.assertIn("#[cfg(not(test))]\nuse crate::native::nv_rs_probe;", result)
        self.assertNotIn(decl, result)
