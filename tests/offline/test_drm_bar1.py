# SPDX-License-Identifier: MIT
"""Verify native NVKMS/DRM suspend admission and PRIME reference transfer."""
import unittest

from native_fixture import KERNEL, bar1_gate, function, run_rust_case


class DrmBar1(unittest.TestCase):
    def test_suspend_and_runtime_block_independently(self):
        mem = (KERNEL / "nvidia-modeset/modeset_memory_native.rs").read_text()
        methods = "\n".join(function(mem, name, "    ") for name in ("find", "bar1_op"))
        run_rust_case(bar1_gate() + GATE + methods + "\n}\n" + GATE_MAIN, "bar1_admission")

    def test_revocation_pins_offsets_and_drops_locks(self):
        src = (KERNEL / "nvidia-drm/drm_gem_native.rs").read_text()
        methods = src[src.index("impl Bar1Faults {"):src.index("struct VmOps(")]
        run_rust_case(FAULTS + methods + FAULTS_MAIN, "bar1_revoke")

    def test_same_device_import_and_export_errors(self):
        gem = (KERNEL / "nvidia-drm/drm_gem_native.rs").read_text()
        methods = "\n".join("pub(super) unsafe " + function(gem, name) for name in
                            ("release_prime_gem", "gem_prime_import", "export_vidmem", "gem_export"))
        run_rust_case(PRIME + bar1_gate() + methods + "\n}\n" + PRIME_MAIN, "bar1_prime_export")


GATE = r"""
use std::{ptr,sync::atomic::{AtomicU32,Ordering}};
const EINVAL:i32=-22;
mod bindings { pub const EBUSY:u32=16; }
struct Memory {is_vidmem:u8,bar1_gate:AtomicU32}
struct Entry {memory:Memory,next:*mut Entry}
struct Inventory {head:*mut Entry,bar1_mask:u32}
impl Inventory {
"""

GATE_MAIN = r"""
fn main(){
    let entry=|v,next| Entry{memory:Memory{is_vidmem:v,bar1_gate:AtomicU32::new(0)},next};
    let mut last=entry(1,ptr::null_mut());
    let mut host=entry(0,&raw mut last);
    let mut first=entry(1,&raw mut host);
    let mut list=Inventory{head:&raw mut first,bar1_mask:0};
    let a=&first.memory.bar1_gate;
    let b=&last.memory.bar1_gate;
    assert!(pin_bar1(b) && pin_bar1(b));
    for _ in 0..2 {
        assert_eq!(list.bar1_op(0),Err(-16));
        assert_eq!(a.load(Ordering::Acquire),0); // earlier gate rolled back
        unpin_bar1(b);
    }
    // Reversible peer drain must not cause SIGBUS even on a new fault.
    for (prepare,restore) in [(0,2),(5,7)] {
        assert_eq!(list.bar1_op(prepare),Ok(true));
        assert!(bar1::user_access(a) && bar1::user_access(b));
        assert!(!bar1::peer_access(a) && !pin_bar1(b));
        assert_eq!(list.bar1_op(restore),Ok(false));
        assert!(bar1::peer_access(b));
    }
    for op in [0,1,5,6,2] {
        assert_eq!(list.bar1_op(op),Ok(true));
        assert!(!pin_bar1(a) && !pin_bar1(b));
        assert_eq!(bar1::user_access(a),op==0);
        assert_eq!(host.memory.bar1_gate.load(Ordering::Acquire),0);
    }
    assert_eq!(list.bar1_op(7),Ok(false));
    assert!(bar1::user_access(a));
    assert!(pin_bar1(a));
    assert_eq!(list.bar1_op(3),Ok(true));
    unpin_bar1(a);
    assert!(!bar1::user_access(a));
    for op in [2,7] {
        assert_eq!(list.bar1_op(op),Ok(true));
        assert!(!pin_bar1(a) && !pin_bar1(b));
    }
}
"""

PRIME = r"""
#![allow(non_camel_case_types,non_upper_case_globals,unused_unsafe)]
use std::{cell::Cell,ffi::c_void,ptr,sync::atomic::{AtomicU32,Ordering}};
const EOPNOTSUPP:i32=-95;
const ENODEV:i32=-19;
const NVKMS:u32=0;
thread_local!{
    static FAIL:Cell<i32>=Cell::new(0);
    static BACKING:Cell<*mut c_void>=Cell::new(ptr::null_mut());
}
struct Memory {bar1_gate:AtomicU32,bar1_phys:u64,is_vidmem:u8,pages:*mut u8}
struct Device {pci:*mut u8}
#[repr(C)]
struct Gem {base:b::drm_gem_object,device:*mut Device,memory:*mut Memory,kind:u32,fbdev_client:bool}
struct GemRef(*mut Gem);
impl Drop for GemRef {
    fn drop(&mut self){unsafe{put_object(self.0.cast())}}
}
unsafe fn put_object(obj:*mut b::drm_gem_object){unsafe{(*obj).refcount.refcount-=1;}}
fn err_ptr<T>(errno:i32)->*mut T{errno as isize as *mut T}
struct DeviceAccess;
impl DeviceAccess {
    fn enter(_: *mut u8)->Result<Self,i32>{Ok(Self)}
}
mod b {
    use super::*;
    pub type drm_device=u8;
    pub type dma_buf=u8;
    pub static mut __this_module:u8=0;
    pub struct Refs {pub refcount:u32}
    pub struct drm_gem_object {pub dev:*mut u8,pub refcount:Refs,pub size:usize,pub resv:*mut u8}
    pub fn drm_gem_create_mmap_offset(_: *mut drm_gem_object)->i32 {
        if FAIL.get()==-12 {-12} else {0}
    }
    pub fn drm_gem_prime_export(_: *mut drm_gem_object,_:i32)->*mut u8 {unreachable!()}
}
mod fence {
    pub fn try_get(r:*mut u32)->bool{unsafe{*r+=1};true}
}
mod drm_ext {
    use super::*;
    pub fn drm_gem_prime_import(_: *mut u8,_:*mut u8)->*mut b::drm_gem_object{err_ptr(-95)}
}
fn nv_rs_dmabuf_export_gem(pci:*mut u8,phys:u64,size:u64,flags:i32,obj:*mut c_void,
                           owner:*mut u8,resv:*mut u8,_:unsafe fn(*mut c_void))->*mut u8 {
    assert_eq!((phys,size,flags),(0x10000,4096,2));
    assert!(!pci.is_null() && !resv.is_null());
    assert_eq!(owner,&raw mut b::__this_module);
    if FAIL.get()!=0 {return err_ptr(FAIL.get())}
    BACKING.set(obj);
    ptr::dangling_mut()
}
fn nv_rs_dmabuf_import_gem(_: *mut u8,owner:*mut u8)->*mut c_void {
    assert_eq!(owner,&raw mut b::__this_module);
    BACKING.get()
}
mod adapter {use super::*;
"""

PRIME_MAIN = r"""
fn main(){
    let mut dev=0u8;
    let mut other=0u8;
    let mut memory=Memory{bar1_gate:AtomicU32::new(1),bar1_phys:0x10000,is_vidmem:1,pages:ptr::null_mut()};
    let mut device=Device{pci:ptr::dangling_mut()};
    let mut gem=Gem{base:b::drm_gem_object{dev:&raw mut dev,refcount:b::Refs{refcount:1},
        size:4096,resv:ptr::dangling_mut()},device:&raw mut device,
        memory:&raw mut memory,kind:NVKMS,fbdev_client:false};
    let obj=(&raw mut gem).cast();
    unsafe {
        assert_eq!(adapter::gem_export(obj,2),err_ptr(ENODEV));
        memory.bar1_gate.store(0,Ordering::Release);
        for error in [-12,-16] {
            FAIL.set(error);
            assert_eq!(adapter::gem_export(obj,2),err_ptr(error));
            assert_eq!(gem.base.refcount.refcount,1);
        }
        FAIL.set(0);
        let buf=adapter::gem_export(obj,2);
        assert_eq!(gem.base.refcount.refcount,2);
        assert_eq!(adapter::gem_prime_import(&raw mut other,buf),err_ptr(-95));
        assert_eq!(adapter::gem_prime_import(&raw mut dev,buf),obj);
        assert_eq!(gem.base.refcount.refcount,3);
        put_object(obj);
        adapter::release_prime_gem(BACKING.get());
        assert_eq!(gem.base.refcount.refcount,1);
    }
}
"""


FAULTS = r"""
use std::{ptr, sync::Mutex};
mod kernel {
    macro_rules! pr_info { ($($arg:tt)*) => { let _ = format_args!($($arg)*); } }
    pub(crate) use pr_info;
}
struct Node { start:u64 }
struct Offset { vm_node:Node }
struct Inode { i_mapping:*mut u8 }
struct Dev { gpu_id:u32, anon_inode:*mut Inode }
struct Count { refcount:u32 }
struct Obj { dev:*mut Dev, vma_node:Offset, size:usize, refcount:Count }
struct Gem { base:Obj, device:*mut Dev, fault_next:*mut Gem, fault_linked:bool }
struct GemRef(*mut Gem);
impl Drop for GemRef {
    fn drop(&mut self) {
        assert!(BAR1_FAULTS.0.try_lock().is_ok());
        unsafe { (*self.0).base.refcount.refcount-=1; }
    }
}
mod fence {
    pub unsafe fn try_get(count:*mut u32)->bool {
        unsafe {
            if *count==0 {return false}
            *count+=1;
        }
        true
    }
}
struct Bar1Faults { head:*mut Gem }
unsafe impl Send for Bar1Faults {}
struct Registry(Mutex<Bar1Faults>);
impl Registry {
    fn lock(&self)->std::sync::MutexGuard<'_,Bar1Faults> {self.0.lock().unwrap()}
}
static BAR1_FAULTS:Registry=Registry(Mutex::new(Bar1Faults{head:ptr::null_mut()}));
static ZAPPED:Mutex<Vec<i64>>=Mutex::new(Vec::new());
mod b {
    use super::*;
    pub const PAGE_SHIFT:u32=12;
    pub unsafe fn unmap_mapping_range(mapping:*mut u8,start:i64,size:i64,cows:i32) {
        assert!(BAR1_FAULTS.0.try_lock().is_ok());
        assert_eq!((size,cows),(16384,1));
        let gem=mapping.cast::<Gem>();
        unsafe {
            assert_eq!((*gem).base.refcount.refcount,2);
            assert!(!(*gem).fault_linked);
        }
        ZAPPED.lock().unwrap().push(start);
    }
}
mod drm { use super::*;
"""

FAULTS_MAIN = r"""
pub(super) fn test(){
    let mut one=Inode{i_mapping:ptr::null_mut()};
    let mut two=Inode{i_mapping:ptr::null_mut()};
    let mut dev=Dev{gpu_id:7,anon_inode:&raw mut one};
    let mut second=Dev{gpu_id:8,anon_inode:&raw mut two};
    let new=|device,start,refs| Gem{
        base:Obj{dev:device,vma_node:Offset{vm_node:Node{start}},size:16384,
                 refcount:Count{refcount:refs}},
        device,fault_next:ptr::null_mut(),fault_linked:false};
    let mut a=new(&raw mut dev,5,1);
    let mut b=new(&raw mut second,17,1);
    let mut dead=new(&raw mut dev,101,0);
    let mut closed=new(&raw mut dev,117,1);
    unsafe {
        (*dev.anon_inode).i_mapping=(&raw mut a).cast();
        (*second.anon_inode).i_mapping=(&raw mut b).cast();
    }
    unsafe {
        let mut registry=BAR1_FAULTS.lock();
        for gem in [&raw mut a,&raw mut closed,&raw mut b,&raw mut a,&raw mut dead] {
            registry.track(gem);
        }
        assert_eq!(registry.remove(|g|g==&raw mut closed),Some(&raw mut closed));
    }
    zap_bar1(7);
    zap_bar1(7);
    assert_eq!(*ZAPPED.lock().unwrap(),[5<<12]);
    assert!(b.fault_linked && !a.fault_linked && !dead.fault_linked);
    assert_eq!(a.base.refcount.refcount,1);
    unsafe {BAR1_FAULTS.lock().track(&raw mut a);}
    zap_bar1(8);
    zap_bar1(7);
    assert_eq!(*ZAPPED.lock().unwrap(),[5<<12,17<<12,5<<12]);
    assert!(BAR1_FAULTS.lock().head.is_null());
}
}
fn main(){drm::test()}
"""
