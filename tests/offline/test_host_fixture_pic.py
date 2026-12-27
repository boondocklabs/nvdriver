"""Regression for #533: Rust fixture objects must link into host PIE tests."""

import os
from pathlib import Path
import platform
import shlex
import shutil
import subprocess
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[2]


class TestHostFixturePic(unittest.TestCase):
    @unittest.skipUnless(platform.system() == "Linux", "Linux compiler regression")
    def test_clock_store_with_non_pie_compiler_default(self):
        linker = shutil.which("cc")
        rustc = shutil.which(os.environ.get("RUSTC", "rustc"))
        if linker is None or rustc is None:
            self.skipTest("requires the system linker driver and rustc (or RUSTC)")

        with tempfile.TemporaryDirectory() as tmp:
            wrapper = Path(tmp) / "cc"
            invoked = Path(tmp) / "linker-invoked"
            # Reproduce a compiler that does not enable PIE by default. Explicit
            # flags from the real build commands follow and can override these.
            wrapper.write_text(
                '#!/bin/sh\n'
                ': > "$NV_RS_TEST_FIXTURE_LINK_MARKER"\n'
                f'exec {shlex.quote(linker)} -fno-pie -no-pie "$@"\n'
            )
            wrapper.chmod(0o755)
            env = dict(os.environ, RUSTC=rustc, NV_RS_TEST_FIXTURE_LINK_MARKER=str(invoked))
            env["PATH"] = tmp + os.pathsep + env.get("PATH", os.defpath)
            result = subprocess.run(
                ["sh", str(ROOT / "tools/test_clock_store.sh")],
                cwd=ROOT,
                env=env,
                capture_output=True,
                text=True,
                check=False,
                timeout=180,
            )
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            self.assertTrue(invoked.is_file(), "Rust did not use the test linker wrapper")


if __name__ == "__main__":
    unittest.main()
