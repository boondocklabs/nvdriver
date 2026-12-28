"""Validate every entry in a multi-head flip across the supported NVKMS releases."""
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "offline"))
from native_fixture import KERNEL, function, run_rust_case  # noqa: E402


class FlipHeadTests(unittest.TestCase):
    def test_every_entry_is_checked(self):
        root = KERNEL / "nvidia-modeset"
        controls = (root / "nvkms_display_controls_native.rs").read_text()
        run_rust_case(f'''#![allow(dead_code)]
#[path="{root}/nvkms_wire.rs"] mod wire;
''' + r'''
use wire::Abi;
type Status = Result<(), i32>;
const EINVAL:i32 = -22;
mod controls {
    use super::*;
    pub(super) ''' + function(controls, "validate_flip_heads") + r'''
}
fn main() {
    for abi in [Abi::R580, Abi::R615, Abi::R620] {
        let size = abi.flip_head_size() as usize;
        let mut array = vec![0; 3*size];
        let offset = if abi == Abi::R620 { 0 } else { 4 };
        for (record, head) in array.chunks_exact_mut(size).zip([2u32,0,3]) {
            if abi == Abi::R620 { record[4] = 7; }
            record[offset..offset+4].copy_from_slice(&head.to_ne_bytes());
        }
        assert_eq!(controls::validate_flip_heads(&array, 4, abi), Ok(()));
        assert_eq!(controls::validate_flip_heads(&array, 3, abi), Err(EINVAL));
        if abi != Abi::R620 {
            array[2*size] = 1;
            assert_eq!(controls::validate_flip_heads(&array, 4, abi), Err(EINVAL));
            array[2*size] = 0;
        }
        for head in [2u32,4,u32::MAX] {
            let at = 2*size+offset;
            array[at..at+4].copy_from_slice(&head.to_ne_bytes());
            assert_eq!(controls::validate_flip_heads(&array, 4, abi), Err(EINVAL));
            assert_eq!(controls::validate_flip_heads(&array[..2*size], 4, abi), Ok(()));
        }
    }
}
''', "nvkms_flip_heads")


if __name__ == "__main__":
    unittest.main()
