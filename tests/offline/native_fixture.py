"""Host-side harness for the pure Rust kernel adapters."""
from pathlib import Path
import subprocess
import tempfile

KERNEL = Path(__file__).resolve().parents[2] / "kernel-open"


def function(source, name, indent=""):
    start = source.index("fn " + name + "(")
    end = source.index("\n" + indent + "}", start)
    return source[start:end + len(indent) + 2]


def run_rust(program, *, cfg=()):
    with tempfile.TemporaryDirectory() as tmp:
        src = Path(tmp) / "fixture.rs"
        binary = src.with_suffix("")
        src.write_text(program)
        flags = [x for name in cfg for x in ("--cfg", name)]
        subprocess.run(["rustc", "--edition=2024", *flags, src, "-o", binary], check=True)
        return subprocess.run([binary], check=True, capture_output=True, text=True,
                              timeout=10).stdout
