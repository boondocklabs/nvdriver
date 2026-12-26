# SPDX-License-Identifier: MIT
import unittest

from native_fixture import KERNEL, function, run_rust_case


class ModesetSemSurfRmTests(unittest.TestCase):
    def test_rm_backed_and_local_semsurf_lifecycle(self):
        src = (KERNEL / "nvidia-modeset/modeset_semsurf_native.rs").read_text()
        run_rust_case("""
use std::{ptr, ffi::c_void, sync::Mutex};
type KBox<T> = Box<T>;
const DEVICE:u32=1;
const SUBDEVICE:u32=2;
static FREES:Mutex<Vec<(u32,u32)>>=Mutex::new(Vec::new());
struct Waiters;
impl Waiters { fn new() -> Self { Self } }
struct State { waiters:Waiters }
#[derive(Default)]
struct Handles { client:u32, surface:u32, semaphore:u32, maximum:u32 }
struct Semaphore { rm:Handles, state:State }
impl Semaphore {
    fn create(_:u64) -> Option<Box<Self>> {
        Some(Box::new(Self{rm:Handles::default(),state:State{waiters:Waiters}}))
    }
    fn publish(s:Box<Self>) -> *mut Self { Box::into_raw(s) }
    fn with_state<T>(&mut self, f:impl FnOnce(&mut State)->T) -> T { f(&mut self.state) }
}
fn kms_next_handle() -> u64 { 9 }
unsafe fn kms_rm_dup(_:u32,_:u32,_:u32,_:u32,src:u32,_:u32) -> i32 {
    if src==5 { -1 } else { 0 }
}
unsafe fn kms_rm_control(_:u32,_:u32,cmd:u32,out:*mut c_void,size:u32) -> i32 {
    assert_eq!((cmd,size),(0x00da0001,8));
    unsafe { out.cast::<[u32;2]>().write([3,4]) };
    0
}
unsafe fn kms_rm_free(_:u32,parent:u32,obj:u32) -> bool { FREES.lock().unwrap().push((parent,obj)); true }
""" + function(src, "kms_semsurf_import_client") + "unsafe " +
                 function(src, "kms_semsurf_destroy").replace("let sem =", "let mut sem =") + """
fn main() {
    for src in [0,5,6] {
        let sem=kms_semsurf_import_client(1,2,src,4096);
        assert!(!sem.is_null());
        unsafe { kms_semsurf_destroy(ptr::dangling_mut(), sem) };
        if src!=6 { assert!(FREES.lock().unwrap().is_empty()); }
    }
    assert_eq!(*FREES.lock().unwrap(),[(DEVICE,4),(DEVICE,3),(SUBDEVICE,0xb0009)]);
}
""", "modeset_rm_backed_and_local_semsurf_lifecycle")
