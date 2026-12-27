"""Run native diagnostic lifecycle, ioctl and retry logic with mock Linux services."""
from pathlib import Path
import unittest

from native_fixture import KERNEL, run_rust


class DiagnosticModuleHostTests(unittest.TestCase):
    def test_diagnostic_module_behavior(self):
        native = KERNEL / "nvidia"
        source = (native / "diagnostic_native.rs").read_text()
        constants = source[source.index("const EINVAL"):source.index('unsafe extern "C" {')]
        body = source[source.index("struct Buffer("):source.index("// Keep the entry points")]
        # Do not put Linux sections into a userspace image. Linux's variadic
        # printk is the sole operation here needing a substitute macro.
        body = "\n".join(line for line in body.splitlines()
                         if not line.startswith(("#[link_section", "#[no_mangle]")))
        body = body.replace("bindings::_printk(", "printk!(")
        fixture = Path(__file__).with_suffix(".rs").read_text().replace("NATIVE_PATH", str(native))
        run_rust(fixture + constants + body, cfg=("CONFIG_COMPAT",))


if __name__ == "__main__":
    unittest.main()
