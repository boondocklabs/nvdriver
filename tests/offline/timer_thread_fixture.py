"""Compile the actual Rust adapters with mock Linux services."""
from pathlib import Path
import subprocess
import tempfile


def exercise(case):
    src = Path(__file__).with_suffix(".rs")
    with tempfile.TemporaryDirectory() as temp:
        exe = Path(temp) / case
        for cfg in ([], ["--cfg", "CONFIG_PREEMPT_RT"]):
            subprocess.run(["rustc", "--edition=2021", "-Dwarnings", "--cfg", "nv_rs_unified",
                            *cfg, "--test", src, "-o", exe], check=True, timeout=60)
            run = subprocess.run([exe, "--exact", case], text=True, stdout=subprocess.PIPE,
                                 timeout=15)
            if run.returncode or "1 passed;" not in run.stdout:
                raise AssertionError(run.stdout)
