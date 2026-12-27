"""Run the native software manager mutex with scripted task ownership."""
import unittest

from native_fixture import KERNEL, function, run_rust


class SoftwareManagerAdapterHostTests(unittest.TestCase):
    def test_software_manager_lock(self):
        source = (KERNEL / "nvidia/software_manager_native.rs").read_text()
        run_rust(r'''
#![allow(unused_unsafe)]
use core::{ptr,mem::MaybeUninit,sync::atomic::{AtomicPtr,AtomicBool,AtomicUsize,Ordering}};
mod bindings {pub const EDEADLK:i32=35;pub const EWOULDBLOCK:i32=11;}
static OWNER:AtomicPtr<u8>=AtomicPtr::new(ptr::null_mut());
static TASK:AtomicUsize=AtomicUsize::new(1);
static LOCKED:AtomicBool=AtomicBool::new(false);
static PROCESS:AtomicBool=AtomicBool::new(true);
static MANAGER:Manager=Manager;
static mut GUARD:MaybeUninit<Guard>=MaybeUninit::uninit();
struct Task;
impl Task { fn current_raw()->*mut u8{ptr::without_provenance_mut(TASK.load(Ordering::Relaxed))} }
struct Guard;
struct Manager;
impl Manager {
    fn lock(&self)->Guard {assert!(!LOCKED.swap(true,Ordering::Relaxed));Guard}
}
impl Drop for Guard {fn drop(&mut self){assert!(LOCKED.swap(false,Ordering::Relaxed));}}
fn nv_rs_clock_store_process_context()->bool{PROCESS.load(Ordering::Relaxed)}
''' + function(source, "nv_rs_software_manager_lock") + function(source, "nv_rs_software_manager_unlock") + '''
fn main(){
    use Ordering::Relaxed;
    PROCESS.store(false,Relaxed);
    assert_eq!(nv_rs_software_manager_lock(),-11);
    nv_rs_software_manager_unlock();
    assert!(!LOCKED.load(Relaxed));
    PROCESS.store(true,Relaxed);
    for task in 1..=2 {
        TASK.store(task,Relaxed);
        assert_eq!(nv_rs_software_manager_lock(),0);
        assert_eq!(nv_rs_software_manager_lock(),-35);
        TASK.store(task+1,Relaxed);
        nv_rs_software_manager_unlock();
        assert!(LOCKED.load(Relaxed));
        TASK.store(task,Relaxed);
        nv_rs_software_manager_unlock();
        nv_rs_software_manager_unlock();
        assert!(!LOCKED.load(Relaxed));
    }
}
''')


if __name__ == "__main__":
    unittest.main()
