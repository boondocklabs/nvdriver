#!/usr/bin/env python3
"""Check the Rust modeset/DRM module boundary and standalone linker roots."""
from pathlib import Path
import re
import unittest

ROOT = Path(__file__).resolve().parents[2]
NVIDIA = ROOT / "kernel-open/nvidia"


def keep_symbols(source):
    lines = [line.partition("#")[0] for line in source.splitlines()]
    source = "\n".join(lines).replace("\\\n", " ")
    return {
        "nv_rs_" + name
        for group in re.finditer(r"\$\(\s*foreach\s+(\w+)\s*,([^,]+),\s*-u\s+nv_rs_\$\(\1\)\s*\)", source)
        for name in group[2].split()
    }


def rust_source(source):
    return re.sub(r"/\*.*?\*/|//[^\n]*", "", source, flags=re.S)


def references(source):
    source = re.sub(r'\bextern\s+"(?:Rust|C)"\s*\{[^{}]*\}', "", rust_source(source))
    return set(re.findall(r"\b(nv_rs_\w+)\s*\(", source))


class ModesetIfaceExportsParityTests(unittest.TestCase):
    def test_modeset_exports_match_rust_ffi_and_makefile(self):
        ffi = rust_source((ROOT / "src/nvidia/kernel/modeset_ffi.rs").read_text())
        exports = rust_source((NVIDIA / "modeset_exports.rs").read_text())
        published = set(re.findall(r"export_modeset_symbol!\(\s*(nv_rs_\w+)\s*\)", exports))
        functions = set(re.findall(r'pub\s+(?:unsafe\s+)?(?:extern\s+"C"\s+)?fn\s+(nv_rs_\w+)\s*\(', ffi))
        kept = keep_symbols((ROOT / "src/nvidia/Makefile").read_text())
        # Linux modpost consumes .export_symbol records for both Rust and C ABI.
        self.assertIn(".export_symbol", exports)
        self.assertGreaterEqual(len(published & functions), 150)
        self.assertFalse(functions - kept, f"Missing linker roots: {sorted(functions - kept)}")
        self.assertEqual({symbol for symbol in kept if symbol.startswith(("nv_rs_modeset_", "nv_rs_nvkms_"))}
                         - functions, set(), "Stale modeset linker roots")
        imported = set()
        for module in ("nvidia-modeset", "nvidia-drm"):
            for path in (NVIDIA.parent / module).glob("*.rs"):
                blocks = re.findall(r'\bextern\s+"(?:Rust|C)"\s*\{([^{}]*)\}', rust_source(path.read_text()))
                for block in blocks:
                    imported.update(re.findall(r"\bfn\s+(nv_rs_\w+)\s*\(", block))
        self.assertFalse((functions & imported) - published, "Missing Rust exports to modeset or DRM")
        core_refs = set()
        for path in NVIDIA.glob("*.rs"):
            core_refs.update(references(path.read_text()))
        # The standalone CRC notifier ABI remains a static-library entry point.
        # Unified modeset links the same CRC decoder directly as a Rust module.
        self.assertIn("nv_rs_nvkms_decode_crc32_notifier(", ffi.partition("mod crc32_notifier_tests")[2])
        core_refs.add("nv_rs_nvkms_decode_crc32_notifier")
        self.assertEqual(functions - published - core_refs, set())
        self.assertEqual({symbol for symbol in published if symbol.startswith("nv_rs_nvkms_")} - functions, set())

    def test_comments_and_extern_declarations_are_not_references(self):
        self.assertEqual(keep_symbols(
            "# $(foreach name,modeset_commented,-u nv_rs_$(name))\n"
            "\t$(LD) -r $(foreach name,modeset_real \\\n nvkms_real,-u nv_rs_$(name)) -o $@\n"
        ), {"nv_rs_modeset_real", "nv_rs_nvkms_real"})
        declarations = (
            "/* nv_rs_modeset_retire_gpu() */\n"
            "// nv_rs_modeset_retire_gpu()\n"
            'unsafe extern "Rust" { fn nv_rs_modeset_retire_gpu(id:u32) -> bool; }\n'
            'unsafe extern "C" { fn nv_rs_modeset_notify_resume(id:u32); }\n'
        )
        self.assertFalse(references(declarations))
        self.assertEqual(references(declarations + "fn f(id:u32){nv_rs_modeset_retire_gpu(id);}"),
                         {"nv_rs_modeset_retire_gpu"})


if __name__ == "__main__":
    unittest.main()
