#!/usr/bin/env python3
"""Clock-factory dependency oracle transcribed from inferred C with synthetic callbacks."""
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
        description="Generate or verify clock factory-dependency oracle vectors."
    )
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args(argv)

    source = ROOT / "tools/gpu_clock_inputs_oracle.rs"
    if not source.is_file():
        raise SystemExit(f"Missing oracle Rust source: {source}")

    with tempfile.TemporaryDirectory(prefix="nv-rs-clock-inputs-oracle-") as tmp:
        binary = Path(tmp) / "clock-inputs-oracle"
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
        "// Generated from literal original inferred C factory dependency.\n"
        f"const ORIGINAL_CASES: usize = {count_str};\n"
        f"const ORIGINAL_HASH: u64 = 0x{digest};\n"
    )
    report = {
        "source_sha256": "5269a23ffba19a17fe16f076463e7ad4151254659441d1711bee6c6221ff6f4b",
        "oracle_c_sha256": "56e1f2566e864872b09c64712ca7bc3967a851e9cf3069544b854f4c608b9faa",
        "oracle_rust_sha256": hashlib.sha256(source.read_bytes()).hexdigest(),
        "cases": int(count_str),
        "fnv1a64": digest,
        "domain": "53040partition query boundary vectors +64actual table pointer layouts +512memory word vectors",
        "limits": "Rust transcription of inferred clock factory dependencies. Synthetic queries and diagnostics exercise the same cases as the C baseline.",
    }
    outputs = [
        (ROOT / "src/nvidia/src/gpu/clock_inputs_oracle.rs", code),
        (ROOT / "reports/gpu-clock-inputs-oracle.json", json.dumps(report, indent=2) + "\n"),
    ]
    for out, text in outputs:
        if args.check:
            if not out.is_file() or out.read_text() != text:
                raise SystemExit(f"Stale {out}")
        else:
            out.write_text(text)
    print(f"Original clock-factory dependency oracle:{count_str} cases;{digest}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
