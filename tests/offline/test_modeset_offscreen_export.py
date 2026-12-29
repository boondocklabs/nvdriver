# SPDX-License-Identifier: MIT
"""Check the retained and transient RM export paths for offscreen pages."""
import unittest

from native_fixture import KERNEL, function, run_rust_case


class OffscreenExport(unittest.TestCase):
    def test_offscreen_buffer_exports_to_an_rm_fd(self):
        memory = (KERNEL / "nvidia-modeset/modeset_memory_native.rs").read_text()
        methods = "\n".join(function(memory, name) for name in
                            ("next_handle", "register_offscreen", "export_fd"))
        run_rust_case(MOCK + methods + MAIN, "offscreen_export")


MOCK = r"""
#![allow(non_camel_case_types, unused_unsafe)]
use std::cell::Cell;
mod bindings { pub type page = u8; pub const ENOMEM: u32 = 12; }
const DEVICE:u32=1;
const RM_EXPORT:u32=2;
const MEMORY_BASE:u32=0x90000;
const EINVAL:i32=-22;
const PAGE:u64=4096;
struct Display {h_client:u32, gpu_id:u32}
struct Memory {
    size:u64, rm_mem_handle:u32, page_count:u32, is_vidmem:u8, pages:*mut *mut u8,
}
thread_local! {
    static SLOT:Cell<u32>=Cell::new(0);
    static PINS:Cell<u32>=Cell::new(0);
    static REGISTER:Cell<i32>=Cell::new(0);
    static EXPORT:Cell<u32>=Cell::new(0);
    static FREE_OK:Cell<bool>=Cell::new(true);
    static NEXT:Cell<u64>=Cell::new(0x10001);
}
fn kms_next_handle()->u64 {
    let id=NEXT.get(); NEXT.set(id+1); id
}
fn nv_rs_modeset_scanout_slot_busy(_:u32,_:u32,slot:u16)->bool {
    SLOT.get()==MEMORY_BASE+u32::from(slot)
}
fn nv_rs_rmapi_register_offscreen_pages(client:u32,device:u32,handle:u32,gpu:u32,pages:&[*mut u8])->Result<(),i32>{
    assert_eq!((client,device,gpu,pages.len()),(4,1,7,2));
    assert_ne!(pages[0],pages[1]);
    if REGISTER.get()!=0 {return Err(REGISTER.get())}
    assert_eq!(SLOT.replace(handle),0);
    PINS.set(PINS.get()+1);
    Ok(())
}
fn control(display:&Display,cmd:u32,packet:&mut [u32;6])->u32 {
    assert_eq!((display.h_client,cmd),(4,RM_EXPORT));
    assert_ne!(SLOT.get(),0);
    assert_eq!(*packet,[1,DEVICE,DEVICE,SLOT.get(),41,0]);
    if EXPORT.get()==0 {PINS.set(PINS.get()+1);}
    EXPORT.get()
}
fn kms_rm_free(client:u32,device:u32,handle:u32)->bool {
    assert_eq!((client,device,handle),(4,DEVICE,SLOT.get()));
    if !FREE_OK.get() {return false}
    PINS.set(PINS.get()-1);
    SLOT.set(0);
    true
}
"""

MAIN = r"""
fn main(){
    let display=Display{h_client:4,gpu_id:7};
    let mut storage=[0u8,1]; let mut pages=[&raw mut storage[0], &raw mut storage[1]];
    let handle=register_offscreen(&display,&pages).unwrap();
    let mut m=Memory{size:2*PAGE,page_count:2,rm_mem_handle:handle,is_vidmem:0,pages:pages.as_mut_ptr()};
    assert_eq!(export_fd(&display,&m,41),0);
    assert_eq!((PINS.get(),SLOT.get()),(2,handle));
    PINS.set(PINS.get()-1); // fd closed
    EXPORT.set(0x57);
    assert_eq!(export_fd(&display,&m,41),EINVAL);
    assert_eq!(PINS.get(),1);
    assert!(kms_rm_free(4,DEVICE,handle));
    m.rm_mem_handle=0;
    assert_eq!(export_fd(&display,&m,41),EINVAL);
    assert_eq!((PINS.get(),SLOT.get()),(0,0));
    EXPORT.set(0);
    for err in [-12,-95] {
        REGISTER.set(err);
        assert_eq!(export_fd(&display,&m,41),err);
        assert_eq!((PINS.get(),SLOT.get()),(0,0));
    }
    REGISTER.set(0);
    assert_eq!(export_fd(&display,&m,41),0);
    assert_eq!((PINS.get(),SLOT.get()),(1,0));
    PINS.set(0); // fd closed
    FREE_OK.set(false);
    let next=NEXT.get();
    assert_eq!(export_fd(&display,&m,41),0);
    assert_eq!(PINS.get(),2);
    NEXT.set(next);
    assert_eq!(next_handle(&display),Some(next+1));
    m.is_vidmem=1;
    assert_eq!(export_fd(&display,&m,41),EINVAL);
}
"""
