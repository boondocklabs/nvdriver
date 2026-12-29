"""Verify the time conversion report using Rust snapshots and an optional synthetic C reference."""
import hashlib
import json
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "tools"))
import check_system_time_source as systime


class SystemTimeSourceTests(unittest.TestCase):
    def test_missing_original_is_rejected(self):
        with mock.patch.dict(systime.os.environ, {}, clear=True), mock.patch.object(
            Path, "is_file", return_value=False
        ):
            with self.assertRaisesRegex(SystemExit, "Unable to locate nvidia/os-interface.c"):
                systime.resolve_original_os_interface()

    def test_report_hashes_the_source_used_for_comparison(self):
        conversion = """
            struct timespec64 now;
            ktime_get_real_ts64(&now);
            *s = (u32)now.tv_sec;
            *us = (u32)(now.tv_nsec / NSEC_PER_USEC);
        """
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            original = root / "os-interface.c"
            replacement = root / "clock_native.rs"
            fixture = root / "fixture.rs"
            replacement.write_bytes(systime.REPLACEMENT.read_bytes())
            fixture.write_bytes(systime.FIXTURE.read_bytes())
            original.write_text(
                "NV_STATUS NV_API_CALL os_get_system_time(u32 *s, u32 *us) {"
                + conversion + "return NV_OK; }"
            )
            paths = (replacement, fixture, original)
            expected = {str(p): hashlib.sha256(p.read_bytes()).hexdigest() for p in paths}
            report_path = root / "reports/system-time-source.json"
            run = systime.subprocess.run

            def mutate_before_compile(*args, **kwargs):
                # The C build precedes rustc. A second read of either Rust
                # file will now fail compilation or disagree with the report.
                for path in paths:
                    path.write_text("changed after the snapshot")
                return run(*args, **kwargs)

            with (
                mock.patch.object(systime, "REPLACEMENT", replacement),
                mock.patch.object(systime, "FIXTURE", fixture),
                mock.patch.object(systime, "resolve_original_os_interface", return_value=original),
                mock.patch.object(systime.subprocess, "run", side_effect=mutate_before_compile),
            ):
                systime.main(["--reference-c", "--report", str(report_path)])
            report = json.loads(report_path.read_text())
            self.assertEqual(report["cases"], 35)
            self.assertTrue(report["original_c_checked"])
            self.assertEqual(report["source_sha256"], expected)

    def test_rust_only_report_needs_no_original(self):
        with tempfile.TemporaryDirectory() as directory:
            report_path = Path(directory) / "report.json"
            with mock.patch.object(systime, "resolve_original_os_interface") as resolve:
                systime.main(["--report", str(report_path)])
                resolve.assert_not_called()
            report = json.loads(report_path.read_text())
            self.assertEqual(report["cases"], 35)
            self.assertFalse(report["original_c_checked"])
            self.assertEqual(set(report["source_sha256"]), {str(systime.REPLACEMENT), str(systime.FIXTURE)})
