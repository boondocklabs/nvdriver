"""Exercise stock R620 semaphore translation against the native callback policy."""
import unittest

from native_fixture import KERNEL, run_rust_case


class VblankSem(unittest.TestCase):
    def test_command_translation_and_callback(self):
        wire = KERNEL / "nvidia-modeset/nvkms_wire.rs"
        core = (KERNEL.parent / "src/nvidia/src/nvkms/mod.rs").read_text()
        rules = core[core.index("pub const VBLANK_SEM_CONTROL_DATA_SIZE:"):
                     core.index("/// Validates `NVKMS_IOCTL_EXPORT_VRR_SEMAPHORE_SURFACE`")]
        run_rust_case(f'const EINVAL:i32 = -22; #[path="{wire}"] mod wire;\n' + rules + """
fn main() {
    for cmd in 59..=61 {
        assert_eq!(wire::Abi::R620.translate(cmd), Ok(cmd + 2));
        assert_eq!(wire::Abi::R580.translate(cmd), Ok(cmd));
    }
    assert!(vblank_sem_offset_ok(8, 104));
    assert!(!vblank_sem_offset_ok(8, 103));
    assert!(!vblank_sem_offset_ok(1, 104));
    let start = 1u64 << 33;
    assert_eq!(vblank_sem_action(4, 4, 1, start, start), VBLANK_SEM_UPDATE_COUNT);
    assert_eq!(vblank_sem_action(5, 4, 2, start+1, start), VBLANK_SEM_SKIP);
    assert_eq!(vblank_sem_action(5, 4, 2, start+2, start), VBLANK_SEM_RELEASE);
}
""", "modeset_command_translation_and_callback")
