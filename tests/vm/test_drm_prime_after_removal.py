"""Exercise PRIME callbacks both sides of unplug and race two imports to map shared host memory."""
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "offline"))
from native_fixture import KERNEL, function, run_rust_case  # noqa: E402


class PrimeRemovalTests(unittest.TestCase):
    def test_prime_lifetime_and_shared_mapping(self):
        gem = (KERNEL / "nvidia-drm/drm_gem_native.rs").read_text()
        methods = function(gem, "pin_bar1") + "\n" + "\n".join("unsafe " + function(gem, name) for name in (
            "enter_backing", "gem_pin", "nv_rs_gem_get_sg_table", "map_memory", "gem_vmap",
        ))
        run_rust_case(r"""
#![allow(non_camel_case_types, dead_code, unused_unsafe)]
use std::{cell::Cell, ptr, sync::atomic::{AtomicPtr,AtomicU32,AtomicUsize,Ordering}};
type c_void = u8;
const NVKMS:u32=0;
const USERMEMORY:u32=1;
const DMABUF:u32=2;
const EINVAL:i32=-22;
const EOPNOTSUPP:i32=-95;
const ENODEV:i32=-19;
const ENOMEM:i32=-12;
thread_local! {
    static GONE:Cell<bool>=Cell::new(false);
    static OTHER:Cell<*mut Gem>=Cell::new(ptr::null_mut());
    static WINNER:Cell<*mut u8>=Cell::new(ptr::null_mut());
    static MAPS:Cell<usize>=Cell::new(0);
    static UNMAPPED:Cell<usize>=Cell::new(0);
    static ACCESS:Cell<usize>=Cell::new(0);
}
struct DeviceAccess;
impl DeviceAccess {
    fn enter(_:usize)->Result<Self,i32> {
        if GONE.get() {return Err(ENODEV);}
        ACCESS.set(ACCESS.get()+1);
        Ok(Self)
    }
}
impl Drop for DeviceAccess {
    fn drop(&mut self) { ACCESS.set(ACCESS.get()-1); }
}
#[derive(Default)]
struct Memory {
    is_vidmem:u8, bar1_phys:u64, size:u64, pages:*mut *mut u8, page_count:u32,
    cpu_cache:Cache, kmap_addr:AtomicPtr<c_void>, bar1_gate:AtomicU32,
}
#[derive(Default)]
struct Cache;
impl Cache {fn apply(&self, x:u32)->u32{x}}
#[derive(Default)]
struct Gem {
    dev:usize, kind:u32, host_pages:bool, memory:*mut Memory, user_pages:*mut *mut u8,
    user_pages_count:usize, fbdev_client:bool, fbdev_maps:AtomicUsize,
}
impl Gem {
    fn new(mem:&mut Memory)->Self {
        Self{memory:mem,host_pages:mem.is_vidmem==0 && !mem.pages.is_null(),..Self::default()}
    }
}
mod b {
    use super::*;
    pub type drm_gem_object=Gem;
    pub type sg_table=u8;
    #[derive(Default)] pub struct Address {pub vaddr:*mut u8}
    #[derive(Default)] pub struct iosys_map {pub is_iomem:bool,pub __bindgen_anon_1:Address}
    pub fn drm_prime_pages_to_sg(_:usize,pages:*mut *mut u8,count:u32)->*mut sg_table {
        assert_eq!(count,2);
        assert!(!pages.is_null());
        pages.cast()
    }
    pub fn iounmap(_: *mut u8) { unreachable!() }
}
fn err_ptr(code:i32)->*mut u8 {code as isize as *mut u8}
fn io_map_wc(_:u64,_:usize)->*mut u8{unreachable!()}
fn kernel_page_protection()->u32{0}
fn vmap(pages:*mut *mut u8,count:u32,flags:usize,_:u32)->*mut u8 {
    assert_eq!((count,flags),(2,4));
    assert!(!pages.is_null());
    let id = MAPS.get()+1;
    MAPS.set(id);
    let other=OTHER.replace(ptr::null_mut());
    if !other.is_null() {
        let mut map=b::iosys_map::default();
        assert_eq!(unsafe{gem_vmap(other,&mut map)},0);
        WINNER.set(map.__bindgen_anon_1.vaddr);
    }
    id as *mut u8
}
fn vunmap(addr:*mut u8){assert_eq!(UNMAPPED.replace(addr as usize),0);}
""" + methods + r"""
fn check(gem:&mut Gem, pin:i32, sg:i32, vmap:i32) {
    let mut map=b::iosys_map::default();
    unsafe {
        assert_eq!(gem_pin(gem),pin);
        let table=nv_rs_gem_get_sg_table(gem);
        let expected=if sg!=0 {err_ptr(sg)} else if gem.kind==NVKMS {
            (*gem.memory).pages.cast()
        } else {gem.user_pages.cast()};
        assert_eq!(table,expected);
        assert_eq!(gem_vmap(gem,&mut map),vmap);
        assert_eq!(map.__bindgen_anon_1.vaddr.is_null(),vmap!=0);
        assert_eq!(ACCESS.get(),0);
    }
}
fn main(){
    let sys=||Memory{pages:ptr::dangling_mut(),page_count:2,..Default::default()};
    let mut memory=sys();
    let mut host=Gem::new(&mut memory);
    let mut bare=Memory::default();
    let mut empty=Gem::new(&mut bare);
    let mut vram=Memory{is_vidmem:1,bar1_phys:4096,..Default::default()};
    let mut video=Gem::new(&mut vram);
    let mut user=Gem{kind:USERMEMORY,user_pages:ptr::dangling_mut(),user_pages_count:2,..Default::default()};
    let mut dma=Gem{kind:DMABUF,..Default::default()};
    check(&mut host,0,0,0);
    check(&mut empty,EOPNOTSUPP,EINVAL,EINVAL);
    check(&mut video,EOPNOTSUPP,EOPNOTSUPP,EOPNOTSUPP);
    check(&mut user,0,0,EINVAL);
    check(&mut dma,EINVAL,EINVAL,EINVAL);
    GONE.set(true);
    for _ in 0..2 {
        check(&mut host,0,0,0);
        check(&mut empty,ENODEV,ENODEV,ENODEV);
        check(&mut video,ENODEV,ENODEV,ENODEV);
        empty.memory=ptr::null_mut();
        video.memory=ptr::null_mut();
    }
    check(&mut user,0,0,ENODEV);
    check(&mut dma,EINVAL,EINVAL,ENODEV);
    assert_eq!((MAPS.get(),UNMAPPED.get()),(1,0));
    let mut shared=sys();
    let mut one=Gem::new(&mut shared);
    let mut two=Gem::new(&mut shared);
    OTHER.set(&raw mut two);
    let mut map=b::iosys_map::default();
    assert_eq!(unsafe{gem_vmap(&raw mut one,&mut map)},0);
    assert_eq!(map.__bindgen_anon_1.vaddr,WINNER.get());
    assert_eq!(shared.kmap_addr.load(Ordering::Acquire),WINNER.get());
    assert_eq!((MAPS.get(),UNMAPPED.get()),(3,2));
}
""", "drm_prime_after_removal")


if __name__ == "__main__":
    unittest.main()
