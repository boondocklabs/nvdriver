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
    "",
]
for declaration in declarations:
    body = "" if declaration["ret"] == "void" else " return 0; "
    lines.append(f"{declaration[0].removesuffix(';')} {{{body}}}")
args.output.write_text("\n".join(lines) + "\n")
