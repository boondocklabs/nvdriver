# SPDX-License-Identifier: MIT
"""Exercise retained NVKMS parents and memory replay against a recording GSP."""
import unittest

from native_fixture import KERNEL, run_rust_case


class ModesetReplay(unittest.TestCase):
    def test_restart_preserves_handles_and_refuses_recycled_backings(self):
        route = (KERNEL.parent / "src/nvidia/kernel/gsp_route.rs").read_text()
        rec = route[route.index("struct ModesetMemRec {"):route.index("impl ModesetMemRec {")]
        replay = route[route.index("const KMS_DEVICE:"):route.index("fn modeset_may_have_client(")]
        replay = replay[:replay.rindex("#[inline]")]
        run_rust_case(MOCK + "#[derive(Clone,Copy)]\n" + rec + replay + MAIN, "modeset_replay")


MOCK = r"""
use std::cell::{Cell, RefCell};
const GPU:u32=0x100;
const CLIENT:u32=0xc1d00000;
const KERNEL_MODESET_OWNER:u64=10;
const ST_INVALID_CLIENT:u32=1;
const ST_INVALID_OBJECT_HANDLE:u32=2;
const ST_INVALID_STATE:u32=3;
const DMA:u32=0x80008;
const VIDEO:u32=0x90002;
const MODESET_MEM_SLOTS:usize=4;
const BUFFER:ModesetMemRec=ModesetMemRec{used:true,gpu:GPU,client:CLIENT,h_device:KMS_DEVICE,
    h_mem:VIDEO,is_vidmem:true,phys_addr:0x1600000,size:65536,pte_kind:0};
static mut MODESET_MEMS:[ModesetMemRec;MODESET_MEM_SLOTS]=[
    ModesetMemRec{client:CLIENT+1,..BUFFER},ModesetMemRec{gpu:GPU+1,..BUFFER},
    ModesetMemRec{h_mem:DMA,is_vidmem:false,phys_addr:0x2000,size:4096,..BUFFER},BUFFER];
mod nv_rs_core {pub mod rmapi {
    pub mod gpu {#[derive(PartialEq)] pub enum Kind {Device,Subdevice,BinaryApi}}
    pub mod memory {pub enum Backing {Video{offset:u64,bytes:u64,scatter_id:u32}}}
}}
use nv_rs_core::rmapi::{gpu::Kind,memory::Backing};
struct Server(u64);
impl Server {
    fn client_owner(&self,_:u32)->Option<u64>{Some(self.0)}
    fn resource_meta(&self,_:u32,h:u32)->Option<(u32,u32,bool)>{
        let class=match h{KMS_DEVICE=>0x80,KMS_SUBDEVICE=>0x2080,KMS_DISP_COMMON=>0x73,
            KMS_NVDISPLAY=>0xc570,KMS_SF_USER=>0xc371,_=>return None};
        Some((class,0,false))
    }
    fn resource_instance_id(&self,_:u32,h:u32)->Option<u64>{Some(u64::from(h))}
}
struct Entry {gpu_id:u32,parent:u32,kind:Kind}
struct Event {client:u32,gpu_id:u32,source:u32,handle:u32,class:u32,notify_index:u32}
struct Events {events:[Option<Event>;1]}
struct Memory(u64);
struct Object {gpu:u32,backing:Backing}
impl Memory {
    fn find(&self,c:u32,h:u32)->Option<Object>{
        assert_eq!((c,h),(CLIENT,VIDEO));
        Some(Object{gpu:GPU,backing:Backing::Video{offset:self.0,bytes:65536,scatter_id:0}})
    }
}
struct Classes {events:Events,memory:Memory}
impl Classes {
    fn find(&self,c:u32,h:u32)->Option<Entry>{
        let (parent,kind)=match h{KMS_DEVICE=>(c,Kind::Device),KMS_SUBDEVICE=>(KMS_DEVICE,Kind::Subdevice),
            KMS_SF_USER=>(KMS_SUBDEVICE,Kind::BinaryApi),_=>(KMS_DEVICE,Kind::BinaryApi)};
        Some(Entry{gpu_id:GPU,parent,kind})
    }
}
struct Node {server:Server,classes:Classes}
#[derive(Clone,Copy)]
struct Mirror {gpu:u32,owner:u64,parent:u32,class:u32,object:u32}
thread_local! {
    static LOG: RefCell<Vec<Mirror>>=const{RefCell::new(Vec::new())};
    static FAIL: Cell<u32>=const{Cell::new(0)};
    static NOTIFIED: Cell<bool>=const{Cell::new(false)};
}
fn find_root(_:u32,_:u32)->Option<Mirror>{None}
fn find(c:u32,h:u32)->Option<Mirror>{
    assert_eq!(c,CLIENT);
    LOG.with_borrow(|v|v.iter().copied().find(|m|m.object==h))
}
fn is_nvdisp_api_class(class:u32)->bool{class==0xc570}
fn is_gsp_display_class(class:u32)->bool{class==0xc371}
fn wr(buf:&mut [u8],at:usize,v:u32){buf[at..at+4].copy_from_slice(&v.to_le_bytes())}
fn post_alloc(_: &mut Node,c:u32,parent:u32,object:u32,class:u32,p:&mut [u8],owner:u64)->Option<u32>{
    assert_eq!((c,owner),(CLIENT,KERNEL_MODESET_OWNER));
    assert_eq!(p.len(),match class{0x80=>56,0x2080=>4,0x7e=>24,_=>0});
    if object==FAIL.get(){return Some(0x65)}
    LOG.with_borrow_mut(|v|v.push(Mirror{gpu:GPU,owner,parent,class,object}));
    Some(0)
}
mod ga10x {
    pub struct Gpu;
    pub fn get(_:u32)->Option<Gpu>{Some(Gpu)}
    impl Gpu {pub fn rm_control(&self,_:u32,_:u32,cmd:u32,p:&mut [u8])->Result<u32,i32>{
        assert_eq!((cmd,p[0],p[4]),(0x20800301,1,2));Ok(0)
    }}
}
fn nonstall_action_fits(_:u32,_:u32,_:u32,_:u32)->bool{true}
fn record_notify_action(_:u32,_:u32,_:u32,_:u32,_:u32,_:bool){NOTIFIED.set(true)}
fn modeset_gsp_register_mem(gpu:u32,c:u32,parent:u32,object:u32,class:u32,pa:u64,_:u64,_:u32,_:u32)->u32{
    assert_eq!((gpu,c,parent),(GPU,CLIENT,KMS_DEVICE));
    assert!(matches!((object,class,pa),(DMA,0x81,0x2000)|(VIDEO,0x82,0x1600000)));
    LOG.with_borrow_mut(|v|v.push(Mirror{gpu,owner:KERNEL_MODESET_OWNER,parent,class,object}));
    0
}
"""

MAIN = r"""
fn main(){
    let mut n=Node{server:Server(0),classes:Classes{memory:Memory(BUFFER.phys_addr),
        events:Events{events:[Some(Event{client:CLIENT,gpu_id:GPU,source:KMS_SUBDEVICE,
        handle:KMS_HOTPLUG,class:0x7e,notify_index:1})]}}};
    assert_eq!(replay_modeset_device(&mut n,GPU,CLIENT),Err(ST_INVALID_CLIENT));
    n.server.0=KERNEL_MODESET_OWNER;
    assert_eq!(replay_modeset_device(&mut n,GPU+1,CLIENT),Err(ST_INVALID_OBJECT_HANDLE));
    assert!(LOG.with_borrow(|v|v.is_empty()));
    FAIL.set(KMS_SUBDEVICE);
    assert_eq!(replay_modeset_device(&mut n,GPU,CLIENT),Err(0x65));
    assert_eq!(LOG.with_borrow(|v|v.len()),1);
    FAIL.set(0);
    n.classes.memory.0+=65536;
    assert_eq!(replay_modeset_device(&mut n,GPU,CLIENT),Err(ST_INVALID_OBJECT_HANDLE));
    assert!(find(CLIENT,VIDEO).is_none());
    n.classes.memory.0=BUFFER.phys_addr;
    for _ in 0..2 {
        replay_modeset_device(&mut n,GPU,CLIENT).unwrap();
        assert!(NOTIFIED.get());
        assert_eq!(LOG.with_borrow(|v|v.iter().map(|m|m.object).collect::<Vec<_>>()),
            [KMS_DEVICE,KMS_SUBDEVICE,KMS_DISP_COMMON,KMS_HOTPLUG,KMS_NVDISPLAY,KMS_SF_USER,DMA,VIDEO]);
    }
    LOG.with_borrow_mut(|v|v[0].owner+=1);
    assert_eq!(replay_modeset_device(&mut n,GPU,CLIENT),Err(ST_INVALID_OBJECT_HANDLE));
}
"""
