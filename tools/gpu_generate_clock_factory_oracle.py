#!/usr/bin/env python3
"""Run the Rust transcription of the clock factory oracle."""
import argparse
import hashlib
import json
import os
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(
        description="Generate or verify clock 020155 lifecycle oracle vectors."
    )
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args(argv)

    source = ROOT / "tools/gpu_clock_factory_oracle.rs"
    if not source.is_file():
        raise SystemExit(f"Missing oracle Rust source: {source}")

    with tempfile.TemporaryDirectory(prefix="nv-rs-clock-factory-oracle-") as tmp:
        binary = Path(tmp) / "clock-factory-oracle"
        subprocess.run(
            [os.environ.get("RUSTC", "rustc"), "--edition=2024", str(source), "-o", str(binary)],
            check=True,
            timeout=120,
        )
        tokens = subprocess.check_output([str(binary)], text=True, timeout=60).strip().split()
    if len(tokens) != 2:
        raise SystemExit(f"Unexpected oracle output format: {tokens!r}")
    count_str, digest = tokens

    code = (
        "// Generated from literal original inferred C 020155 lifecycle.\n"
        f"const ORIGINAL_CASES: usize = {count_str};\n"
        f"const ORIGINAL_HASH: u64 = 0x{digest};\n"
    )
    report = {
        "source_sha256": "5269a23ffba19a17fe16f076463e7ad4151254659441d1711bee6c6221ff6f4b",
        "oracle_c_sha256": "7d1eab308d83aed4b29a91f5a48fea9fce930cb884e7f0e0694f6746bb465c8e",
        "oracle_rust_sha256": hashlib.sha256(source.read_bytes()).hexdigest(),
        "cases": int(count_str),
        "fnv1a64": digest,
        "domain": "2existing-pool x3actual-parent x2executed-registry-status x128policy/protected masks; actual021074/109/101reset and literal020198mapping",
        "limits": "Rust transcription of inferred clock factory and reset. Synthetic resource, registry and level callbacks capture behavior without GPU access.",
    }
    outputs = [
        (ROOT / "src/nvidia/src/gpu/clock_factory_oracle.rs", code),
        (ROOT / "reports/gpu-clock-factory-oracle.json", json.dumps(report, indent=2) + "\n"),
    ]
    for out, text in outputs:
        if args.check:
            if not out.is_file() or out.read_text() != text:
                raise SystemExit(f"Stale {out}")
        else:
            out.write_text(text)
    print(f"Original clock-020155 lifecycle oracle:{count_str} cases;{digest}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
