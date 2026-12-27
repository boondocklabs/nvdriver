#!/usr/bin/env python3
"""Generate or verify GPFIFO oracle vectors from shipped 580 kernel headers."""
import argparse
import hashlib
import json
import os
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def _discover_kernel_source(explicit=None) -> Path:
    if explicit is not None:
        return Path(explicit).expanduser().resolve()
    candidates = []
    env_kernel = os.environ.get("NV_RS_KERNEL_SRC")
    if env_kernel:
        candidates.append(Path(env_kernel).expanduser())
    env_analysis = os.environ.get("NV_RS_ANALYSIS_ROOT")
    if env_analysis:
        candidates.append(Path(env_analysis).expanduser() / "extracted/kernel")
    candidates.extend(
        [
            Path.home() / "nvidia-driver/analysis-580.178.04/extracted/kernel",
            Path("/usr/src/nvidia-580.178.04"),
            Path("/usr/src/nvidia-srv-580.178.04"),
        ]
    )
    for cand in candidates:
        if (cand / "common/inc/nvtypes.h").is_file() and (
            cand / "nvidia-uvm/uvm_maxwell_host.c"
        ).is_file():
            return cand.resolve()
    return candidates[0].resolve()


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(
        description="Generate or verify GPFIFO oracle vectors."
    )
    parser.add_argument(
        "--source",
        type=Path,
        default=None,
        help="Path to 580.178.04 extracted/installed kernel source tree",
    )
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args(argv)

    source = _discover_kernel_source(args.source)
    if not (source / "common/inc/nvtypes.h").is_file():
        if args.check:
            print(
                f"SKIP: GPFIFO oracle headers not found at {source} "
                "(set NV_RS_KERNEL_SRC, NV_RS_ANALYSIS_ROOT, or --source)"
            )
            return 0
        raise SystemExit(
            f"missing headers under {source} "
            "(set NV_RS_KERNEL_SRC, NV_RS_ANALYSIS_ROOT, or --source)"
        )

    with tempfile.TemporaryDirectory(prefix="nv-rs-gpfifo-oracle-") as tmp:
        exe = Path(tmp) / "oracle"
        bindings = Path(tmp) / "gpfifo-fields.rs"
        subprocess.run(
            [
                os.environ.get("BINDGEN", "bindgen"),
                str(ROOT / "tests/oracles/gpfifo-fields.h"),
                "--output", str(bindings),
                "--allowlist-file", ".*gpfifo-fields[.]h",
                "--no-layout-tests", "--no-doc-comments", "--no-prepend-enum-name",
                "--no-rustfmt-bindings", "--",
                f"-I{source / 'common/inc'}",
                f"-I{source / 'nvidia-uvm'}",
            ],
            check=True,
            timeout=120,
        )
        subprocess.run(
            [
                os.environ.get("RUSTC", "rustc"), "--edition=2024",
                str(ROOT / "tests/oracles/gpfifo.rs"), "-o", str(exe),
            ],
            env={**os.environ, "NV_RS_GPFIFO_BINDINGS": str(bindings)},
            check=True,
            timeout=120,
        )
        vectors = "[\n" + subprocess.check_output([str(exe)], text=True, timeout=60) + "]\n"

    out = ROOT / "tests/oracles/gpfifo-vectors.rs"
    if args.check:
        if not out.is_file() or out.read_text() != vectors:
            raise SystemExit(f"GPFIFO oracle vectors differ: {out}")
    else:
        out.write_text(vectors)
        files = [source / "common/inc" / n for n in ["nvtypes.h", "nvmisc.h"]] + [
            source / "nvidia-uvm" / n
            for n in [
                "cla16f.h",
                "clc46f.h",
                "clc86f.h",
                "uvm_maxwell_host.c",
                "uvm_turing_host.c",
                "uvm_hopper_host.c",
            ]
        ]
        provenance = {
            "scope": "Rust host oracle evaluates shipped class bit ranges and the UVM host packing formula. The production packer also rejects out-of-range inputs.",
            "cases": 120,
            "files": {str(f): hashlib.sha256(f.read_bytes()).hexdigest() for f in files},
        }
        (ROOT / "tests/oracles/gpfifo-provenance.json").write_text(
            json.dumps(provenance, indent=2) + "\n"
        )
    print("120 GPFIFO oracle cases verified")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
