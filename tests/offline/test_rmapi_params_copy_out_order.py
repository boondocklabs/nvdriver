"""Exercise the native ioctl tail with side writes and nested copy faults."""
import unittest
from pathlib import Path

from native_fixture import KERNEL, run_rust_case


class ParamsCopyOut(unittest.TestCase):
    def test_control_status_before_side_writes(self):
        source = (KERNEL / "nvidia/rmapi_ioctl_native.rs").read_text()
        tail = source[source.index("        let mut reply_copied = true;"):]
        tail = tail[:tail.index("        if let Some(reply) = build_reply.as_mut()")]
        fixture = Path(__file__).with_name("rmapi_copy_out.rs").read_text()
        run_rust_case(fixture.replace("// IOCTL_TAIL", tail),
                      "rmapi_params_copy_out_order", cfg=("nv_rs_unified",))


if __name__ == "__main__":
    unittest.main()
