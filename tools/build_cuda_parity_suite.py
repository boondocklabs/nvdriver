#!/usr/bin/env python3
"""Build the CUDA parity executable shared by the host and VFIO runners."""

import os
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "tools/cuda_parity_suite.rs"
BINARY = ROOT / "target/hardware-hello/cuda-parity-suite"


def build() -> None:
    BINARY.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=BINARY.parent) as scratch:
        binary = Path(scratch) / BINARY.name
        subprocess.run(
            [
                os.environ.get("RUSTC", "rustc"), "--edition=2024", "-O",
                "-D", "warnings", str(SOURCE), "-o", str(binary),
            ],
            check=True,
        )
        binary.replace(BINARY)


if __name__ == "__main__":
    build()
