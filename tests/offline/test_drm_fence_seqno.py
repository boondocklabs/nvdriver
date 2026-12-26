"""Check kernel fence ordering with both Linux sequence APIs."""
import unittest

from native_fixture import KERNEL, function, run_rust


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
            run_rust(program, cfg=cfg)
