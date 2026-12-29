#!/usr/bin/env python3
"""Exercise the native 0x0040 allocator, rollback and GEM compression reply."""

from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "offline"))
from native_fixture import KERNEL, function, run_rust_case  # noqa: E402


class NativeScanout(unittest.TestCase):
    def test_flags_address_and_rollback(self):
        src = (KERNEL / "nvidia-modeset/modeset_memory_native.rs").read_text()
        ops = (KERNEL / "nvidia-modeset/modeset_rm_native.rs").read_text()
        memory = src[src.index("pub(super) struct Memory {"):src.index("struct Vram {")]
        memory = memory[:memory.rindex("#[repr(C)]")].replace("pub(super)", "pub(crate)")
        packet = src[src.index("#[repr(C)]\nstruct RmAlloc"):src.index("const _: () =")]
        free = ops[ops.index("#[repr(C)]\nstruct Free"):ops.index("#[repr(C)]\nstruct Duplicate")]
        run_rust_case(r"""
#![allow(dead_code,unused_unsafe)]
use std::{ptr, ffi::c_void, cell::{Cell,RefCell}};
const DEVICE:u32=1;
const SUBDEVICE:u32=2;
const MEMORY_BASE:u32=0x90000;
const CONTEXT_BASE:u32=0xa0000;
const RM_VIDMEM:u32=0x40;
const FREE:u32=0;
const INITIAL_STATUS:u32=0xffff;
thread_local! {
    static EVENTS: RefCell<Vec<u32>> = RefCell::new(Vec::new());
    static BIND_OK: Cell<bool> = Cell::new(true);
    static BAR: Cell<u64> = Cell::new(0x20000000);
    static STATUS: Cell<u32> = Cell::new(0);
    static FAIL_HANDLE: Cell<u32> = Cell::new(0);
    static TRACK: Cell<bool> = Cell::new(true);
    static RETIRED: Cell<Option<bool>> = Cell::new(None);
    static NEXT: Cell<u64> = Cell::new(4);
}
mod kernel {
    macro_rules! pr_warn { ($($arg:tt)*) => {{}} }
    pub(crate) use pr_warn;
    pub mod bindings { pub fn __printk_ratelimit(_: *const u8) -> i32 { 0 } }
}
mod trace {
    pub enum Failure { RmFree }
    pub fn failure(_:Failure, status:i64, _:u32) { super::event(status as u32); }
}
fn event(v:u32) { EVENTS.with(|log|log.borrow_mut().push(v)); }
fn events() -> Vec<u32> { EVENTS.with(|log|log.take()) }
#[derive(Default)]
struct Vram { bar1:u64, size:u64, offset:u64, token:u64, kind:u8 }
use std::sync::atomic::{AtomicPtr, AtomicU32};
const PAGE:u64 = 4096;
const NO_SCANOUT:u32 = 1;
const FORCE_SYSMEM:u32 = 1 << 31;
enum PageCache { Cached }
mod bindings { #[allow(non_camel_case_types)] pub type page = u8; pub const ENOMEM:u32=12; }
struct Pages(Vec<*mut bindings::page>);
impl Pages { fn allocate(count:usize,_:bool)->Option<Self> { Some(Self(vec![ptr::null_mut(); count])) } }
enum Backing { Local(Pages) }
type KBox<T> = Box<T>;
fn nv_rs_modeset_max_alloc_mb()->u32 { 512 }
struct Display { identity:(u32,u64), rm_open:bool, rm_disp_ready:bool, gpu_id:u32, h_client:u32, caps:Caps }
struct Caps { generic_page_kind:u8, window_channel_class:u32, bar1_phys:u64 }
fn kms_next_handle()->u64 {
    let id = NEXT.get();
    if id > 0xffff { NEXT.set(id+1) }
    id
}
fn nv_rs_modeset_scanout_slot_busy(_:u32,_:u32,slot:u16)->bool { slot == 4 }
fn nv_rs_modeset_track_vram(gpu:u32,client:u32,identity:(u32,u64),slot:u16,token:u64)->bool {
    assert_eq!((gpu,client,slot,token,identity),(7,1,4,23,(1,2)));
    TRACK.get()
}
unsafe fn nv_rs_modeset_retire_vram(gpu:u32,token:u64,confirmed:bool) {
    assert_eq!((gpu,token),(7,23));
    assert!(RETIRED.replace(Some(confirmed)).is_none());
}
fn nv_rs_modeset_vram_alloc(_:u32,size:u64,_:u64,_:u32,v:&mut Vram)->i32 {
    v.token=23; v.size=size; 0
}
unsafe fn nv_rs_modeset_op(_: *mut c_void, p:*mut c_void) {
    let p = unsafe { &mut *p.cast::<Free>() };
    event(p.handle);
    assert_eq!(p.status, INITIAL_STATUS);
    if STATUS.get() != INITIAL_STATUS {
        p.status = if FAIL_HANDLE.get() == p.handle {0x40} else {STATUS.get()};
    }
}
fn kms_rm_alloc_sized(_:u32,_:u32,_:u32,class:u32,p:*mut c_void,n:u32)->u32 {
    let p = unsafe { &mut *p.cast::<RmAlloc>() };
    assert_eq!((class,n,p.flags,p.alignment),(0x40,128,0,65536));
    assert_eq!(std::mem::size_of::<RmAlloc>(),128);
    assert_eq!(p.attributes, 2<<27);
    p.offset = 0;
    0
}
fn nv_rs_modeset_query_rm_mem(_:u32,_:u32,v:&mut Vram)->i32 { v.bar1 = BAR.get(); 0 }
fn nv_rs_modeset_vram_bar1_info(_:u32,_:u64,_:u64,_:&mut u64)->i32 { -19 }
fn nv_rs_rmapi_register_offscreen_pages(client:u32,device:u32,handle:u32,gpu:u32,pages:&[*mut u8])->Result<(),i32> {
    assert_eq!((client,device,handle,gpu,pages.len()),(1,DEVICE,MEMORY_BASE+4,7,16));
    Ok(())
}
fn nv_rs_rmapi_register_kms_pages(client:u32,device:u32,handle:u32,gpu:u32,pages:&[*mut u8])->Result<u64,i32> {
    assert_eq!((client,device,handle,gpu,pages.len()),(1,DEVICE,MEMORY_BASE+4,7,16));
    Ok(0xbeef0000)
}
fn nv_rs_modeset_gsp_register_mem(_:u32,_:u32,_:u32,_:u32,_:u32,_:u64,_:u64,_:u32,_:u32)->u32 { 0 }
fn nv_rs_modeset_gsp_alloc_ctxdma(_:u32,_:u32,_:u32,_:u32,_:u32,_:u32,_:u32,_:u64,_:u64)->u32 { 0 }
fn kms_display_bind_ctxdma(_:&Display,_:u32)->bool { BIND_OK.get() }
fn nv_rs_modeset_vram_free(gpu:u32,token:u64) { assert_eq!((gpu,token),(7,23));event(23) }
struct Entry { memory: Memory, _pages: Option<Backing> }
impl Entry {
    fn allocate(memory:Memory, _:Option<Pages>) -> Option<Box<Self>> {
        Some(Box::new(Self { memory, _pages: None }))
    }
}
""" + memory + free + packet + function(ops, "kms_rm_free") + "\n" +
                 "\n".join(function(src, name) for name in ("next_handle","register_offscreen","attach_ctxdma","register_scanout","attach_host_scanout","alloc_rm","alloc_vram","align_size","release_scanout")) +
                 function(src[src.index("pub(super) fn allocate("):], "allocate") +
                 "\nimpl Entry {\n" + function(src, "release_gpu", "    ") + "\n}\n" + r"""
fn main() {
    let mut d = Display { identity:(1,2),rm_open:true,rm_disp_ready:true,gpu_id:7,h_client:1,
        caps:Caps{generic_page_kind:6,window_channel_class:0xc57e,bar1_phys:1} };
    // A successful request reports actual compression on all three backing paths.
    for (bar,flags,video,token) in [(0x20000000,0,1,0), (0,0,1,23), (0,NO_SCANOUT,0,0), (0x20000000,FORCE_SYSMEM,0,0)] {
        BAR.set(bar);
        let mut published = false;
        allocate(&d,65536,1,1,flags,|entry| {
            published = true;
            let m = &entry.memory;
            assert_eq!((m.is_vidmem, m.vram_token, m.block_linear, m.compressible), (video, token, 1, 0));
            assert_eq!(entry._pages.is_some(),flags != 0);
            if flags==FORCE_SYSMEM { assert_eq!(m.rm_ctxdma_handle,CONTEXT_BASE+4); }
            if flags==NO_SCANOUT { assert_eq!(m.rm_mem_handle,MEMORY_BASE+4); }
            entry.release_gpu(&d);
            ptr::null_mut()
        });
        assert!(published);
        events();
        RETIRED.take();
    }
    BAR.set(0x20000000);
    let memory = alloc_rm(&d, 65536, 0, 0).unwrap().unwrap();
    assert!(memory.vram_resolved && memory.vram_offset == 0 && memory.bar1_phys == BAR.get());
    Entry{memory,_pages:None}.release_gpu(&d);
    assert_eq!(events(), [0xa0004,0x90004]);
    BAR.set(0);
    assert!(alloc_rm(&d,65536,0,0).unwrap().is_none());
    assert_eq!(events(), [0x90004]);
    BAR.set(0x20000000);
    BIND_OK.set(false);
    assert!(alloc_rm(&d,65536,0,0).is_err());
    assert_eq!(events(), [0xa0004,0x90004]);
    d.caps.window_channel_class=0xca7e;
    let memory = alloc_rm(&d,65536,1,0).unwrap().unwrap();
    assert_eq!(memory.rm_ctxdma_handle,0);
    Entry{memory,_pages:None}.release_gpu(&d);
    assert_eq!(events(), [0xa0004,0x90004]);
    for status in [0,0x57,0x40,INITIAL_STATUS] {
        STATUS.set(status);
        let ok = kms_rm_free(1,2,3);
        assert_eq!(ok, status == 0 || status == 0x57);
        assert_eq!(events(), if ok {vec![3]} else {vec![3,status]});
    }
    STATUS.set(0);
    d.caps.window_channel_class=0xc57e;
    for bind in [true,false] {
        BIND_OK.set(bind);
        for failed in [0xa0004,0x90004,0] {
            FAIL_HANDLE.set(failed);
            let result=alloc_vram(&d,65536,0,0);
            if bind { Entry{memory:result.unwrap().unwrap(),_pages:None}.release_gpu(&d); }
            else { assert!(result.is_err()); }
            assert_eq!(RETIRED.take(),Some(failed==0));
            assert_eq!(events().into_iter().filter(|&x|x!=0x40).collect::<Vec<_>>(),[0xa0004,0x90004]);
        }
    }
    // A host scanout's memory descriptor owns the DMA map. An unconfirmed
    // context must keep that descriptor even after a partial bind failure.
    for bind in [true,false] {
        BIND_OK.set(bind);
        for fail in [0xa0004,0] {
            FAIL_HANDLE.set(fail);
            let mut published=false;
            allocate(&d,65536,0,0,FORCE_SYSMEM,|entry| {
                published=true;
                entry.release_gpu(&d);
                ptr::null_mut()
            });
            assert_eq!(published,bind);
            if fail!=0 {assert_eq!(events(),[0xa0004,0x40]);}
            else {assert_eq!(events(),[0xa0004,0x90004]);}
        }
    }
    // C9 direct scanout survives an unbound context, but retains the backing if FREE failed.
    d.caps.window_channel_class=0xca7e;
    FAIL_HANDLE.set(0xa0004);
    let memory=alloc_vram(&d,65536,0,0).unwrap().unwrap();
    assert_eq!(memory.rm_ctxdma_handle,0);
    Entry{memory,_pages:None}.release_gpu(&d);
    assert_eq!(RETIRED.take(),Some(false));
    events();
    // Allocation of the retention record must precede publication to RM.
    TRACK.set(false);
    assert!(alloc_vram(&d,65536,0,0).is_err());
    assert_eq!(events(),[23]);
    // A normal 0x40 framebuffer has no kernel token to release or retain.
    BIND_OK.set(true);
    FAIL_HANDLE.set(0x90004);
    Entry{memory:alloc_rm(&d,65536,0,0).unwrap().unwrap(),_pages:None}.release_gpu(&d);
    assert_eq!(RETIRED.take(),None);
    NEXT.set(0x1_0004);
    assert_eq!(next_handle(&d),Some(0x1_0005));
}
""", "modeset_vram_free_and_rollback")

    def test_gem_reply_changes_only_on_success(self):
        source = (KERNEL / "nvidia-drm/drm_gem_native.rs").read_text()
        ioctl = function(source, "nv_rs_ioctl_gem_alloc_nvkms_memory")
        run_rust_case(r"""
#![allow(non_camel_case_types,unused_unsafe)]
use std::{ffi::c_void, ptr, cell::Cell};
fn nv_rs_drm_modeset_enabled() -> bool { true }
mod b {
    pub const PAGE_SIZE: u32 = 4096;
    pub struct drm_file;
    pub struct drm_device { pub dev_private: *mut std::ffi::c_void }
}
struct Device { kms: *mut Memory }
struct Memory { compressible: u8 }
struct Gem { memory: *mut Memory }
struct GemRef(Box<Gem>);
thread_local! {
    static RESULT: Cell<i32> = const { Cell::new(0) };
}
impl GemRef {
    fn from_allocation(gem:Gem)->Result<Self,i32> { Ok(Self(Box::new(gem))) }
    fn create_handle(&self, _: *mut b::drm_file, _: &mut u32) -> i32 { RESULT.get() }
}
struct DeviceAccess;
impl DeviceAccess { fn enter(_: *mut b::drm_device)->Result<Self,i32> { Ok(Self) } }
const EOPNOTSUPP:i32 = -95;
fn nv_rs_drm_validate_gem_alloc_nvkms(_:u8,_:u16,_:u32,size:u64,_:u64,out:&mut u64)->i32 {
    *out = size; 0
}
fn nv_rs_gem_create_nvkms(dev:*mut Device, size:u64, _:u8, hint:u8, _:u32)->Gem {
    assert_eq!((size,hint), (4096,1));
    // SAFETY: The fixture keeps dev live until the ioctl returns.
    Gem { memory: unsafe { (*dev).kms } }
}
mod ioctl {
use super::*;
""" + source[source.index("fn ioctl_result("):source.index("#[repr(C)]\nstruct Import {")] +
            "unsafe " + ioctl + r"""
pub(super) fn exercise() {
    for (status,actual,written) in [(0,0,0),(-22,0,1),(0,1,1)] {
        RESULT.set(status);
        let mut memory = Memory { compressible: actual };
        let mut device = Device { kms: &mut memory };
        let mut drm = b::drm_device { dev_private: ptr::from_mut(&mut device).cast() };
        let mut p = Allocate { size:4096, compressible:1, handle:0, block_linear:0, pad0:0, flags:0, pad1:0 };
        // SAFETY: All pointers are typed fixture objects live for this call.
        let result = unsafe { nv_rs_ioctl_gem_alloc_nvkms_memory(
            &mut drm, ptr::from_mut(&mut p).cast(), &mut b::drm_file) };
        assert_eq!((result, p.compressible), (status, written));
    }
}
}
fn main() { ioctl::exercise() }
""", "gem_alloc_nvkms_compressible")


if __name__ == "__main__":
    unittest.main()
