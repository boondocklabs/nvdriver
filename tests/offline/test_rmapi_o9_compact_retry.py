# SPDX-License-Identifier: MIT
import unittest
from native_fixture import KERNEL, run_rust


class CompactRetry(unittest.TestCase):
    def test_o9_compact_retry_state_machine(self):
        src = (KERNEL / "nvidia/rmapi_pages.rs").read_text()
        start = src.index("const ALLOC_FLAGS:")
        retry = src[start:src.index("\n}", src.index("fn fresh_pages", start)) + 2]
        start = src.index("let mut max_order =")
        loop = src[start:src.index("\n        }\n        Ok(())", start)]
        run_rust("""
mod b {
    #[allow(non_camel_case_types)]
    pub type gfp_t=u32;
    pub const GFP_KERNEL_ACCOUNT:u32=1;
    pub const __GFP_ZERO:u32=2;
    pub const __GFP_NOWARN:u32=4;
    pub const ___GFP_NORETRY_BIT:u32=3;
    pub const ___GFP_RETRY_MAYFAIL_BIT:u32=4;
    pub const MAX_PAGE_ORDER:u32=10;
    pub static mut COMPACTIONS:u32=0;
    pub static mut SUCCEED:bool=false;
    static mut PAGES:[u8;512]=[0;512];
    pub unsafe fn alloc_pages_noprof(flags:u32,order:u32)->*mut u8 {
        unsafe {
            assert_eq!(flags & 3,3);
            if order==9 && flags & 16!=0 {
                COMPACTIONS+=1;
                if !SUCCEED {return std::ptr::null_mut();}
            } else if order==9 {return std::ptr::null_mut();}
            &raw mut PAGES[0]
        }
    }
    pub unsafe fn split_page(_: *mut u8,_:u32){}
}
const NO_MEMORY:u32=1;
""" + retry + """
struct Allocation { initialized: usize }
impl Allocation {
    fn push(&mut self, _: *mut u8){self.initialized+=1;}
    fn fill(&mut self,count:usize)->Result<(),u32>{
""" + loop + """
        Ok(())
    }
}
fn main() {
    for order in [0,4,8,9] {
        let mut attempts=Vec::new();
        fresh_pages(order,|f|{attempts.push(f);Some(1)}).unwrap();
        assert_eq!(attempts, [if order==0 {3} else {15}]);
        attempts.clear();
        assert!(fresh_pages::<()>(order,|f|{attempts.push(f);None}).is_none());
        if order==9 {assert_eq!(attempts,[15,23]);} else {assert_eq!(attempts.len(),1);}
    }
    for succeed in [true,false] {
        unsafe {b::COMPACTIONS=0; b::SUCCEED=succeed;}
        let mut alloc=Allocation{initialized:12};
        alloc.fill(12+3*512+1).unwrap();
        assert_eq!(alloc.initialized,1549);
        assert_eq!(unsafe {b::COMPACTIONS},if succeed {3} else {1});
    }
}
""")
