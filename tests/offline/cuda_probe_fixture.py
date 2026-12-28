"""Compile one real Rust parity tool against an offline CUDA stand-in."""

import os
from pathlib import Path
import shutil
import subprocess
import sys

_VM_TESTS = str(Path(__file__).resolve().parents[1] / "vm")
if _VM_TESTS not in sys.path:
    sys.path.insert(0, _VM_TESTS)
from cc_helper import cc_cmd  # noqa: E402


def build_probe(tool: str, target: Path) -> Path:
    exe = target / tool
    if exe.exists():
        return exe
    tools = Path(__file__).resolve().parents[2] / "tools"
    for module in (tool, "cuda_training_probe", "cuda_stress_probe", "cuda_ptx_target"):
        shutil.copyfile(tools / (module + ".rs"), target / (module + ".rs"))
    shared = (tools / "cuda_uvm_probe.rs").read_text()
    start = shared.index('#[path = "probe_library.rs"]')
    end = shared.index("#[allow(unused_imports)]", start)
    stub = Path(__file__).with_suffix(".rs").read_text()
    # The temporary tool has no way to open a real driver. The stubs use Rust
    # function pointers with the argument types of the real bindings.
    shared = shared[:start].replace('unsafe extern "C" fn', 'unsafe fn') + stub + shared[end:]
    (target / "cuda_uvm_probe.rs").write_text(shared)
    subprocess.run(["rustc", "--edition=2024", str(exe.with_suffix(".rs")), "-o", str(exe)],
                   timeout=60, check=True)
    return exe


def build_stub_probe(source: Path, stub: str, target: Path, *, wrap: tuple[str, ...] = ()) -> Path:
    """Link the same Rust probe with a CPU-only CUDA symbol provider."""
    obj = target / "stub.o"
    executable = target / source.stem
    wraps = "".join(f",--wrap={symbol}" for symbol in wrap)
    subprocess.run(
        [*cc_cmd(), "-UNDEBUG", "-O2", "-Wall", "-Wextra", "-Werror",
         "-pthread", "-fPIC", "-x", "c", "-", "-c", "-o", str(obj)],
        input=stub, text=True, check=True, timeout=60,
    )
    subprocess.run(
        [os.environ.get("RUSTC", "rustc"), "--edition=2024", "-O", str(source),
         "-C", f"link-arg={obj}", "-C", f"link-arg=-Wl,--export-dynamic,--wrap=dlopen{wraps}",
         "-o", str(executable)],
        check=True, timeout=60,
    )
    return executable
