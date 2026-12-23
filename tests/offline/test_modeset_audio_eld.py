"""Compile and exercise the native Rust audio implementation on the host."""
import unittest
from pathlib import Path

from native_fixture import KERNEL, run_rust


class ModesetAudioEldTests(unittest.TestCase):
    def test_eld_max_freq_and_modeset_rm_sequence(self):
        fixture = Path(__file__).with_name("native_display") / "audio.rs"
        program = fixture.read_text().replace("../../../kernel-open/", f"{KERNEL}/")
        run_rust(program)
