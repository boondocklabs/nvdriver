"""Register the Rust modeset hotplug event with instrumented RM calls."""
import subprocess
import unittest
from unittest import mock

from native_fixture import KERNEL, run_rust_case


class Hotplug(unittest.TestCase):
    def test_registration(self):
        src = (KERNEL / "nvidia-modeset/modeset_display_session_native.rs").read_text()
        setup = src[src.index("    fn setup_display"):src.index("    fn allocate_display_channel")]
        self.assertLess(setup.index("DISP_COMMON"), setup.index("register_hotplug(client)"))
        self.assertLess(setup.index("register_hotplug(client)"), setup.index("self.rm_disp_ready = true"))
        constants = src[src.index("const SUBDEVICE:"):src.index("const CORE_PB_MEM:")]
        hotplug = src[src.index("#[repr(C)]\nstruct HotplugCallback"):src.index("impl Display {")]
        run_rust_case(constants + hotplug + r"""
use std::{ffi::c_void,mem::size_of,ptr,sync::atomic::{AtomicU32,Ordering::*}};
static STEP:AtomicU32=AtomicU32::new(0);
static FAIL:AtomicU32=AtomicU32::new(0);
unsafe fn kms_rm_alloc_sized(client:u32,parent:u32,h:u32,class:u32,p:*mut c_void,len:u32)->u32{
    assert_eq!(STEP.fetch_add(1,Relaxed),0);
    assert_eq!((client,parent,h,class,len),(42,0x80002,0x80006,0x7e,24));
    let ev=unsafe{&*p.cast::<EventAlloc>()};
    assert_eq!((ev.client,ev.source,ev.class,ev.notify),(42,0,0x7e,1));
    let cb=unsafe{&*(ev.callback as *const HotplugCallback)};
    (cb.invoke)(cb.argument as *mut _,ptr::null_mut(),h,0,0);
    if FAIL.load(Relaxed)==1{55}else{0}
}
unsafe fn kms_rm_control(client:u32,obj:u32,cmd:u32,p:*mut c_void,len:u32)->u32{
    assert_eq!(STEP.fetch_add(1,Relaxed),1);
    assert_eq!((client,obj,cmd,len),(42,0x80002,0x20800301,20));
    assert_eq!(unsafe{*p.cast::<[u32;5]>()},[1,2,0,0,0]);
    if FAIL.load(Relaxed)==2{66}else{0}
}
fn main(){
    for (fail,result,calls) in [(0,Ok(()),2),(1,Err(55),1),(2,Err(66),2)]{
        FAIL.store(fail,Relaxed);
        assert_eq!(register_hotplug(42),result);
        assert_eq!(STEP.swap(0,Relaxed),calls);
    }
}
""", "modeset_hotplug_event")

    def test_timeout_names_case_and_budget(self):
        # Let the compile step complete, then time out the probe itself.
        results = [subprocess.CompletedProcess(["rustc"], 0), subprocess.TimeoutExpired(["probe"], 10)]
        with mock.patch.object(subprocess, "run", side_effect=results):
            with self.assertRaisesRegex(AssertionError, "modeset_hotplug_event probe timed out after 10s"):
                run_rust_case("fn main() {}", "modeset_hotplug_event")
