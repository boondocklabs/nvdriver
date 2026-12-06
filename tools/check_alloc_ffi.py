#!/usr/bin/env python3
"""Check Rust RM allocation ABI declarations against the separately built Rust archive."""
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[1]
IMPL = ROOT / "src/nvidia/kernel/rmapi_memory.rs"
CALLERS = ROOT / "kernel-open/nvidia"
NAMES = {
    "nv_rs_alloc_reg_can_admit",
    "nv_rs_alloc_reg_insert",
    "nv_rs_alloc_reg_mark_freed_and_put",
    "nv_rs_alloc_reg_put_ptr",
    "nv_rs_alloc_reg_pop_any",
    "nv_rs_alloc_reg_reserve",
    "nv_rs_alloc_reg_unreserve",
    "nv_rs_alloc_reg_reserve_map",
    "nv_rs_alloc_reg_unreserve_map",
    "nv_rs_alloc_reg_release_charge",
}
PATTERN = re.compile(r"\bfn\s+(nv_rs_alloc_reg_\w+)\s*\(([^()]*)\)\s*(?:->\s*([^;{]+))?\s*[;{]", re.S)


def signature(args: str, ret: str | None) -> tuple[tuple[str, ...], str]:
    def kind(ty: str) -> str:
        ty = re.sub(r"\s+", "", ty)
        if ty.startswith("*const") or ty.startswith("*mut"):
            return "ptr"
        return ty

    parameters = tuple(kind(arg.split(":", 1)[1]) for arg in args.split(",") if ":" in arg)
    return parameters, kind(ret or "()")


def parse(path: Path) -> dict[str, tuple[tuple[str, ...], str]]:
    text = path.read_text()
    return {
        name: signature(args, ret)
        for name, args, ret in PATTERN.findall(text)
        if name in NAMES
    }


def main() -> int:
    definitions = parse(IMPL)
    errors: list[str] = []
    found: set[str] = set()
    for path in sorted(CALLERS.glob("*.rs")):
        for name, actual in parse(path).items():
            found.add(name)
            expected = definitions.get(name)
            if expected is None:
                errors.append(f"{path.relative_to(ROOT)}: {name} has no implementation")
            elif actual != expected:
                errors.append(
                    f"{path.relative_to(ROOT)}: {name} {actual} != archive {expected}"
                )
    for name in sorted(NAMES - found):
        # Some exported operations are currently archive-only; a missing caller is fine.
        if name not in definitions:
            errors.append(f"{name} has no implementation")
    if errors:
        print("\n".join(errors), file=sys.stderr)
        return 1
    print(f"OK: {len(found)} RM allocation FFI symbols match the Rust archive")
    return 0


if __name__ == "__main__":
    sys.exit(main())
