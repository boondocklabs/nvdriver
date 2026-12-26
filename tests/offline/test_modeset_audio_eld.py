"""Compile and exercise the native Rust audio implementation on the host."""
import unittest
from pathlib import Path

from native_fixture import KERNEL, run_rust_case


class ModesetAudioEldTests(unittest.TestCase):
    def test_eld_max_freq_and_modeset_rm_sequence(self):
        fixture = Path(__file__).with_name("native_display") / "audio.rs"
        program = fixture.read_text().replace("../../../kernel-open/", f"{KERNEL}/")
        run_rust_case(program, "modeset_eld_max_freq_and_modeset_rm_sequence")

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
        run_rust_case(f'#[path = "{directory}/modeset_hdmi.rs"] mod hdmi;\n' + fixture.read_text(), "modeset_hdmi_packets_after_modeset_before_audio")

    def test_core_update_precedes_gsp_dp_audio_and_hdmi_packets(self):
        source = (KERNEL / "nvidia-modeset/modeset_hw_commit_native.rs").read_text()
        core = source.split("fn core_channel(", 1)[1].split("\n}", 1)[0]
        steps = ["stream.kickoff();", "if needs_core_idle(display.caps.is_gsp_rm != 0, "
                 "commit.connector_type, commit.audio_eld[0] != 0)",
                 "wait_idle(stream.control, *stream.put)", "Ok(sor)"]
        order = [core.index(step) for step in steps]
        self.assertEqual(order, sorted(order))
        policy = source[source.index("fn needs_core_idle("):source.index("fn core_channel(")]
        run_rust_case(policy + """
const HDMI: u32 = 2;
const DP: u32 = 1;
fn main() {
    for eld in [true, false] {
        assert!(needs_core_idle(true, HDMI, eld));
        assert_eq!(needs_core_idle(true, DP, eld), eld);
        assert!(!needs_core_idle(true, 99, eld));
        assert!(!needs_core_idle(false, HDMI, eld));
        assert!(!needs_core_idle(false, DP, eld));
    }
}
""", "modeset_core_update_precedes_gsp_dp_audio_and_hdmi_packets")
