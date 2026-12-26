"""Compile and exercise the native Rust audio implementation on the host."""
import unittest
from pathlib import Path

from native_fixture import KERNEL, run_rust


class ModesetAudioEldTests(unittest.TestCase):
    def test_eld_max_freq_and_modeset_rm_sequence(self):
        fixture = Path(__file__).with_name("native_display") / "audio.rs"
        program = fixture.read_text().replace("../../../kernel-open/", f"{KERNEL}/")
        run_rust(program)

    def test_hdmi_packets_after_modeset_before_audio(self):
        directory = KERNEL / "nvidia-modeset"
        source = (directory / "modeset_hw_commit_native.rs").read_text()
        commit = source[source.index("fn kms_hw_commit_head_native("):]
        steps = ["if needs_modeset &&", "match core_channel(",
                 "if commit.connector_type == HDMI && display.caps.is_gsp_rm != 0",
                 "hdmi::send(", "} else if state.cursor", "audio.update("]
        indices = [commit.index(step) for step in steps]
        self.assertEqual(indices, sorted(indices))
        self.assertEqual(commit.count("hdmi::send("), 1)
        fixture = Path(__file__).with_name("native_display") / "hdmi.rs"
        run_rust(f'#[path = "{directory}/modeset_hdmi.rs"] mod hdmi;\n' + fixture.read_text())
