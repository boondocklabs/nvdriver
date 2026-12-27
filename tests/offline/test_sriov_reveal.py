"""Check the typed GA10x SR-IOV policy used by the Rust fork.

The production module does not install SR-IOV ftrace hooks. This host test uses
a simulated PCI function and never registers hooks or changes PCI configuration.
"""
from pathlib import Path
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]


class SriovRevealAdapterTests(unittest.TestCase):
    def test_sriov_pci_config_policy(self):
        with tempfile.TemporaryDirectory() as directory:
            abi = Path(directory) / "libnv_rs_abi.rlib"
            exe = Path(directory) / "sriov_reveal"
            subprocess.run(["rustc", "--edition=2021", "--crate-name=nv_rs_abi",
                            "--crate-type=rlib", ROOT / "src/common/abi/src/lib.rs", "-o", abi],
                           check=True, timeout=60)
            subprocess.run(["rustc", "--edition=2021", "--test", "--extern", f"nv_rs_abi={abi}",
                            Path(__file__).with_suffix(".rs"), "-o", exe], check=True, timeout=60)
            subprocess.run([exe], check=True, timeout=15)


if __name__ == "__main__":
    unittest.main()
