"""Check the native RDMA module's enable gate and opaque BAR1 forwarding."""
import unittest

from native_fixture import KERNEL, function, run_rust


class PeermemShimHostTests(unittest.TestCase):
    def test_peermem_shim_behavior(self):
        src = (KERNEL / "nvidia-peermem/peermem.rs").read_text()
        program = "\n".join("unsafe " + function(src, "nv_rs_peermem_" + name + "_bar1")
                            for name in ("acquire", "release"))
        run_rust(program + """
use core::ffi::{c_int,c_void};
use core::ptr;
mod kernel { pub mod bindings { pub const EPERM:u32=1; } }
mod module_parameters {
    pub struct Param;
    #[allow(non_upper_case_globals)]
    pub static peer_mem_enable:Param=Param;
    impl Param { pub fn value(&self)->bool { unsafe {super::ENABLED} } }
}
static mut ENABLED:bool=false;
unsafe fn nv_rs_p2p_get_pages(p:*mut c_void, offset:u64, length:u64, out:*mut *mut c_void)->i32 {
    assert_eq!((p.addr(),offset,length),(0x1234,1<<48,1<<39));
    unsafe { out.write(ptr::without_provenance_mut(0x5678)); }
    -7
}
unsafe fn nv_rs_p2p_put_pages(pt:*mut c_void)->i32 { assert_eq!(pt.addr(),0x5678); -9 }
fn main() {
    let mut out=ptr::null_mut();
    unsafe {
        assert_eq!(nv_rs_peermem_acquire_bar1(ptr::null_mut(),0,0,&mut out),-1);
        assert!(out.is_null());
        ENABLED=true;
        assert_eq!(nv_rs_peermem_acquire_bar1(ptr::without_provenance_mut(0x1234),1<<48,1<<39,&mut out),-7);
        ENABLED=false;
        assert_eq!(nv_rs_peermem_release_bar1(out),-9);
    }
}
""")


if __name__ == "__main__":
    unittest.main()
