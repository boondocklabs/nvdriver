"""Compile and exercise the native Rust route implementation on the host."""
import unittest
from pathlib import Path

from native_fixture import KERNEL, run_rust_case, function


class RouteTests(unittest.TestCase):
    def test_boot_route(self):
        fixture = Path(__file__).with_name("native_display") / "route.rs"
        program = fixture.read_text().replace("../../../kernel-open/", f"{KERNEL}/")
        drm = (KERNEL / "nvidia-drm/drm_atomic_native.rs").read_text()
        program += function(drm, "boot_topology_valid")
        core = (KERNEL / "nvidia-modeset/modeset_hw_commit_native.rs").read_text()
        program += function(core, "detach_sor")
        program += "\nimpl Display {\n"
        for name in ("detach_firmware", "restore_firmware"):
            program += function(core, name, "    ") + "\n"
        run_rust_case(program + "}", "ca7d_route")
