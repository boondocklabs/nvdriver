"""Exercise retained scanout backings in the core without GPU hardware."""
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "offline"))
from native_fixture import KERNEL, function, run_rust_case


class RetainedBackings(unittest.TestCase):
    def test_retirement_requires_a_confirmed_client_free_or_gpu_stop(self):
        folder = KERNEL / "nvidia"
        # The core owns the list, so no callbacks into an unloaded modeset
        # adapter are needed. Compile its actual list and DMA code together.
        ffi = (KERNEL.parent / "src/nvidia/kernel/modeset_ffi.rs").read_text()
        retry = "pub(crate) unsafe " + function(ffi, "retry_modeset_free")
        session = (KERNEL / "nvidia-modeset/modeset_display_session_native.rs").read_text()
        opened = function(session, "kms_display_open")
        self.assertLess(opened.index("nv_rs_modeset_retry_scanout"), opened.index("display.setup_display(&mut setup)"))
        self.assertIn("const DEVICE: u32 = 0x0008_0001;", session)
        run_rust_case(MOCK.replace("// RETRY", retry) + f'\n#[path="{folder}/modeset_dma.rs"] mod modeset_dma;\n'
                      + MAIN, "modeset_unload_retained_backing", cfg=("nv_rs_unified",))


MOCK = r"""
#![allow(non_camel_case_types, dead_code)]
extern crate self as kernel;
use core::{ffi::c_void, ptr};
use std::cell::{Cell,RefCell};
thread_local! {
    static IDENTITY:Cell<Option<(u32,u64)>>=const{Cell::new(Some((1,42)))};
    static CALLS:Cell<u32>=const{Cell::new(0)};
    static RESPONSE:Cell<Option<u32>>=const{Cell::new(None)};
    static API:Cell<bool>=const{Cell::new(false)};
    static NODE:Cell<bool>=const{Cell::new(false)};
    static VIDEO:RefCell<Vec<(u32,u64)>>=const{RefCell::new(Vec::new())};
    static FREES:Cell<u32>=const{Cell::new(0)};
    static PUTS:Cell<u32>=const{Cell::new(0)};
}
mod modeset_ffi {
    const NV_OK: u32 = 0;
    mod nv_rs_core { pub mod rmapi { pub mod status {
        pub struct Status(pub u32);
        pub const OBJECT_NOT_FOUND: Status = Status(0x57);
    } } }
    use super::rmapi_node::RmapiNodeLockGuard;
    enum RmKernelOp {Free = 0}
    fn has_live_gsp_display()->bool{true}
    unsafe fn dispatch_modeset_op(cmd:*mut std::ffi::c_void, opcode:u32, guard:LockGuard,
        node:RmapiNodeLockGuard, retire:u32, root:Option<(u32,u32)>) {
        assert!(super::API.get() && super::NODE.get());
        let p=unsafe{&mut *cmd.cast::<[u32;6]>()};
        assert_eq!(*p,[0,0,8,0,8,u32::MAX]);
        assert_eq!((opcode,retire,root),(0,0,Some((8,8))));
        super::CALLS.set(super::CALLS.get()+1);
        if let Some(status)=super::RESPONSE.get(){p[5]=status;}
        drop(node);
        drop(guard);
    }
    // RETRY
    pub struct LockGuard;
    impl LockGuard {
        pub unsafe fn acquire() -> Self {
            assert!(!super::NODE.get() && !super::API.replace(true)); Self
        }
    }
    impl Drop for LockGuard {
        fn drop(&mut self){ assert!(!super::NODE.get() && super::API.replace(false)); }
    }
}
mod rmapi_node {
    pub struct RmapiNodeLockGuard;
    impl RmapiNodeLockGuard {
        pub unsafe fn acquire() -> Self {assert!(!super::NODE.replace(true)); Self}
    }
    impl Drop for RmapiNodeLockGuard {
        fn drop(&mut self){ assert!(super::NODE.replace(false)); }
    }
    pub unsafe fn modeset_identity(_gpu:u32,_client:u32)->Option<(u32,u64)> {
        assert!(super::NODE.get()); super::IDENTITY.get()
    }
    pub unsafe fn modeset_vram_free(gpu:u32, token:u64) {
        assert!(super::NODE.get());
        super::VIDEO.with_borrow_mut(|v|v.push((gpu,token)));
    }
}
mod alloc {
    pub mod flags { pub const GFP_KERNEL:u32=0; }
    pub struct KBox<T>(Box<T>);
    impl<T> KBox<T> {
        pub fn new(x:T,_:u32)->Result<Self,()>{Ok(Self(Box::new(x)))}
        pub fn into_raw(x:Self)->*mut T{Box::into_raw(x.0)}
        pub unsafe fn from_raw(x:*mut T)->Self{Self(unsafe{Box::from_raw(x)})}
    }
    impl<T> core::ops::Deref for KBox<T> {
        type Target=T;
        fn deref(&self)->&T{&self.0}
    }
    impl<T> core::ops::DerefMut for KBox<T> {
        fn deref_mut(&mut self)->&mut T{&mut self.0}
    }
}
mod modeset_exports {
    use super::bindings;
    pub fn get_active_device(_:u32) -> Option<(u64,*mut bindings::pci_dev)> {
        Some((42,unsafe { bindings::pci_get_domain_bus_and_slot(0,0,0) }))
    }
    pub fn nv_rs_modeset_dma_gpu_current_session(_:u32)->u64 {42}
}
mod bindings {
    use super::*;
    pub const EINVAL:i32=22;
    pub const ENODEV:i32=19;
    pub const ENOMEM:i32=12;
    pub const GFP_KERNEL:u32=0;
    pub const __GFP_ZERO:u32=0;
    pub const PAGE_SIZE:u32=4096;
    pub type dma_addr_t=u64;
    pub struct pci_dev { pub dev:u32 }
    pub unsafe fn pci_get_domain_bus_and_slot(_:i32,_:u32,_:u32)->*mut pci_dev{
        Box::into_raw(Box::new(pci_dev {dev:1}))
    }
    pub unsafe fn pci_dev_put(p:*mut pci_dev) {
        drop(unsafe{Box::from_raw(p)});
        PUTS.set(PUTS.get()+1)
    }
    pub unsafe fn dma_alloc_attrs(_: *mut u32,_:usize,d:&mut u64,_:u32,_:u32)->*mut c_void{
        *d=0x1000; ptr::dangling_mut()
    }
    pub unsafe fn dma_free_attrs(_: *mut u32,size:usize,_:*mut c_void,dma:u64,_:u32) {
        assert_eq!((size,dma),(4096,0x1000));
        FREES.set(FREES.get()+1)
    }
}
"""

MAIN = r"""
use modeset_dma::retained::*;
fn video()->Vec<(u32,u64)> {VIDEO.with(|v|v.take())}
fn stop(gpu:u32) {
    unsafe {
        let _node=rmapi_node::RmapiNodeLockGuard::acquire();
        modeset_dma::release_stopped(gpu);
    }
}
fn main(){
    let (gpu,other,client)=(1,2,8);
    let id=nv_rs_modeset_client_identity(gpu,client);
    let token=|n:u64|(1u64<<32)|n;
    assert!(!nv_rs_modeset_track_vram(gpu,client,(2,42),1,token(1)));
    for (g,c,t) in [(gpu,client,1),(gpu,client,2),(gpu,9,3),(other,client,4)] {
        assert!(nv_rs_modeset_track_vram(g,c,id,t,token(t.into())));
        assert!(nv_rs_modeset_scanout_slot_busy(g,c,t));
    }
    // Live entries survive stop. A failed child FREE preserves its slot.
    stop(gpu);
    unsafe {
        nv_rs_modeset_retire_vram(gpu,token(1),false);
        nv_rs_modeset_retire_vram(gpu,token(2),false);
        nv_rs_modeset_retire_vram(other,token(4),false);
        nv_rs_modeset_retire_vram(gpu,token(1),true);
        nv_rs_modeset_release_client(gpu,10,id);
    }
    assert!(video().is_empty());
    assert!(nv_rs_modeset_scanout_slot_busy(gpu,client,1));
    // Removal, a replacement at this BDF, and a new device on the
    // original GPU with the same numeric client are never retried.
    for stale in [None,Some((2,42)),Some((1,43))] {
        IDENTITY.set(stale);
        unsafe {
            nv_rs_modeset_retry_scanout(gpu);
            nv_rs_modeset_release_client(gpu,client,stale.unwrap_or_default());
        }
        assert_eq!(CALLS.get(),0);
        assert!(video().is_empty());
    }
    IDENTITY.set(Some(id));
    // A missing reply and a refusal both leave the two allocations
    // parked. Only one root retry is made on each open, for both entries.
    for (i,status) in [None,Some(0x40),Some(0x57)].into_iter().enumerate() {
        RESPONSE.set(status);
        unsafe { nv_rs_modeset_retry_scanout(gpu) };
        assert_eq!(CALLS.get(),i as u32+1);
        if i!=2 {assert!(video().is_empty());}
    }
    unsafe { nv_rs_modeset_retry_scanout(gpu) };
    assert_eq!(CALLS.get(),3);
    assert_eq!(video(),[(gpu,token(2)),(gpu,token(1))]);
    assert!(!nv_rs_modeset_scanout_slot_busy(gpu,client,1));
    assert!(nv_rs_modeset_scanout_slot_busy(other,client,4));
    unsafe { nv_rs_modeset_retire_vram(gpu,token(3),true) };
    assert_eq!(video(),[(gpu,token(3))]);

    #[repr(C)]
    #[derive(Default)]
    struct Dma { cpu:*mut c_void, dma:u64, size:u64, owner:*mut c_void }
    let mut dma=Dma::default();
    unsafe {
        assert_eq!(modeset_dma::nv_rs_modeset_dma_alloc(other,4096,(&raw mut dma).cast()),0);
        nv_rs_modeset_park_dma(client,id,dma.owner);
    }
    stop(gpu);
    assert_eq!((FREES.get(),PUTS.get()),(0,0));
    assert!(video().is_empty());
    stop(other);
    stop(other);
    assert_eq!(video(),[(other,token(4))]);
    assert_eq!((FREES.get(),PUTS.get()),(1,1));
    assert!(!API.get() && !NODE.get());
}
"""


if __name__ == "__main__":
    unittest.main()
