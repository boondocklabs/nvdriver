"""Drive the Rust worker through real readiness, park, timeout and retirement logic."""
from pathlib import Path
import unittest
from native_fixture import KERNEL, function, run_rust


def run_owner(aer):
    src = (KERNEL / "nvidia/gpu_runtime_native.rs").read_text()
    fixture = Path(__file__).with_suffix(".rs").read_text()
    lease = src[src.index("struct PowerLease"):src.index("fn start(")]
    state = src[src.index("#[derive(Default)]\nstruct HshubState"):src.index("pub(super) struct Runtime")]
    access = src[src.index("    fn with_hshub"):src.index("    fn reset(&self)")]
    fixture = fixture.replace("// HSHUB_STATE", state).replace("// HSHUB_ACCESS", access)
    functions = [lease, function(src, "stop_locked"), function(src, "drain_before_remove")]
    for name in ("refuse_requests", "complete_gr_locked", "complete_hshub_locked"):
        functions.append(function(src, name))
    for name in ("publish_ready", "nv_rs_runtime_park_wait", "nv_rs_gpu_owner_runtime_start",
                 "nv_rs_gpu_owner_runtime_stop_bounded"):
        functions.append('unsafe extern "C" ' + function(src, name))
    run_rust(fixture.replace("// NATIVE_RUNTIME", "\n".join(functions)) +
             "\nfn main() {worker::run(" + str(aer).lower() + ");}", cfg=("nv_rs_unified",))


class RuntimeOwner(unittest.TestCase):
    def test_worker_schedules(self):
        run_owner(False)
