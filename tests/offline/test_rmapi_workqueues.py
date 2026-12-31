"""Exercise deferred GTT frees and the native hard IRQ snapshot off hardware."""
import unittest

from native_fixture import KERNEL, run_rust_case


class Workqueues(unittest.TestCase):
    def test_gtt_batch_releases_only_final_references_from_sample_worker(self):
        source = (KERNEL / "nvidia/rmapi_pages.rs").read_text()
        batch = source[source.index("static mut LATE_TASK:"):source.index('#[no_mangle]\npub(crate) extern "C" fn nv_rs_rmapi_os_retain_pages')]
        run_rust_case("""
#![allow(non_camel_case_types)]
use std::{ptr, ffi::c_void};
mod b {pub type task_struct=u8;}
mod kernel { pub mod task {
    pub struct Task;
    impl Task {pub fn current_raw()->*mut u8 {unsafe {super::super::TASK as *mut u8}}}
}}
struct Allocation {gtt:bool,late_charge:u64,late_next:*mut Allocation}
struct AllocLock;
static mut LOCKED:bool=false;
impl AllocLock {fn lock()->Self {unsafe {assert!(!LOCKED);LOCKED=true;} Self}}
impl Drop for AllocLock {fn drop(&mut self) {unsafe {LOCKED=false;}}}
static mut TASK:usize=1;
static mut FREED:u64=0;
static mut UNMAPPED:bool=false;
unsafe fn nv_rs_alloc_reg_mark_freed_and_put(token:u64,out:*mut *mut c_void,charge:&mut u64)->bool {
    unsafe {assert!(LOCKED);*out=Box::into_raw(Box::new(Allocation {
        gtt:token!=2,late_charge:0,late_next:ptr::null_mut()
    })).cast();}
    *charge=token;
    token!=8
}
unsafe fn nv_rs_rmapi_alloc_unmap(a:*mut Allocation) {
    unsafe {assert!(LOCKED); UNMAPPED=true; drop(Box::from_raw(a));}
}
unsafe fn nv_rs_rmapi_alloc_destroy(a:*mut Allocation,charge:u64) {
    unsafe {assert!(!LOCKED);assert_eq!(FREED & charge,0);FREED|=charge;drop(Box::from_raw(a));}
}
""" + batch.replace("pub(super)", "pub(crate)") + """
fn main() {
    let batch=defer_gtt();
    free_pages(1);
    free_pages(2);
    free_pages(4);
    free_pages(8);
    assert!(unsafe{UNMAPPED});
    assert_eq!(unsafe{FREED},2);
    unsafe{TASK=2;}
    free_pages(16);
    assert_eq!(unsafe{FREED},18);
    unsafe{TASK=1;}
    drop(batch);
    assert_eq!(unsafe{FREED},23);
    free_pages(32);
    assert_eq!(unsafe{FREED},55);
}
""", "rmapi_gtt_batch")

    def test_nonstall_posts_during_edits_and_retires_the_old_snapshot(self):
        source = (KERNEL / "nvidia/rmapi_nonstall.rs").read_text()
        entry = (KERNEL.parent / "src/nvidia/kernel/gsp_route.rs").read_text()
        types = entry[entry.index("pub(crate) const FAST_NONSTALL_MAX:"):entry.index("static mut FAST_NONSTALL_ENTRIES:")]
        definitions = source[source.index("#[derive(Clone, Copy)]"):source.index("kernel::sync::global_lock!")]
        hooks = source[source.index("pub(crate) fn begin_change"):]
        run_rust_case("""
#![allow(dead_code)]
const MAX_GPUS:usize=32;
use std::sync::Mutex;
static WAKES:Mutex<Vec<u64>>=Mutex::new(Vec::new());
unsafe fn rmapi_file_post(file:u64){WAKES.lock().unwrap().push(file);}
fn wakes()->Vec<u64> {std::mem::take(&mut WAKES.lock().unwrap())}
mod irq {
""" + types + definitions + """
static ROUTES:std::sync::Mutex<Routes>=std::sync::Mutex::new(Routes::EMPTY);
""" + hooks.replace("ROUTES.lock()", "ROUTES.lock().unwrap()").replace(
            ".lock()\n        .post", ".lock().unwrap()\n        .post") + """
}
use irq::*;
fn main(){
    let old = FastNonstallEntry {gpu_id:7,slot_mask:1,owner:42};
    let live = FastNonstallEntry {gpu_id:7,slot_mask:2,owner:84};
    let other = FastNonstallEntry {gpu_id:8,slot_mask:2,owner:88};
    publish(&[old,live,other]);
    post(7,3);
    assert!(wakes().is_empty());
    assert_eq!(take_unposted(7,3),3);
    begin_change(false);
    post(7,7);
    assert_eq!(wakes(),vec![42,84]);
    post(8,2);
    assert_eq!(wakes(),vec![88]);
    purge(42);
    post(7,3);
    assert_eq!(wakes(),vec![84]);
    publish(&[live,other]);
    assert_eq!(take_unposted(8,2),0);
    assert_eq!(take_unposted(7,7),4);
    assert_eq!(take_unposted(7,7),7);
    begin_change(false);
    post(7,2);
    assert_eq!(wakes(),vec![84]);
    publish(&[live]);
    post(7,2);
    assert!(wakes().is_empty());
    assert_eq!(take_unposted(7,2),2);
    begin_change(true);
    post(7,2);
    assert!(wakes().is_empty());
    assert_eq!(take_unposted(7,2),2);
    // An overflowed snapshot cannot fast-post a partial listener list.
    publish(&[]);
    begin_change(false);
    post(7,3);
    assert!(wakes().is_empty());
    assert_eq!(take_unposted(7,3),3);
}
""", "rmapi_nonstall_snapshot")

    def test_completion_irq_timer_and_invalidation(self):
        source = (KERNEL / "nvidia/rmapi_events.rs").read_text()
        snapshot = source[source.index("    use core::cell::UnsafeCell;"):source.index("    pub(super) fn init()")]
        run_rust_case("""
#![allow(non_camel_case_types,non_upper_case_globals,dead_code)]
mod gpu_owner_native {pub mod params {pub fn nv_rs_completion_hardirq()->bool {true}}}
mod b {
    pub type hrtimer_mode=u32;
    pub const hrtimer_mode_HRTIMER_MODE_REL_PINNED_HARD:u32=0;
    pub type hrtimer=();
    #[derive(Debug,PartialEq)]
    #[repr(u32)]
    pub enum hrtimer_restart { HRTIMER_RESTART, HRTIMER_NORESTART }
    pub unsafe fn hrtimer_start_range_ns(_: *mut (),delay:i64,_:u32,_:u32){assert_eq!(delay,3000);}
    pub unsafe fn hrtimer_forward(_: *mut (),_:i64,_:i64){}
    pub unsafe fn ktime_get()->i64{0}
}
struct Opaque<T>(std::mem::MaybeUninit<T>);
impl<T> Opaque<T> {
    const fn uninit()->Self {Self(std::mem::MaybeUninit::uninit())}
    fn cast_into(ptr:*const Self)->*mut T {ptr.cast_mut().cast()}
}
static READY:AtomicBool=AtomicBool::new(false);
static WAKES:std::sync::atomic::AtomicU32=std::sync::atomic::AtomicU32::new(0);
unsafe fn rmapi_file_mark_ready(file:u64) {assert_eq!(file,42);READY.store(true,Ordering::Release);}
unsafe fn rmapi_file_post(file:u64) {unsafe{rmapi_file_mark_ready(file)};WAKES.fetch_add(1,Ordering::Relaxed);}
unsafe fn rmapi_file_wake_if_ready(file:u64)->bool {
    assert_eq!(file,42);
    if !READY.load(Ordering::Acquire) {return false;}
    WAKES.fetch_add(1,Ordering::Relaxed);
    true
}
""" + snapshot.replace("pub(super)", "pub(crate)") + """
fn main(){
    assert!(!try_post(1));
    publish(1,42);
    assert!(!try_post(2));
    assert!(try_post(1));
    assert_eq!(WAKES.load(Ordering::Relaxed),1);
    Guard::lock().state().delay_ns=3000;
    assert!(try_post(1) && try_post(1));
    assert!(READY.swap(false,Ordering::AcqRel));
    unsafe {timer_expired(timer_ptr());}
    assert_eq!(Guard::lock().state().consumed,1);
    assert_eq!(WAKES.load(Ordering::Relaxed),1);
    assert!(try_post(1));
    invalidate();
    assert!(!try_post(1));
    assert_eq!(Guard::lock().state().flushes,1);
    assert_eq!(WAKES.load(Ordering::Relaxed),2);
    unsafe {timer_expired(timer_ptr());}
    assert_eq!(WAKES.load(Ordering::Relaxed),2);
}
""", "rmapi_irq_fast_path", cfg=("CONFIG_HIGH_RES_TIMERS",))


if __name__ == "__main__":
    unittest.main()
