#!/usr/bin/env python3
"""Compare unchanged shipped OS time conversion with the Linux adapter body."""
import hashlib
import json
import os
import shutil
import subprocess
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


def main():
    original = resolve_original_os_interface()
    out = R / "target/system-time-source"
    out.mkdir(parents=True, exist_ok=True)
    c = out / "original.c"
    obj = out / "original.o"
    exe = out / "comparison"
    c.write_text(
        PROLOGUE
        + body(original.read_text(), "NV_STATUS NV_API_CALL os_get_system_time(")
        + "\n"
        + SETUP
    )
    subprocess.run(
        ["cc", "-std=c11", "-Wall", "-Wextra", "-Werror", "-c", str(c), "-o", str(obj)],
        check=True,
    )
    rustc = os.environ.get("RUSTC") or shutil.which("rustc") or Path.home() / ".cargo/bin/rustc"
    subprocess.run(
        [
            str(rustc), "--edition=2024", "-D", "warnings",
            "--check-cfg=cfg(nv_rs_clock_host)", "--cfg", "nv_rs_clock_host",
            str(FIXTURE), "-C", f"link-arg={obj}", "-o", str(exe),
        ],
        check=True,
        cwd=R,
    )
    cases = int(subprocess.check_output([str(exe)], text=True))
    if cases != 35:
        raise SystemExit(f"expected 35 system-time comparison cases, got {cases}")
    report = {
        "passed": True,
        "cases": cases,
        "source_sha256": {
            str(p): hashlib.sha256(p.read_bytes()).hexdigest() for p in [original, REPLACEMENT]
        },
        "scope": (
            "Unchanged original and native Rust adapter use the same scripted "
            "ktime_get_real_ts64. Includes negative/wrapping seconds and microsecond truncation. "
            "Does not compare simultaneous live wall-clock samples."
        ),
    }
    report_path = R / "reports/system-time-source.json"
    report_path.parent.mkdir(parents=True, exist_ok=True)
    report_path.write_text(json.dumps(report, indent=2) + "\n")
    print(cases, "original/adapter system-time conversion cases")


if __name__ == "__main__":
    main()
