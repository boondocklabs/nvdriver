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

    def test_callback_status_signals_once_and_drops_refs(self):
        modeset = KERNEL / "nvidia-modeset"
        drm = KERNEL / "nvidia-drm"
        self.assertIn("NV_RS_KMS_ABI_VERSION 9U", (modeset / "nv_rs_kms_abi.h").read_text())
        self.assertIn("version != 9", (modeset / "modeset_backend_native.rs").read_text())
        self.assertIn("KMS_OPS).cast(), 9,", (drm / "drm_module_native.rs").read_text())
        self.assertIn("super::fence::remove_context(gem)", (drm / "drm_gem_native.rs").read_text())
        semsurf = (modeset / "modeset_semsurf_native.rs").read_text()
        fence = (drm / "drm_fence_native.rs").read_text()
        self.assertIn("callback(ctx, 0)", function(semsurf, "kms_semsurf_signal"))
        callback = next(line for line in semsurf.splitlines() if line.startswith("type Callback ="))
        run_rust_case(r"""
use std::{ptr,ffi::c_void};
const EALREADY:i32=-114;
struct Fence {
    base:Base,lock:(),done:bool,timeout_armed:bool,timeout_work:bool,
    waiter:*mut c_void,refs:u32,trace:i32,
}
struct Base {error:i32,fires:u32}
struct IrqGuard;
impl IrqGuard {fn lock(_: *mut ())->Self {Self}}
enum Sem {FenceSignal}
mod b {
    pub unsafe fn dma_fence_signal(base:*mut super::Base) {unsafe {(*base).fires+=1}}
    pub unsafe fn cancel_delayed_work(p:*mut bool)->bool {unsafe {p.replace(false)}}
}
fn fence_put(f:*mut Fence){unsafe {(*f).refs-=1;}}
fn trace_fence(f:*mut Fence,_:Sem,status:i32) {unsafe {(*f).trace=status;}}
""" + callback + "\nunsafe " + function(fence, "signal_once")
            + '\nunsafe extern "C" ' + function(fence, "waiter_fired") + r"""
fn main() {
    let cb:Callback=waiter_fired;
    for status in [0,-19] {
        for cancel in [true,false] {
            let mut f=Fence {base:Base{error:0,fires:0},lock:(),done:false,
                timeout_armed:true,timeout_work:cancel,waiter:ptr::dangling_mut(),refs:2,trace:99};
            unsafe {cb((&raw mut f).cast(),status)};
            assert!(f.done && f.waiter.is_null());
            assert_eq!((f.base.fires,f.base.error,f.trace,f.refs),(1,status,status,u32::from(!cancel)));
            f.refs+=1;
            unsafe {cb((&raw mut f).cast(),-19)};
            assert_eq!((f.base.fires,f.base.error,f.trace,f.refs),(1,status,EALREADY,u32::from(!cancel)));
        }
    }
}
""", "modeset_semaphore_gpu_removal_callback")
