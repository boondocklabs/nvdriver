import unittest
from native_fixture import KERNEL, run_rust


class WindowOff(unittest.TestCase):
    def test_release_and_latch(self):
        src = (KERNEL / "nvidia-modeset/modeset_hw_commit_native.rs").read_text()
        constants = [line for line in src.splitlines() if line.startswith("const WIN_")]
        run_rust("""
#![allow(dead_code)]
use core::ffi::c_void;
fn wait_idle(_: *mut c_void, put: u32) -> bool { put == 1 }
mod bindings {
    use core::sync::atomic::{AtomicUsize, Ordering::Relaxed};
    pub static WAITS: AtomicUsize = AtomicUsize::new(0);
    pub const TASK_UNINTERRUPTIBLE: u32 = 2;
    pub unsafe fn readl(ptr: *mut super::c_void) -> u32 { unsafe { *ptr.cast::<u32>() } }
    pub unsafe fn usleep_range_state(min: u32, max: u32, state: u32) {
        assert_eq!((min,max,state), (200,500,2));
        WAITS.fetch_add(1,Relaxed);
    }
}
""" + "\n".join(constants) + src[src.index("fn window_off_methods("):src.index("fn core_usage_bounds(")] + """
fn main() {
    use core::sync::atomic::Ordering::Relaxed;
    for (class, hi, lo, offset) in [(0xc67e,0x240,0x260,0xa40), (0xc97e,0x658,0x670,0xe70)] {
        let (methods,addr) = window_off_methods(class);
        assert_eq!(methods, [(hi,0),(lo,0),(0x200,1)]);
        assert_eq!(addr,offset);
        let mut regs = [1u32;1024];
        let control = regs.as_mut_ptr().cast();
        let wait = |put,armed| WindowWait { control, put, armed }.complete();
        assert!(!wait(0,Some(addr)));
        assert!(wait(1,None));
        assert_eq!(bindings::WAITS.load(Relaxed),0);
        let mut pending = Some(1);
        let retry = WindowWait { control, put: 1, armed: Some(addr) };
        if retry.complete() { retry.confirm(&mut pending); }
        assert_eq!(pending, Some(1));
        assert_eq!(bindings::WAITS.swap(0,Relaxed),500);
        regs[addr as usize / 4] = 0;
        assert!(retry.complete());
        retry.confirm(&mut pending);
        assert_eq!(pending,None);
        pending = Some(2);
        retry.confirm(&mut pending);
        assert_eq!(pending,Some(2));
    }
}
""")


if __name__ == "__main__":
    unittest.main()
