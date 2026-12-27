"""Exercise native ROM allocation and the volatile owned-buffer copy."""
import unittest

from native_fixture import KERNEL, function, run_rust
from timer_thread_fixture import exercise


class RomBufferAndMemoryCopyHostTests(unittest.TestCase):
    def test_rom_buffer_and_memory_copy(self):
        exercise("rom_buffer")
        src = (KERNEL / "nvidia/gpu_owner_native.rs").read_text()
        run_rust("use core::ffi::c_void; unsafe " + function(src, "nv_rs_copy_owned") + """
fn main() {
    let src: [u8; 16] = core::array::from_fn(|i| i as u8 + 16);
    let mut dst = [0xaa_u8; 20];
    for length in 0..=16 {
        unsafe { nv_rs_copy_owned(dst.as_mut_ptr().add(2).cast(), src.as_ptr().cast(), length) };
        assert_eq!(&dst[..2], &[0xaa; 2]);
        assert_eq!(&dst[2..2+length], &src[..length]);
        assert!(dst[2+length..].iter().all(|&v| v==0xaa));
    }
}
""")


if __name__ == "__main__":
    unittest.main()
