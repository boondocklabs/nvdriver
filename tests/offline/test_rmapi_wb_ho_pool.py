"""Run the production Rust page pool against instrumented Linux page/lock stand-ins."""
from pathlib import Path
import unittest

from native_fixture import KERNEL, run_rust_case


class HighOrderPool(unittest.TestCase):
    def test_ownership_and_reclaim(self):
        program = Path(__file__).with_name("wb_pool.rs").read_text()
        for cfg in ((), ("nv_rs_wb_accounting",), ("nv_rs_wb_accounting", "CONFIG_NUMA")):
            with self.subTest(cfg=cfg):
                run_rust_case(program.replace("../../kernel-open/", f"{KERNEL}/"),
                              f"rmapi_wb_ho_pool:{self._testMethodName} {cfg}", cfg=cfg)

    def test_admission_rollback_and_scrub(self):
        source = (KERNEL / "nvidia/rmapi_pages.rs").read_text()
        guard = source[source.index("pub(super) struct Reservation"):source.index("struct NewAllocation")]
        scrub = source[source.index("    fn scrub_range"):source.index("    fn allocate(&mut self")]
        run_rust_case(r"""
use std::{ptr,mem};
use std::sync::atomic::{AtomicBool,AtomicU64,Ordering::*};
const NO_MEMORY:u32=81;
const PAGE_SIZE:usize=4096;
static LOCKED:AtomicBool=AtomicBool::new(false);
static RESERVED:AtomicU64=AtomicU64::new(0);
static POOL:AtomicU64=AtomicU64::new(64);
struct AllocLock;
impl AllocLock{
    fn lock()->Self {assert!(!LOCKED.swap(true,Relaxed));Self}
}
impl Drop for AllocLock{fn drop(&mut self){assert!(LOCKED.swap(false,Relaxed))}}
fn pooled_pages()->u64{POOL.load(Relaxed)}
fn trim_budget(target:u64){assert!(!LOCKED.load(Relaxed));POOL.store(target,Relaxed);}
fn nv_rs_rmapi_total_max_pages()->u64{128}
fn nv_rs_rmapi_memory_max_pages()->u64{128}
unsafe fn nv_rs_alloc_reg_reserve(n:u64,_:bool,reuse:bool,p:u64,t:u64,_:u64)->bool {
    assert!(LOCKED.load(Relaxed)&&!reuse);
    if RESERVED.load(Relaxed)+n+p>t{return false}
    RESERVED.fetch_add(n,Relaxed);true
}
unsafe fn nv_rs_alloc_reg_unreserve(n:u64,_:bool){
    assert!(LOCKED.load(Relaxed));
    assert!(RESERVED.fetch_sub(n,Relaxed)>=n);
}
unsafe fn nv_rs_alloc_reg_pool_trim_target_fresh(n:u64,_:bool,_:u64,t:u64,_:u64,out:&mut u64)->bool{
    let Some(rem)=t.checked_sub(n+RESERVED.load(Relaxed)) else{return false};
    *out=rem;true
}
struct NewAllocation{initialized:usize,pages:[*mut u8;2]}
fn direct_address(p:*mut u8)->*mut u8{p}
impl NewAllocation{
    fn take_cached(&mut self,_:usize,_:&AllocLock)->usize{0}
    fn pages(&self)->*const *mut u8{self.pages.as_ptr()}
""" + scrub + "}\n" + guard.replace("pub(super)", "pub(crate)") + r"""
fn main(){
    let first=Reservation::pinned(80).unwrap();
    assert_eq!(pooled_pages(),48);
    assert!(Reservation::acquire(49,false,None).is_err());
    assert_eq!(RESERVED.load(Relaxed),80);
    let (second,_)=Reservation::acquire(48,false,None).unwrap();
    assert_eq!(pooled_pages(),0);
    drop(first);
    assert_eq!(RESERVED.load(Relaxed),48);
    second.registered();
    assert_eq!(RESERVED.load(Relaxed),48);
    let mut data=[0xaa;8192];
    let mut a=NewAllocation{initialized:1,pages:[data.as_mut_ptr(),data[4096..].as_mut_ptr()]};
    a.scrub_range(0, a.initialized);
    assert!(data[..4096].iter().all(|&v|v==0));
    assert!(data[4096..].iter().all(|&v|v==0xaa));
    a.initialized=2;
    a.scrub_range(0, a.initialized);
    assert!(data.iter().all(|&v|v==0));
}
""", f"rmapi_wb_ho_pool:{self._testMethodName}")

    def test_reclaimable_excludes_order_zero(self):
        source = (KERNEL / "nvidia/rmapi_ioctl_native.rs").read_text()
        helper = source[source.index("pub(crate) fn reclaimable_pool_pages()"):]
        helper = helper[:helper.index("\n}") + 2]
        run_rust_case(helper + """
mod rmapi_pages {
    pub(crate) mod wb { pub(crate) fn pages() -> u64 { 96 } }
    pub(crate) fn pooled_pages() -> u64 { 32 + wb::pages() }
}
fn main() {
    assert_eq!(rmapi_pages::pooled_pages(), 128);
    assert_eq!(reclaimable_pool_pages(), 96);
}
""", f"rmapi_wb_ho_pool:{self._testMethodName}")
