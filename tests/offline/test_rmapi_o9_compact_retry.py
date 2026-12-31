# SPDX-License-Identifier: MIT
import unittest
from native_fixture import KERNEL, function, run_rust_case


class CompactRetry(unittest.TestCase):
    def test_o9_compact_retry_state_machine(self):
        src = (KERNEL / "nvidia/rmapi_pages.rs").read_text()
        start = src.index("const ALLOC_FLAGS:")
        retry = src[start:src.index("\n}", src.index("fn fresh_pages", start)) + 2]
        start = src.index("    fn allocate(&mut self")
        loop = src[start:src.index("    fn leak_pages", start)]
        run_rust_case("""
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
    static mut PAGES:[u8;2048]=[0;2048];
    pub static mut BUDGET:usize=2048;
    pub unsafe fn __free_pages(_: *mut u8, order:u32) {
        unsafe { BUDGET += 1 << order; }
    }
    pub unsafe fn alloc_pages_noprof(flags:u32,order:u32)->*mut u8 {
        unsafe {
            assert_eq!(flags & 3,3);
            if order==9 && flags & 16!=0 {
                COMPACTIONS+=1;
                if !SUCCEED {return std::ptr::null_mut();}
            } else if order==9 {return std::ptr::null_mut();}
            if order == 0 { assert_eq!(flags,23); }
            if BUDGET < 1<<order { return std::ptr::null_mut(); }
            BUDGET -= 1<<order;
            &raw mut PAGES[BUDGET]
        }
    }
    pub unsafe fn split_page(_: *mut u8,_:u32){}
}
const NO_MEMORY:u32=1;
""" + retry + function(src, "gpu_page_order") + """
static mut POOL:usize=0;
fn pooled_pages()->u64 { unsafe { POOL as u64 } }
struct Allocation { initialized:usize, slots:[*mut u8;2048] }
impl Allocation {
    fn pages(&mut self)->*mut *mut u8 { self.slots.as_mut_ptr() }
    fn push(&mut self, page:*mut u8){self.slots[self.initialized]=page;self.initialized+=1;}
    fn scrub_range(&self, start:usize,end:usize){assert!(start<=end && end<=self.initialized);}
    fn take_tail(&mut self,count:usize)->(usize,usize) {
        let start=self.initialized;
        unsafe {
            while count-self.initialized>=256 && POOL>=256 {
                for i in 0..256 {self.push((POOL+i) as *mut u8);}
                POOL-=256;
            }
        }
        (self.initialized-start,0)
    }
""" + loop + """
}
fn new()->Allocation {Allocation{initialized:0,slots:[std::ptr::null_mut();2048]}}
fn main() {
    assert_eq!(gpu_page_order(16,65536,4096),Some(4));
    assert_eq!(gpu_page_order(15,65536,4096),None);
    assert_eq!(gpu_page_order(32,12288,4096),None);
    assert_eq!(gpu_page_order(512,2<<20,4096),Some(9));
    assert_eq!(gpu_page_order(1024,4<<20,4096),None);
    assert_eq!(gpu_page_order(512,2<<20,65536),None);
    assert_eq!(gpu_page_order(1,65536,65536),Some(0));
    let mut large=new();
    large.allocate_aligned(48,4).unwrap();
    assert_eq!(large.initialized,48);
    for run in large.slots[..48].chunks_exact(16) {
        assert_eq!(run[0].wrapping_add(15),run[15]);
    }
    unsafe {b::BUDGET=23;}
    let mut partial=new();
    assert_eq!(partial.allocate_aligned(32,4),Err(NO_MEMORY));
    assert_eq!(partial.initialized,16);
    for order in [0,4,8,9] {
        let mut attempts=Vec::new();
        fresh_pages(order,|f|{attempts.push(f);Some(1)}).unwrap();
        assert_eq!(attempts, [if order==0 {23} else {15}]);
        attempts.clear();
        assert!(fresh_pages::<()>(order,|f|{attempts.push(f);None}).is_none());
        if order==9 {assert_eq!(attempts,[15,23]);} else {assert_eq!(attempts.len(),1);}
    }
    for succeed in [true,false] {
        unsafe {b::COMPACTIONS=0; b::SUCCEED=succeed;b::BUDGET=2048;}
        let mut alloc=new();
        alloc.allocate(1537,false,true).unwrap();
        assert_eq!(alloc.initialized,1537);
        assert_eq!(unsafe {b::COMPACTIONS},if succeed {3} else {1});
    }
    for (budget,pool,expected) in [(512,512,Ok((512,0))),(520,512,Ok((512,0))),
            (528,512,Ok((0,0))),(512,0,Err(NO_MEMORY)),(16,512,Ok((512,0)))] {
        unsafe {b::BUDGET=budget;b::SUCCEED=true;POOL=pool;}
        let mut a=new();
        assert_eq!(a.allocate(528,false,true),expected);
        if expected.is_ok(){
            assert_eq!(a.initialized,528);
            let mut owned=a.slots[..528].to_vec();
            owned.sort();owned.dedup();assert_eq!(owned.len(),528);
            assert_eq!(unsafe { b::BUDGET+POOL },budget+pool-528);
        }
    }
}
""", "rmapi_o9_compact_retry")
