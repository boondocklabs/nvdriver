#!/usr/bin/env python3
"""Build one modeset Rust crate while retaining its external kernel ABI."""

from __future__ import annotations

import argparse
from pathlib import Path
import re


ROOTS = (
    "nvkms_device_native.rs",
    "modeset_rm_native.rs",
    "modeset_semsurf_native.rs",
    "modeset_connectors_native.rs",
    "modeset_vblank_native.rs",
    "modeset_hw_commit_native.rs",
)
CHILD = re.compile(r'\[path = "([^"/]+\.rs)"\]\s*(?:pub(?:\([^)]*\))?\s+)?mod (\w+);')
DEFINITION = re.compile(
    r'(?m)^[ \t]*(?:pub(?:\([^)]*\))?\s+)?(?:unsafe\s+)?extern\s+"C"\s+fn\s+(\w+)\s*\('
)

RUST_ABI_INTRA = {
    "kms_rm_alloc_root", "kms_rm_alloc_sized", "kms_rm_control", "kms_rm_free", "kms_rm_alloc",
    "kms_standalone_retain_device", "kms_standalone_put_device",
    "kms_query_connectors_native", "kms_standalone_connector_index",
    "kms_standalone_query_display", "kms_vblank_record_flip", "kms_display_open",
}


def module_paths(source: Path) -> dict[str, str]:
    paths = {"modeset_module_native.rs": ""}

    def visit(filename: str, module: str) -> None:
        if filename in paths:
            return
        paths[filename] = module
        for child, name in CHILD.findall((source / filename).read_text()):
            visit(child, f"{module}::{name}")

    for filename in ROOTS:
        visit(filename, Path(filename).stem)
    return paths


def direct_import(text: str, name: str, path: str) -> str:
    pattern = rf'(?m)(?P<cfg>^[ \t]*#\[cfg\([^\n]*\)\]\n)?^[ \t]*(?P<vis>pub(?:\([^)]*\))?\s+)?fn {name}\([^;{{}}]*?\)(?:\s*->\s*[^;{{}}]+)?;'
    imports: list[str] = []

    def remove(match: re.Match[str]) -> str:
        imports.append((match.group("cfg") or "").lstrip() + (match.group("vis") or "") + f"use crate::{path};\n")
        return ""

    text = re.sub(pattern, remove, text)
    return text + ("\n" + "".join(dict.fromkeys(imports)) if imports else "")


def write_if_changed(path: Path, text: str) -> bool:
    path.parent.mkdir(parents=True, exist_ok=True)
    if not path.exists() or path.read_text() != text:
        path.write_text(text)
        return True
    return False


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument("--out", type=Path)
    args = parser.parse_args()
    root = args.root.resolve()
    source = root / "kernel-open/nvidia-modeset"
    out = (args.out or root / "target/unified-modeset").resolve()
    paths = module_paths(source)
    changed = False
    definitions: dict[str, str] = {}
    for filename, module in paths.items():
        for name in DEFINITION.findall((source / filename).read_text()):
            if name in definitions and definitions[name] != module:
                raise ValueError(f"ambiguous modeset symbol {name}")
            definitions[name] = module

    for file in source.glob("*.rs"):
        if file.name == "modeset_driver_native.rs":
            continue
        text = file.read_text()
        current = paths.get(file.name)
        if current is not None:
            # Cross-component imports can reach nested adapters by their module path.
            text = re.sub(r'(?m)^mod (\w+);$', r'pub(crate) mod \1;', text)
            for name, module in definitions.items():
                if module != current:
                    path = f"{module}::{name}" if module else name
                    text = direct_import(text, name, path)
            # A direct import must be visible outside its defining module.
            for name, module in definitions.items():
                if module == current and module:
                    text = re.sub(
                        rf'(?m)^([ \t]*)(?!(?:pub\b))((?:unsafe\s+)?extern\s+"C"\s+fn\s+{name}\s*\()',
                        r'\1pub(crate) \2', text,
                    )
            for name in RUST_ABI_INTRA:
                text = re.sub(
                    rf'(?m)^([ \t]*(?:pub(?:\([^)]*\))?\s+)?(?:unsafe\s+)?)extern "C"(\s+fn\s+{name}\s*\()',
                    r'\1\2', text,
                )
        if file.name == "modeset_module_native.rs":
            text = text.replace("//! Standalone NVKMS module setup and display callbacks.",
                                "// Standalone NVKMS module setup and display callbacks.", 1)
        changed |= write_if_changed(out / file.name, text)
    crc = root / "src/nvidia/src/nvkms/crc.rs"
    changed |= write_if_changed(out / "crc.rs", crc.read_text())
    stamp = out / "stamp"
    if changed or not stamp.exists():
        stamp.write_text("unified modeset\n")


if __name__ == "__main__":
    main()
