"""Generate native Rust bindings and compile a userspace ABI layout probe."""

import json
import os
import shutil
import subprocess
import tempfile
from collections.abc import Mapping
from pathlib import Path


def build_probe(work, *, headers, includes, types, body, constants=(),
                preamble="", clang_args=(), rustc_args=()):
    bindgen = os.environ.get("BINDGEN") or shutil.which("bindgen") or Path.home() / ".local/bin/bindgen"
    header = work / "probe.h"
    bindings = work / "bindings.rs"
    source = work / "probe.rs"
    binary = work / "probe"
    declarations = [preamble, *(f"#include {json.dumps(str(name))}\n" for name in headers)]
    # Bindgen skips macros that call other macros. Clang expands them in enum initializers.
    if isinstance(constants, Mapping):
        expressions = constants.items()
    else:
        expressions = ((name, name) for name in constants)
    declarations.extend(f"enum {{ NV_RS_ABI_{name} = {expression} }};\n"
                        for name, expression in expressions)
    header.write_text("".join(declarations))
    flags = ["--allowlist-type", "^(" + "|".join(types) + ")$"]
    if constants:
        flags += ["--allowlist-var", r"^NV_RS_ABI_.*$"]
    subprocess.run(
        [bindgen, header, "--no-layout-tests", "--no-doc-comments", "--no-rustfmt-bindings",
         "--rust-target", "1.85", "--rust-edition", "2024", "--wrap-unsafe-ops", "-o", bindings, *flags,
         "--", "-x", "c", *(f"-I{directory}" for directory in includes), *clang_args],
        check=True,
    )
    source.write_text(
        "#![allow(dead_code, non_camel_case_types, non_snake_case, non_upper_case_globals)]\n"
        'include!("bindings.rs");\n'
        + body
    )
    compile_rust_probe(source, binary, rustc_args)
    return binary


def compile_rust_probe(source, binary, rustc_args=()):
    rustc = os.environ.get("RUSTC") or shutil.which("rustc") or Path.home() / ".cargo/bin/rustc"
    subprocess.run([rustc, "--edition=2024", *rustc_args, source, "-o", binary], check=True)


def run_rust_probe(source):
    with tempfile.TemporaryDirectory(prefix="nv-rs-probe-") as directory:
        binary = Path(directory) / "probe"
        compile_rust_probe(source, binary)
        return subprocess.check_output([binary], text=True)


def run_probe(**kwargs):
    with tempfile.TemporaryDirectory(prefix="nv-rs-abi-") as directory:
        binary = build_probe(Path(directory), **kwargs)
        return subprocess.check_output([binary], text=True)
