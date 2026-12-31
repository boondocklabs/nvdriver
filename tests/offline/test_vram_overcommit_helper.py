#!/usr/bin/env python3
"""Offline unit tests for tools/vram_overcommit.rs."""

from __future__ import annotations

import json
import os
import pathlib
import subprocess
import tempfile
import unittest

REPO = pathlib.Path(__file__).resolve().parents[2]
TOOL_SRC = REPO / "tools" / "vram_overcommit.rs"

# Run the real argument parser, transfer loop, verifier and JSON formatting with
# the existing host memory backend. No CUDA, Vulkan or GL library is opened.
FIXTURE = r"""
#![allow(dead_code)]
use std::{io::{self, BufRead, Write}, process::ExitCode};
struct Instant;
impl Instant {
    fn now() -> Self { Self }
    fn elapsed(&self) -> std::time::Duration {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static STEP: AtomicUsize = AtomicUsize::new(0);
        let ms = if std::env::var("CLOCK_MODE").as_deref() == Ok("mixed") {
            [0, 10, 0, 1, 0, 10][STEP.fetch_add(1, Ordering::Relaxed)]
        } else { 0 };
        std::time::Duration::from_millis(ms)
    }
}
"""


def _strict_json_loads(line: str) -> dict:
    def _reject_constant(token: str) -> None:
        raise ValueError(f"non-finite JSON constant: {token}")

    return json.loads(line, parse_constant=_reject_constant)


class VramOvercommitHelperTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls._tmpdir = tempfile.TemporaryDirectory(prefix="vram_overcommit_rs_test_")
        tmp = pathlib.Path(cls._tmpdir.name)
        source = TOOL_SRC.read_text(encoding="utf-8")
        fake = pathlib.Path(__file__).with_name("vram_overcommit_fixture.rs").read_text()
        program = FIXTURE + source[source.index("const MIB:"):source.index("struct Staging")]
        program += fake[fake.index("struct Fake"):fake.index("fn args(")]
        program += source[source.index("enum Allocation"):source.index("        match opts.api.as_str()")]
        program += """
        if std::env::var_os("CORRUPT_CHUNK").is_some() {
            run::<Fake<8,true>>(&opts, io.0, io.1)
        } else {
            run::<Fake<8,false>>(&opts, io.0, io.1)
        }
"""
        program += source[source.index("    });\n    match result {"):source.index("#[cfg(test)]")]
        src = tmp / "fixture.rs"
        src.write_text(program, encoding="utf-8")
        cls.binary = tmp / "vram_overcommit"
        subprocess.run(["rustc", "--edition=2024", "-O", src, "-o", cls.binary],
                       timeout=60, check=True)

    @classmethod
    def tearDownClass(cls) -> None:
        cls._tmpdir.cleanup()

    def _run_helper(self, args: list[str], extra_env: dict[str, str] | None = None) -> subprocess.CompletedProcess[str]:
        env = os.environ.copy()
        if extra_env:
            env.update(extra_env)
        return subprocess.run(
            [str(self.binary), *args],
            capture_output=True,
            text=True,
            env=env,
            timeout=15,
            check=False,
        )

    def test_zero_duration_clock_emits_finite_json_and_zero_slow_chunks(self) -> None:
        proc = self._run_helper(
            ["cuda", "-c", "2", "-l", "4", "-s", "42", "-u", "42424242424242424242424242424242"],
            extra_env={"CLOCK_MODE": "zero"},
        )
        self.assertEqual(proc.returncode, 0, msg=proc.stderr)
        lines = [line for line in proc.stdout.splitlines() if line.strip()]
        self.assertEqual(len(lines), 2)
        filled = _strict_json_loads(lines[0])
        checked = _strict_json_loads(lines[1])
        self.assertEqual(filled["event"], "filled")
        self.assertEqual(filled["held_mib"], 4)
        self.assertEqual(filled["chunks"], 2)
        self.assertEqual(filled["upload_gbs"], 0.0)
        self.assertEqual(filled["local_min_gbs"], 0.0)
        self.assertEqual(filled["local_max_gbs"], 0.0)
        self.assertEqual(filled["slow_chunks"], 0)
        self.assertEqual(checked["event"], "checked")
        self.assertEqual(checked["bad_chunks"], 0)
        self.assertEqual(checked["download_gbs"], 0.0)

    def test_mixed_zero_and_positive_durations_emit_finite_rates(self) -> None:
        proc = self._run_helper(
            ["cuda", "-c", "2", "-l", "4", "-s", "0x2a"],
            extra_env={"CLOCK_MODE": "mixed"},
        )
        self.assertEqual(proc.returncode, 0, msg=proc.stderr)
        lines = [line for line in proc.stdout.splitlines() if line.strip()]
        self.assertEqual(len(lines), 2)
        filled = _strict_json_loads(lines[0])
        checked = _strict_json_loads(lines[1])
        self.assertGreater(filled["upload_gbs"], 0.0)
        self.assertGreater(filled["local_max_gbs"], 0.0)
        self.assertEqual(filled["local_min_gbs"], filled["local_max_gbs"])
        self.assertEqual(filled["slow_chunks"], 0)
        self.assertEqual(checked["bad_chunks"], 0)
        self.assertGreater(checked["download_gbs"], 0.0)

    def test_invalid_seed_and_size_arguments_exit_2(self) -> None:
        for bad_seed in ("", "-1", "+1", "abc", "12abc", "18446744073709551616", "99999999999999999999999"):
            with self.subTest(seed=bad_seed):
                proc = self._run_helper(["cuda", "-s", bad_seed])
                self.assertEqual(proc.returncode, 2)
                self.assertIn("bad seed:", proc.stderr)

        for ok_seed in ("0", "0x10", "18446744073709551615"):
            with self.subTest(ok_seed=ok_seed):
                proc = self._run_helper(["cuda", "-c", "2", "-l", "2", "-s", ok_seed], extra_env={"CLOCK_MODE": "zero"})
                self.assertEqual(proc.returncode, 0, msg=proc.stderr)

        for flag in ("-c", "-l"):
            for bad_size in ("", "0", "1", "-2", "2abc", "1073741825", "99999999999999999999999"):
                with self.subTest(flag=flag, size=bad_size):
                    proc = self._run_helper(["cuda", flag, bad_size])
                    self.assertEqual(proc.returncode, 2)
                    self.assertIn("bad size:", proc.stderr)

        proc = self._run_helper(["cuda", "-c", "3"])
        self.assertEqual(proc.returncode, 2)

    def test_corrupted_chunk_exits_1_with_bad_chunks_count(self) -> None:
        proc = self._run_helper(
            ["cuda", "-c", "2", "-l", "4"],
            extra_env={"CLOCK_MODE": "zero", "CORRUPT_CHUNK": "1"},
        )
        self.assertEqual(proc.returncode, 1)
        lines = [line for line in proc.stdout.splitlines() if line.strip()]
        self.assertEqual(len(lines), 2)
        checked = _strict_json_loads(lines[1])
        self.assertEqual(checked["bad_chunks"], 1)

    def test_uuid_mismatch_exits_2(self) -> None:
        proc = self._run_helper(["cuda", "-c", "2", "-l", "2", "-u", "ffffffffffffffffffffffffffffffff"])
        self.assertEqual(proc.returncode, 2)
        self.assertIn("GPU mismatch:", proc.stderr)


if __name__ == "__main__":
    unittest.main()
