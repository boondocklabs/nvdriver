import unittest
from native_fixture import KERNEL, run_rust, function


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
""" + "\n".join(constants) + function(src, "detach_window") + src[src.index("fn window_off_methods("):src.index("fn core_usage_bounds(")] + """
struct Caps { window_channel_class: u32 }
struct Display { caps: Caps, control: *mut c_void, room: bool, kicks: std::cell::Cell<u32> }
#[derive(Default)]
struct HeadState { window_off: bool, pending_off: Option<u32> }
struct Stream<'a> { display: &'a Display, control: *mut c_void, put: Box<u32> }
fn window_stream(display: &Display, _: usize) -> Option<Stream<'_>> {
    Some(Stream { display, control: display.control, put: Box::new(1) })
}
impl Stream<'_> {
    fn reserve(&self, bytes:u32) -> bool { assert_eq!(bytes,128); self.display.room }
    fn emit(&self, ops:&[(u32,u32)]) {
        assert_eq!(ops,window_off_methods(self.display.caps.window_channel_class).0);
    }
    fn kickoff(&self) { self.display.kicks.set(self.display.kicks.get()+1); }
}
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
        let mut display = Display { caps: Caps { window_channel_class:class }, control,
            room:false, kicks:std::cell::Cell::new(0) };
        let mut state = HeadState::default();
        detach_window(&display, 0, &mut state);
        assert!(!state.window_off);
        display.room = true;
        regs[addr as usize / 4] = 1;
        detach_window(&display, 0, &mut state);
        assert!(state.window_off);
        assert_eq!(state.pending_off,Some(1));
        assert_eq!(bindings::WAITS.swap(0,Relaxed),500);
        regs[addr as usize / 4] = 0;
        detach_window(&display, 0, &mut state);
        assert_eq!(state.pending_off,None);
        assert_eq!(display.kicks.get(),1);
    }
}
""")


if __name__ == "__main__":
    unittest.main()
