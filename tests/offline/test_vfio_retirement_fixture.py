"""Compile the driver's native VFIO retirement logic with and without IOMMUFD."""
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

FIXTURE = Path(__file__).resolve().parents[1] / "vfio-retirement-mock/retirement_fixture.rs"


class VfioRetirementFixtureTests(unittest.TestCase):
    def _run_fixture(self, iommufd):
        with tempfile.TemporaryDirectory() as tmpdir:
            binary = Path(tmpdir) / "vfio_retirement_fixture"
            cmd = [os.environ.get("RUSTC") or "rustc", "--test", "-D", "warnings", "--edition=2024"]
            if iommufd:
                cmd.extend(["--cfg", "CONFIG_IOMMUFD"])
            subprocess.run([*cmd, FIXTURE, "-o", binary], check=True, timeout=30)
            subprocess.run([binary, "--quiet"], check=True, timeout=10)

    def test_retirement_fixture_iommufd_enabled(self):
        self._run_fixture(True)

    def test_retirement_fixture_iommufd_disabled(self):
        self._run_fixture(False)


if __name__ == "__main__":
    unittest.main()
