# SPDX-License-Identifier: MIT
"""Drive the native ACPI module, including its real notification and worker callbacks."""
from pathlib import Path
import unittest

from native_fixture import KERNEL, run_rust_case


class AcpiPowerAdapterHostTests(unittest.TestCase):
    def run_adapter(self, enabled):
        source = (KERNEL / "nvidia/acpi_power_native.rs").read_text()
        # Test the x86 ACPI path on non-x86 builders as well. The fixture uses
        # edition 2024 while the kernel builds its no_mangle exports as 2021.
        source = source.replace('target_arch = "x86_64"', "mock_x86")
        source = source.replace("#[no_mangle]", "#[unsafe(no_mangle)]")
        fixture = Path(__file__).with_suffix(".rs").read_text()
        cfg = ("mock_x86", "nv_rs_unified") + (("CONFIG_ACPI",) if enabled else ())
        run_rust_case(fixture.replace("// ACPI_MODULE", source), "acpi_power", cfg=cfg)

    def test_acpi_power_adapter_enabled(self):
        self.run_adapter(True)

    def test_acpi_power_adapter_disabled_stubs(self):
        self.run_adapter(False)
