"""NVKMS parity follows the native command handlers and shared protocol definitions."""
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "tools"))
import build_parity_ledger as ledger  # noqa: E402


class ModesetParity(unittest.TestCase):
    def test_release_specific_native_handlers(self):
        # 580 paramsSize values. The ELF reader is tested separately in test_ledger_integrity.
        sizes = [0] * 66
        sizes[5:10] = [92, 37160, 720, 640, 171936]
        sizes[15:17] = [3112, 20]
        sizes[33] = 8
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp)
            (path / "nvidia-modeset.ko").touch()
            with patch.object(ledger, "nvkms_param_sizes", return_value=sizes):
                rows = ledger.audit_nvkms(path, path)
        for index in (5, 6, 7, 8, 16, 33):
            self.assertEqual(rows[index]["status"], "PORTED")
            self.assertIn("nvkms/protocol.rs", rows[index]["rust_location"])
        for index in (9, 15):
            self.assertEqual(rows[index]["status"], "PARTIAL")
        self.assertEqual(rows[0]["status"], "MISSING")
