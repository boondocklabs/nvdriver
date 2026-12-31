#!/usr/bin/env python3
"""Exercise native probe lifetime handling with fake libraries and no device files."""
from pathlib import Path
import unittest

from native_fixture import function, run_rust_case

TOOLS = Path(__file__).resolve().parents[2] / "tools"


class DesktopGlVkProbeSafetyTests(unittest.TestCase):
    def test_missing_destroy_sync_and_partial_loads(self):
        src = (TOOLS / "ioctl_capture/desktop_gl_vk_probe.rs").read_text()
        # Use the real symbol tables, including the ownership guards around
        # partial symbol resolution. No stub function is valid to invoke.
        body = src[src.index("type Handle ="):src.index("unsafe fn text(")]
        program = r"""
#![allow(dead_code)]
use std::{ffi::{c_char,c_int,c_void,CStr}, os::fd::{FromRawFd,OwnedFd}, ptr::{self,NonNull},
          sync::atomic::{AtomicUsize, Ordering::Relaxed}};
static OPENS: AtomicUsize = AtomicUsize::new(0);
static CLOSES: AtomicUsize = AtomicUsize::new(0);
static FAIL_GLES: AtomicUsize = AtomicUsize::new(0);
struct Library;
unsafe extern "C" fn never_call() { std::process::abort() }
impl Library {
    fn open_path(name:&CStr,_:bool)->Result<Self,String>{
        if name == c"libGLESv2.so.2" && FAIL_GLES.load(Relaxed) != 0 {
            return Err("open failed".into());
        }
        OPENS.fetch_add(1,Relaxed);
        Ok(Self)
    }
    fn symbol(&self,name:&CStr)->Result<NonNull<c_void>,String>{
        if name == c"eglDestroySync" || name == c"gbm_device_destroy" {
            return Err("missing symbol".into());
        }
        Ok(NonNull::new(never_call as *mut c_void).unwrap())
    }
    unsafe fn close(self){ CLOSES.fetch_add(1,Relaxed); }
}
""" + body + function(src, "native_fence") + r"""
fn main(){
    let api=Api::load().unwrap();
    assert!(api.egl.create_sync.is_some() && api.egl.destroy_sync.is_none());
    assert!(native_fence(&api, ptr::null_mut()));
    assert_eq!(CLOSES.load(Relaxed),0);
    drop(api);
    assert_eq!(CLOSES.load(Relaxed),2);
    FAIL_GLES.store(1,Relaxed);
    assert!(Api::load().is_err());
    assert_eq!(CLOSES.load(Relaxed),3);
    let gbm=Library::open_path(c"libgbm.so.1",false).and_then(Gbm::load);
    assert!(gbm.is_err());
    assert_eq!(CLOSES.load(Relaxed),4);
    assert_eq!(CLOSES.load(Relaxed),OPENS.load(Relaxed));
}
"""
        run_rust_case(program, "gles_missing_destroy_and_partial_loads")

    def test_vulkan_early_exit_and_pending_fence(self):
        src = (TOOLS / "vm/vulkan_smoke.rs").read_text()
        # Substitute the DRM and Vulkan entry points at the edges of run().
        # An in-flight command must retain the instance and library even on timeout.
        program = r"""
#![allow(non_snake_case)]
use std::{path::PathBuf, ptr::null, sync::atomic::{AtomicUsize, Ordering::Relaxed}};
static CASE: AtomicUsize = AtomicUsize::new(0);
static CLOSED: AtomicUsize = AtomicUsize::new(0);
static RELEASED: AtomicUsize = AtomicUsize::new(0);
static DESTROYED: AtomicUsize = AtomicUsize::new(0);
static SUBMITS: AtomicUsize = AtomicUsize::new(0);
#[derive(Default)]
struct VkPhysicalDeviceMemoryProperties {memoryTypeCount:u32,memoryTypes:[u32;32]}
struct Vulkan {
    get_physical_device_memory_properties: unsafe fn((),&mut VkPhysicalDeviceMemoryProperties),
    destroy_device: unsafe fn((),*const u8),
}
impl Vulkan {
    fn load()->Result<Self,String>{
        Ok(Self{
            get_physical_device_memory_properties: |_,mp|{
                mp.memoryTypeCount=if CASE.load(Relaxed)==1 {u32::MAX} else {1};
            },
            destroy_device: |_,_|{DESTROYED.fetch_add(1,Relaxed);},
        })
    }
}
impl Drop for Vulkan { fn drop(&mut self){CLOSED.fetch_add(1,Relaxed);} }
struct Instance<'a>(&'a Vulkan);
impl Drop for Instance<'_>{ fn drop(&mut self){let _ = self.0; RELEASED.fetch_add(1,Relaxed);} }
struct Queue {index:u32}
fn check_drm(_:Option<PathBuf>,_:bool)->Result<(),String>{Ok(())}
fn open_instance(vk:&Vulkan)->Result<Instance<'_>,String>{
    if CASE.load(Relaxed)==0 {Err("open failed".into())} else {Ok(Instance(vk))}
}
fn select_device(_:&Instance<'_>,_:())->Result<((),Queue,String),String>{
    Ok(((),Queue{index:16},"device".into()))
}
fn make_device(_:&Vulkan,_:(),index:u32)->Result<(),String>{
    assert_eq!(index,16);
    assert!(CASE.load(Relaxed) >= 2);
    Ok(())
}
fn workload(_:&Vulkan,_:(),_:(),_:Queue,_:&VkPhysicalDeviceMemoryProperties)->Result<(),String>{
    SUBMITS.fetch_add(1,Relaxed);
    if CASE.load(Relaxed)==2 { Err("fence timeout".into()) } else { Ok(()) }
}
""" + function(src, "run") + r"""
fn main() {
    for (case, expected) in [(0,[1,0,0,0]), (1,[2,1,0,0]), (2,[2,1,0,1]), (3,[3,2,1,2])] {
        CASE.store(case,Relaxed);
        assert_eq!(run(None,None,false).is_ok(),case==3);
        assert_eq!([CLOSED.load(Relaxed),RELEASED.load(Relaxed),
                    DESTROYED.load(Relaxed),SUBMITS.load(Relaxed)],expected);
    }
}
"""
        run_rust_case(program, "vk_early_exit_and_pending_fence")


if __name__ == "__main__":
    unittest.main()
