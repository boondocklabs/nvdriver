"""Host-side harness for the pure Rust kernel adapters."""
from pathlib import Path
import subprocess
import tempfile

KERNEL = Path(__file__).resolve().parents[2] / "kernel-open"


def bar1_gate():
    """Share the driver's actual admission masks and CPU borrow logic."""
    path = KERNEL / "common/bar1.rs"
    return f'#[allow(dead_code)] #[path="{path}"] pub(crate) mod bar1;\n#[allow(unused_imports)] use bar1::{{pin as pin_bar1, unpin as unpin_bar1}};\n'


def function(source, name, indent=""):
    start = source.index("fn " + name + "(")
    end = source.index("\n" + indent + "}", start)
    return source[start:end + len(indent) + 2]


def run_rust(program, *, cfg=(), runner=None):
    """Compile a Rust fixture and run it with an optional case-aware probe runner."""
    with tempfile.TemporaryDirectory() as tmp:
        src = Path(tmp) / "fixture.rs"
        binary = src.with_suffix("")
        src.write_text(program)
        flags = [x for name in cfg for x in ("--cfg", name)]
        subprocess.run(["rustc", "--edition=2024", *flags, src, "-o", binary], check=True, timeout=60)
        if runner is not None:
            return runner(binary, cwd=tmp, capture_output=True, text=True, timeout=10).stdout
        return subprocess.run([binary], check=True, capture_output=True, text=True,
                              timeout=10).stdout


def run_rust_case(program, case_name, *, cfg=()):
    """Run a compiled native adapter probe with a case-specific timeout failure."""
    from functools import partial
    import sys
    vm = str(Path(__file__).resolve().parents[1] / "vm")
    if vm not in sys.path:
        sys.path.insert(0, vm)
    from cc_helper import run_probe

    return run_rust(program, cfg=cfg, runner=partial(run_probe, case_name=case_name))
