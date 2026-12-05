#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Translate the pinned hardware-reference macros used by the page-table oracle."""

import argparse
import re
from pathlib import Path

from generate_native_runlist_oracle import _eval_int_expr


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("oracle", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("headers", type=Path, nargs="+")
    args = parser.parse_args()

    names = set(re.findall(r"\bhw::(NV_\w+)", args.oracle.read_text()))
    values = {}
    # Match the C fixture's header include order.
    for header in args.headers:
        for name, value in re.findall(r"^#define[ \t]+(NV_\w+)[ \t]+([^\n]+)", header.read_text(), re.M):
            if name in names:
                values[name] = value.split("/*", 1)[0].strip()

    missing = sorted(names - values.keys())
    if missing:
        parser.error("missing hardware-reference macros " + ", ".join(missing))
    lines = []
    for name, value in sorted(values.items()):
        if ":" in value:
            high, low = map(_eval_int_expr, value.split(":"))
            if not 0 <= low <= high < low + 64:
                parser.error(f"invalid range {name} {value}")
            lines.append(f"pub const {name}: super::Field = super::Field {{ low: {low}, width: {high - low + 1} }};")
        else:
            lines.append(f"pub const {name}: u64 = {int(value, 0)};")
    args.out.write_text("\n".join(lines) + "\n")


if __name__ == "__main__":
    main()
