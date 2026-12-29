# SPDX-License-Identifier: MIT
"""Duplicate active names are ambiguous, including identical descriptors."""
import runpy
import sys
from unittest.mock import patch
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest


class DrmIoctlTableTests(unittest.TestCase):
    def test_only_active_duplicate_registrations_fail(self):
        source = Path(__file__).resolve().parents[2] / "tools/check_drm_ioctl_abi.py"
        with patch.object(sys, "path", [str(source.parent), *sys.path]):
            read = runpy.run_path(str(source))["read_rust_ioctl_table"]
        entry = 'ioctl!(0x01, Read, 8, Render, c"NVIDIA_EXAMPLE", handler),'
        with TemporaryDirectory() as tmp:
            table = Path(tmp) / "table.rs"
            read.__globals__["RS_DRM_IOCTLS_RS"] = table
            table.write_text(f"{entry}\n// {entry}\n/* {entry} */\n")
            self.assertEqual(read(), {"EXAMPLE": (1, "Read", 8, "Render")})
            table.write_text(f"{entry}\n{entry}\n")
            with self.assertRaisesRegex(ValueError, "Duplicate DRM ioctl descriptor EXAMPLE"):
                read()
