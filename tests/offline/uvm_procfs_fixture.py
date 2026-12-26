"""Compile the native procfs lifecycle and slot table against mock Linux APIs."""
from pathlib import Path

from native_fixture import KERNEL, function, run_rust


def run_procfs(scenario):
    native = KERNEL / "nvidia"
    core = KERNEL.parent / "src/nvidia/src"
    source = (native / "uvm_procfs.rs").read_text()
    driver = (native / "uvm_device_native.rs").read_text()
    guards = driver[driver.index("let guards = match command {"):driver.index("let _guards = match guards {")]
    body = (
        function(source, "stock_present")
        + source[source.index("// Reader data"):source.index("static mut REAP:")]
        + source[source.index("fn locked<R>"):source.index("/// # Safety\n/// Called once after the UVM lock")]
        + "unsafe " + function(source, "shutdown")
    )
    fixture = Path(__file__).with_suffix(".rs").read_text()
    run_rust(
        fixture.replace("CORE_PATH", str(core))
        .replace("// UUID", "pub " + function((core / "rmapi/gpu.rs").read_text(), "write_uuid_text"))
        .replace("// NATIVE", body.replace("pub(super)", "pub(crate)"))
        .replace("// GUARDS", guards)
        .replace("// SCENARIO", scenario),
        cfg=("nv_rs_unified", "CONFIG_PROC_FS"),
    )
