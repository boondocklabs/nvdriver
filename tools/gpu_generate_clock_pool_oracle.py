#!/usr/bin/env python3
"""Clock pool reset oracle transcribed from inferred C with synthetic callbacks."""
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
        description="Generate or verify clock pool reset oracle vectors."
    )
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args(argv)

    source = ROOT / "tools/gpu_clock_pool_oracle.rs"
    if not source.is_file():
        raise SystemExit(f"Missing oracle Rust source: {source}")

    with tempfile.TemporaryDirectory(prefix="nv-rs-clock-pool-oracle-") as tmp:
        binary = Path(tmp) / "clock-pool-oracle"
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
        "// Generated from literal original inferred C pool reset.\n"
        f"const ORIGINAL_CASES: usize = {count_str};\n"
        f"const ORIGINAL_HASH: u64 = 0x{digest};\n"
    )
    report = {
        "source_sha256": "5269a23ffba19a17fe16f076463e7ad4151254659441d1711bee6c6221ff6f4b",
        "oracle_c_sha256": "1a7d9e178b8b731edcc0bf261a853b7ceaba37949cd7b43faf9077220f92824b",
        "oracle_rust_sha256": hashlib.sha256(source.read_bytes()).hexdigest(),
        "cases": int(count_str),
        "fnv1a64": digest,
        "domain": "2replacement modes x9depths x32dense/sparse seeds; both pools130records,592nodeflags,callbackorder and currentpool identity",
        "limits": "Rust transcription of inferred _nv021074rm, _nv021109rm and _nv021101rm. Synthetic callbacks record node order and can replace the owner pool.",
    }
    outputs = [
        (ROOT / "src/nvidia/src/gpu/clock_pool_oracle.rs", code),
        (ROOT / "reports/gpu-clock-pool-oracle.json", json.dumps(report, indent=2) + "\n"),
    ]
    for out, text in outputs:
        if args.check:
            if not out.is_file() or out.read_text() != text:
                raise SystemExit(f"Stale {out}")
        else:
            out.write_text(text)
    print(f"Original clock-pool reset oracle:{count_str} cases;{digest}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
