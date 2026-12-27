"""Check kernel fence ordering with both Linux sequence APIs."""
import unittest

from native_fixture import KERNEL, function, run_rust_case


class FenceSequence(unittest.TestCase):
    def test_wait_value_order(self):
        src = (KERNEL / "nvidia-drm/drm_fence_native.rs").read_text()
        self.assertIn("setup(ctx, target,", function(src, "create_semsurf_fence"))
        self.assertIn("setup(ctx, u64::from(threshold),", function(src, "create_prime_fence"))
        program = r"""
struct Fence { base: (u64,u64), lock: u32 }
static FENCE_OPS: (u32,) = (0,);
mod b {
    #[cfg(nv_rs_dma_fence_init64)]
    pub use self::init as dma_fence_init64;
    #[cfg(not(nv_rs_dma_fence_init64))]
    pub use self::init as dma_fence_init;
    pub unsafe fn init(base:*mut (u64,u64), _ops:*const u32, _lock:*mut u32, ctx:u64, seq:u64) {
        unsafe { *base = (ctx, seq) };
    }
}
unsafe """ + function(src, "init_fence") + """
fn main() {
    let mut fence = Fence { base:(0,0), lock:0 };
    for target in [1u64 << 44, 7, 0, 7, u64::MAX] {
        unsafe { init_fence(&mut fence, 42, target) };
        assert_eq!(fence.base, (42, target));
    }
}
"""
        for cfg in [(), ("nv_rs_dma_fence_init64",)]:
            run_rust_case(program, f"drm_fence_seqno ({cfg or 'default'})", cfg=cfg)

    def test_forced_and_expired_fences(self):
        src = (KERNEL / "nvidia-drm/drm_fence_native.rs").read_text()
        self.assertIn("Force::Expired", function(src, "timeout_work"))
        for name in ("cancel_context", "create_prime_fence", "create_semsurf_fence"):
            self.assertIn("Force::Canceled", function(src, name))
        program = r"""
use std::{ffi::c_void, ptr};
const ETIMEDOUT:i32 = -110;
const ECANCELED:i32 = -125;
const ENODEV:i32 = -19;
const EALREADY:i32 = -114;
struct Base { context:u64, seqno:u64 }
struct Fence {
    base:Base, lock:(), sem_index:u64, wait_value:u64, timeout_ms:u32,
    semsurf:*mut i32, waiter:*mut c_void, done:bool, timeout_armed:bool,
    timeout_work:(), refs:u32,
}
struct IrqGuard;
impl IrqGuard { fn lock(_: *mut ()) -> Self { Self } }
struct Ops {
    semsurf_cancel_waiter:fn(*mut i32, *mut c_void)->bool,
    semsurf_read:fn(*mut i32, u64, &mut u64)->i32,
}
fn ops()->Ops {
    Ops {
        semsurf_cancel_waiter: |_,_| true,
        semsurf_read: |status,index,held| {
            assert_eq!(index, 37);
            println!("read");
            *held = 41;
            unsafe { *status }
        }
    }
}
mod b {
    pub fn __printk_ratelimit(_: *const u8) -> i32 { 1 }
    pub fn cancel_delayed_work(_: *mut ()) -> bool { false }
}
mod kernel { pub use std::print as pr_warn; }
#[derive(Debug)]
enum Sem { FenceSignal, FenceTimeout }
mod trace {
    pub fn semsurf(event:super::Sem, ctx:u64, slot:u64, target:u64, arg:u64, status:i32) {
        assert_eq!((ctx,slot,target), (79,37,1u64 << 44));
        println!("{event:?} {arg} {status}");
    }
    pub fn timeout(error:i64, ms:u32) { println!("budget {error} {ms}"); }
}
fn signal_once(_: *mut Fence, error:i32) { println!("signal {error}"); }
fn fence_put(fence:*mut Fence) { unsafe { (*fence).refs -= 1; } }
"""
        program += src[src.index("unsafe fn report_timeout"):src.index('unsafe extern "C" fn timeout_work(')]
        for name in ("trace_fence", "force_complete", "waiter_fired"):
            program += "\nunsafe " + function(src, name)
        program += r"""
fn main() {
    for (reason,mut status) in [
        (Force::Canceled,0), (Force::Expired,0), (Force::Expired,-16), (Force::Removed,0),
    ] {
        let mut f = Fence {
            base:Base { context:79, seqno:17 }, lock:(), sem_index:37, wait_value:1u64 << 44,
            timeout_ms:123, semsurf:&mut status, waiter:ptr::dangling_mut(),
            done:false, timeout_armed:true, timeout_work:(), refs:2,
        };
        unsafe { force_complete(&mut f, reason) };
        assert!(f.done && f.waiter.is_null());
        assert_eq!(f.refs, 0);
        // A worker losing the race drops only its reference, without a second signal or read.
        f.refs = 1;
        unsafe { force_complete(&mut f, Force::Expired) };
        assert_eq!(f.refs, 0);
        f.refs = 1;
        unsafe { waiter_fired(ptr::from_mut(&mut f).cast(), ENODEV) };
        assert_eq!(f.refs, 0);
    }
}
"""
        lines = run_rust_case(program, "drm_fence_seqno (forced and expired)").splitlines()
        self.assertEqual(lines[:3], ["signal -110", "FenceSignal 17 -125", "FenceSignal 17 -114"])
        self.assertEqual(lines[15:], ["signal -19", "FenceSignal 17 -19", "FenceSignal 17 -114"])
        for start, expected, held in [(3, "41 -110", "41"), (9, "0 -16", "unknown")]:
            self.assertEqual(lines[start:start + 3], ["signal -110", "read", "FenceTimeout " + expected])
            self.assertIn("holds " + held + ")", lines[start + 3])
            self.assertEqual(lines[start + 4:start + 6], ["budget -110 123", "FenceSignal 17 -114"])
