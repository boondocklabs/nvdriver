#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Generate C ABI type metadata for the Rust bridges' version records."""

import argparse
import re
from pathlib import Path

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("header", type=Path)
parser.add_argument("output", type=Path)
args = parser.parse_args()
pattern = re.compile(
    r"^(?P<ret>NV_STATUS|void)\s+"
    r"(?P<name>nvUvmInterface\w+|nvidia_get_rm_ops|nv_vma_start_write)"
    r"\([^;{}]*\);",
    re.MULTILINE,
)
declarations = list(pattern.finditer(args.header.read_text()))
if not declarations:
    parser.error(f"no bridge declarations in {args.header}")

lines = [
    "#include <linux/mm.h>",
    "#include <linux/pci.h>",
    f'#include "{args.header.name}"',
    "#include <linux/export.h>",
    "",
    "#if defined(__GNUC__) && !defined(__clang__)",
    "#define NV_RS_ABI_DEF extern inline __attribute__((gnu_inline))",
    "#define NV_RS_ABI_REF(symbol) __GENDWARFKSYMS_EXPORT(symbol)",
    "#else",
    "#define NV_RS_ABI_DEF",
    "#define NV_RS_ABI_REF(symbol)",
    "#endif",
    "",
]
for declaration in declarations:
    body = "" if declaration["ret"] == "void" else " return 0; "
    lines.append(f"NV_RS_ABI_DEF {declaration[0].removesuffix(';')} {{{body}}}")
    lines.append(f"NV_RS_ABI_REF({declaration['name']})")
args.output.write_text("\n".join(lines) + "\n")
