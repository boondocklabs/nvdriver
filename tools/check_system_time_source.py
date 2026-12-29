#!/usr/bin/env python3
"""Check the Linux adapter against the NVIDIA system-time conversion."""
import argparse
import hashlib
import json
import os
import shutil
import subprocess
import tempfile
from pathlib import Path

R = Path(__file__).resolve().parents[1]
REPLACEMENT = R / "kernel-open/nvidia/clock_native.rs"
FIXTURE = R / "tests/system-time/fixture.rs"


def resolve_original_os_interface():
    candidates = []
    if os.environ.get("NV_RS_KERNEL_SRC"):
        candidates.append(Path(os.environ["NV_RS_KERNEL_SRC"]) / "nvidia/os-interface.c")
    if os.environ.get("NV_RS_ANALYSIS_ROOT"):
        candidates.append(
            Path(os.environ["NV_RS_ANALYSIS_ROOT"]) / "extracted/kernel/nvidia/os-interface.c"
        )
    candidates.extend([
        Path("/home/geodd/nvidia-driver/analysis-580.178.04/extracted/kernel/nvidia/os-interface.c"),
        Path("/usr/src/nvidia-580.178.04/nvidia/os-interface.c"),
        Path("/usr/src/nvidia-srv-580.178.04/nvidia/os-interface.c"),
    ])
    for candidate in candidates:
        if candidate.is_file():
            return candidate
    raise SystemExit(
        "Unable to locate nvidia/os-interface.c; set NV_RS_KERNEL_SRC or NV_RS_ANALYSIS_ROOT."
    )


def body(text, signature):
    start = text.index(signature)
    pos = text.index("{", start)
    depth = 0
    for end in range(pos, len(text)):
        depth += (text[end] == "{") - (text[end] == "}")
        if depth == 0:
            return text[start:end + 1]
    raise ValueError(signature)


PROLOGUE = '''#include <stdint.h>
typedef uint32_t u32;
typedef uint32_t NvU32;
typedef uint32_t NV_STATUS;
#define NV_API_CALL
#define NV_OK 0
#define NSEC_PER_USEC 1000
struct timespec64 { int64_t tv_sec; long tv_nsec; };
static struct timespec64 clock_value;
static void ktime_get_real_ts64(struct timespec64 *out) { *out=clock_value; }
'''

SETUP = '''void fixture_set_time(int64_t seconds, long nanoseconds) {
    clock_value = (struct timespec64){seconds, nanoseconds};
}
'''


def compile_reference(work, original_bytes):
    source = work / "original.c"
    obj = work / "original.o"
    source.write_text(
        PROLOGUE
        + body(original_bytes.decode("utf-8"), "NV_STATUS NV_API_CALL os_get_system_time(")
        + "\n"
        + SETUP
    )
    subprocess.run(
        ["cc", "-std=c11", "-Wall", "-Wextra", "-Werror", "-c", source, "-o", obj],
        check=True,
        timeout=120,
    )
    return ["--cfg", "nv_rs_clock_reference_c", "-C", f"link-arg={obj}"]


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--reference-c", action="store_true", help="also run the original C conversion")
    parser.add_argument("--report", type=Path, help="write a result and the source hashes to this path")
    args = parser.parse_args(argv)
    original = resolve_original_os_interface() if args.reference_c else None
    sources = {REPLACEMENT: REPLACEMENT.read_bytes(), FIXTURE: FIXTURE.read_bytes()}
    if original is not None:
        sources[original] = original.read_bytes()
    hashes = {str(path): hashlib.sha256(data).hexdigest() for path, data in sources.items()}
    rustc = os.environ.get("RUSTC") or shutil.which("rustc") or Path.home() / ".cargo/bin/rustc"
    with tempfile.TemporaryDirectory(prefix="nv-rs-system-time-") as tmp:
        work = Path(tmp)
        exe = work / "comparison"
        # Preserve the fixture's relative #[path] so rustc consumes exactly
        # the two Rust snapshots used for this report, even if the tree changes.
        fixture = work / "tests/system-time/fixture.rs"
        adapter = work / "kernel-open/nvidia/clock_native.rs"
        for path, data in [(fixture, sources[FIXTURE]), (adapter, sources[REPLACEMENT])]:
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data)
        reference_flags = compile_reference(work, sources[original]) if original is not None else []
        subprocess.run(
            [
                rustc, "--edition=2024", "-Dwarnings",
                "--check-cfg=cfg(nv_rs_clock_host,nv_rs_clock_reference_c)", "--cfg", "nv_rs_clock_host",
                *reference_flags, fixture, "-o", exe,
            ],
            check=True,
            cwd=R,
            timeout=120,
        )
        cases = int(subprocess.check_output([exe], text=True, timeout=60))
    if cases != 35:
        raise SystemExit(f"expected 35 system-time comparison cases, got {cases}")
    if args.report is not None:
        report = {
            "passed": True,
            "cases": cases,
            "original_c_checked": original is not None,
            "source_sha256": hashes,
        }
        args.report.parent.mkdir(parents=True, exist_ok=True)
        args.report.write_text(json.dumps(report, indent=2) + "\n")
    print(cases, "system-time conversion cases")


if __name__ == "__main__":
    main()
