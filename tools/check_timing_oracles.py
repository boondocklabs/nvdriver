#!/usr/bin/env python3
"""Check the standalone Rust timing models against the original C vectors."""
import argparse
import hashlib
import json
import os
import shutil
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
VECTORS = {
    "host": ("src/nvidia/src/gpu/host_time_oracle_vectors.rs", "host-time-oracle", "vectors"),
    "gpu": ("tests/oracles/timeout-vectors.rs", "gpu-timeout-oracle", "cases"),
    "thread": ("tests/oracles/thread-timeout-vectors.rs", "gpu-thread-timeout-oracle", "cases"),
}


def expected_rows(mode, source):
    if mode == "gpu":
        return [line for line in source.splitlines() if line.startswith("(")]
    if mode == "host":
        return [line.removeprefix("(").removesuffix("),") for line in source.splitlines()
                if line.startswith("(")]

    rows = []
    for line in source.splitlines():
        if line.startswith("pub const INIT:"):
            kind = "I"
        elif line.startswith("pub const CHECK:"):
            kind = "C"
        elif line.startswith("["):
            rows.append(kind + " " + line.removeprefix("[").removesuffix("],"))
    return rows


def verify(exe, mode):
    path, report_name, count_key = VECTORS[mode]
    source = (ROOT / path).read_bytes()
    report = json.loads((ROOT / "reports" / f"{report_name}.json").read_text())
    if "vectors_sha256" in report:
        if hashlib.sha256(source).hexdigest() != report["vectors_sha256"]:
            raise SystemExit(f"Timing oracle vector digest differs: {path}")
    expected = expected_rows(mode, source.decode())
    actual = subprocess.check_output([exe, mode], text=True).splitlines()
    if len(expected) != report[count_key] or len(actual) != len(expected):
        raise SystemExit(f"{mode}: got {len(actual)} rows, expected {report[count_key]} pinned rows")
    for number, (got, want) in enumerate(zip(actual, expected), 1):
        if got != want:
            raise SystemExit(f"{mode} oracle row {number} differs\nexpected {want}\n     got {got}")
    print(f"{mode}: {len(actual)} Rust vectors matched the C reference")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", nargs="?", choices=VECTORS)
    args = parser.parse_args()
    rustc = os.environ.get("RUSTC") or shutil.which("rustc") or Path.home() / ".cargo/bin/rustc"
    with tempfile.TemporaryDirectory(prefix="nv-rs-timing-oracle-") as work:
        exe = Path(work) / "timing-oracle"
        subprocess.run(
            [rustc, "--edition=2024", "-Dwarnings", ROOT / "tools/timing_oracle.rs", "-o", exe],
            cwd=ROOT,
            check=True,
        )
        for mode in (args.mode,) if args.mode else VECTORS:
            verify(exe, mode)


if __name__ == "__main__":
    main()
