# SPDX-License-Identifier: MIT
"""Exercise real display channel setup against injected RM and DMA failures."""
import unittest

from _modeset_source import display_setup
from native_fixture import KERNEL, function, run_rust_case


class ModesetDisplaySessionTests(unittest.TestCase):
    def session_fixture(self):
        session = (KERNEL / "nvidia-modeset/modeset_display_session_native.rs").read_text()
        code = (MOCK + display_setup(session, with_dma=True)
                + "\nimpl CrcNotifier {\n" + function(session, "allocate", "    ")
                + "\n}\nimpl Display {\n" + function(session, "setup_channels", "    ")
                + "\n}\n")
        return session, code

    def test_channel_setup_failure_is_reported(self):
        _, code = self.session_fixture()
        output = run_rust_case(code + MAIN, "display_session")
        self.assertIn("notify=1 core=1 win=1111 failed=none rc=0x0 err=0", output)
        self.assertIn("notify=0 core=0 win=0000 failed=none rc=0x0 err=0", output)
        self.assertIn("win=1111 failed=CRC notifier ctxdma rc=0x57 err=0", output)
        self.assertIn("win=0000 failed=core push buffer DMA alloc rc=0x0 err=-12", output)

    def test_channel_suspend_replay_and_partial_rollback(self):
        session, code = self.session_fixture()
        code += "\nimpl Display {\n" + function(session, "crc_context", "    ") + "\n}\n"
        code += "\n".join(function(session, name) for name in
                            ("close_channels", "suspend_channels", "reset_dma", "resume_channels"))
        run_rust_case(code + REPLAY, "display_session_replay", cfg=("nv_rs_modeset_unified",))


MOCK = r"""
#![allow(dead_code,unused_unsafe)]
use std::{cell::{Cell,RefCell,UnsafeCell},ffi::c_void, sync::atomic::{AtomicBool,AtomicU32}};
#[derive(PartialEq,Debug)]
enum Op { Alloc(u32), Bind(u32), Init, Detach(u32,u32), Free(u32) }
fn record(op:Op) { LOG.with_borrow_mut(|v| v.push(op)); }
fn take_log()->Vec<Op> {LOG.take()}
mod kernel {
    macro_rules! pr_warn { ($($arg:tt)*) => {print!($($arg)*)} }
    macro_rules! pr_info { ($($arg:tt)*) => {print!($($arg)*)} }
    pub(crate) use {pr_warn,pr_info};
}
thread_local!{
    static LOG:RefCell<Vec<Op>>=RefCell::new(Vec::new());
    static FAIL:Cell<u32>=Cell::new(0);
    static DMA:Cell<u32>=Cell::new(0);
}
const DEVICE:u32=1;
const SUBDEVICE:u32=2;
const NVDISPLAY:u32=3;
const CORE_CHANNEL:u32=4;
const CORE_PB_MEM:u32=5;
const CORE_PB_CTX:u32=6;
const NOTIFIER_MEMORY:u32=7;
const NOTIFIER_CONTEXT:u32=8;
const WIN_PB_MEM_BASE:u32=10;
const WIN_PB_CTX_BASE:u32=20;
const WIN_CHANNEL_BASE:u32=30;
const CURSOR_CHANNEL_BASE:u32=40;
const CRC_MEM_BASE:u32=50;
const CRC_CTX_BASE:u32=60;
const CHANNEL_DMA_BYTES:u64=4096;
const CRC_DMA_BYTES:u64=8192;
const PUT_LIMIT:u32=4096;
#[derive(Default)]
struct Dma {dma_addr:u64,size:u64,cpu:*mut c_void}
#[derive(Default)]
struct CrcNotifier {buffer:Dma,context:u32}
#[derive(Default)]
struct DmaChannelParams {channel_instance:u32,object_buffer:u32,control:u64,pad:u32}
type CursorChannelParams=DmaChannelParams;
#[derive(Default)]
struct Caps {is_gsp_rm:u8,display_present:u8,core_channel_class:u32,window_channel_class:u32,cursor_channel_class:u32}
#[derive(Default)]
struct Display {
    paused:AtomicBool, identity:(u32,u64), core_put:UnsafeCell<u32>,
    notify_slot:AtomicU32, crc_pending:AtomicU32,
    gpu_id:u32,h_client:u32,caps:Caps,core_pb:Dma,core_notifier:Dma,win_pb:[Dma;4],
    cursor_ready:[bool;4],win_ready:[bool;4],hw_channels_ready:bool,core_ready:bool,
    notify_bound:bool,bar:*mut c_void,win_put:UnsafeCell<[u32;4]>,crc_notifiers:[CrcNotifier;4],
}
fn nv_rs_modeset_dma_alloc(_:u32,size:u64,pb:&mut Dma)->i32 {
    DMA.set(DMA.get()+1);
    pb.size=size;
    if FAIL.get()==100+DMA.get(){-12}else{0}
}
fn nv_rs_modeset_gsp_register_mem(_:u32,_:u32,_:u32,m:u32,_:u32,_:u64,_:u64,_:u32,_:u32)->u32 {
    if FAIL.get()==m{0x1f}else{0}
}
fn nv_rs_modeset_gsp_alloc_ctxdma(_:u32,_:u32,_:u32,_:u32,c:u32,_:u32,_:u32,_:u64,_:u64)->u32 {
    if FAIL.get()==c{0x57}else{0}
}
fn nv_rs_modeset_gsp_bind_ctxdma(_:u32,_:u32,_:u32,c:u32)->u32 {
    record(Op::Bind(c));
    if FAIL.get()==200+c{0x56}else{0}
}
mod pushbuffer {
    use super::c_void;
    pub fn read_get(_:*mut c_void)->u32{24}
    pub unsafe fn nvdisp_pb_kickoff(_:*mut c_void,_:u32){}
}
impl Display {
    fn window_control(&self,_:usize)->*mut c_void {self.bar}
    fn allocate_display_channel(&self,h:u32,_:u32,_:&mut DmaChannelParams)->u32 {
        record(Op::Alloc(h));
        if FAIL.get()==h{0x57}else{0}
    }
    fn initialise_c57d_core(&self,_:u32)->bool {record(Op::Init);FAIL.get()!=99}
    fn alloc(&self,_:u32,h:u32,_:u32,_:&mut CursorChannelParams)->u32 {
        record(Op::Alloc(h));
        if FAIL.get()==h{0x1f}else{0}
    }
}
"""

MAIN = r"""
fn run(fault:u32,expected:Option<(&'static str,u32,i32)>,ready:bool){
    FAIL.set(fault);
    DMA.set(0);
    let mut display=Display::default();
    let mut setup=Setup::default();
    if fault!=999{
        display.caps=Caps{is_gsp_rm:1,display_present:1,core_channel_class:0xc57d,
                          window_channel_class:0xc57e,cursor_channel_class:1};
    }
    let result=display.setup_channels(4,&mut setup);
    setup.report(&display);
    assert_eq!(display.hw_channels_ready,ready);
    assert_eq!(setup.first,expected);
    if ready {
        result.unwrap();
        assert_eq!(display.win_ready,[true;4]);
        assert_eq!(display.crc_notifiers[1].context!=0,!matches!(fault,51|61|106|261));
    }
    if fault==999{assert_eq!(DMA.get(),0);}
    setup.fail("later",99,0);
    if expected.is_some(){assert_eq!(setup.first,expected);}
}
fn main(){
    run(0,None,true);
    run(999,None,false);
    for (id,step,status,error,ready) in [
        (101,"core push buffer DMA alloc",0,-12,false),
        (5,"core push buffer ctxdma",0x1f,0,false),
        (6,"core push buffer ctxdma",0x57,0,false),
        (102,"notifier DMA alloc",0,-12,false),
        (8,"notifier ctxdma",0x57,0,false),
        (4,"core channel alloc",0x57,0,false),
        (208,"core notifier bind",0x56,0,false),
        (99,"core channel init",0,0,false),
        (103,"window push buffer DMA alloc",0,-12,false),
        (20,"window push buffer ctxdma",0x57,0,false),
        (31,"window channel alloc",0x57,0,false),
        (106,"CRC notifier DMA alloc",0,-12,true),
        (51,"CRC notifier ctxdma",0x1f,0,true),
        (61,"CRC notifier ctxdma",0x57,0,true),
        (261,"CRC notifier bind",0x56,0,true),
        (41,"cursor channel alloc",0x1f,0,true),
    ] { run(id,Some((step,status,error)),ready); }
}
"""


REPLAY = r"""
use std::sync::atomic::Ordering;
const MAX_HEADS:usize=4;
static mut DETACH_PUSHBUF:bool=true;
mod bindings {
    pub const EIO:u32=5;
    pub const ENODEV:u32=19;
    pub unsafe fn dma_wmb() {}
}
fn nv_rs_modeset_client_identity(gpu:u32, client:u32)->(u32,u64) {
    assert_eq!((gpu,client),(7,8));
    (3,4)
}
unsafe fn nv_rs_modeset_gsp_detach_pushbuf(_:u32,_:u32,class:u32,head:u32)->u32 {
    record(Op::Detach(class,head));
    0
}
unsafe fn kms_rm_free(client:u32,parent:u32,handle:u32)->bool {
    assert_eq!((client,parent),(8,NVDISPLAY));
    record(Op::Free(handle));
    FAIL.get()!=1000+handle
}
fn live_display()->Display {
    FAIL.set(0);
    DMA.set(0);
    let mut d=Display{
        gpu_id:7,h_client:8,identity:(3,4),
        caps:Caps{is_gsp_rm:1,display_present:1,core_channel_class:0xc57d,
                  window_channel_class:0xc57e,cursor_channel_class:0xc57a},
        bar:std::ptr::dangling_mut(), ..Default::default()
    };
    d.setup_channels(2,&mut Setup::default()).unwrap();
    take_log();
    d
}
fn main(){
    use Op::*;
    let mut d=live_display();
    let mut words=[u32::MAX;6];
    for (buf,word) in std::iter::once(&mut d.core_pb).chain(std::iter::once(&mut d.core_notifier))
        .chain(d.win_pb[..2].iter_mut()).chain(d.crc_notifiers[..2].iter_mut().map(|c|&mut c.buffer))
        .zip(&mut words) {
        buf.size=4;
        buf.cpu=std::ptr::from_mut(word).cast();
    }
    *d.core_put.get_mut()=120;
    *d.win_put.get_mut()=[120;4];
    d.crc_pending.store(3,Ordering::Relaxed);
    d.notify_slot.store(7,Ordering::Relaxed);
    assert!(suspend_channels(&d));
    assert!(d.paused.load(Ordering::Acquire));
    assert_eq!(take_log(),[
        Detach(0xc57d,0),Detach(0xc57e,0),Detach(0xc57a,0),Detach(0xc57e,1),Detach(0xc57a,1),
        Free(40),Free(30),Free(41),Free(31),Free(CORE_CHANNEL)
    ]);
    assert!(!suspend_channels(&d));
    resume_channels(&d).unwrap();
    resume_channels(&d).unwrap();
    assert_eq!(take_log(),[
        Alloc(CORE_CHANNEL),Bind(NOTIFIER_CONTEXT),Init,
        Alloc(30),Bind(60),Alloc(40),Alloc(31),Bind(61),Alloc(41)
    ]);
    assert_eq!(DMA.get(),6);
    assert_eq!(words,[0;6]);
    assert_eq!(*d.core_put.get_mut(),0);
    assert_eq!(*d.win_put.get_mut(),[24,24,0,0]);
    assert_eq!(d.notify_slot.load(Ordering::Acquire),0);
    assert_eq!(d.crc_pending.load(Ordering::Acquire),0);
    assert!(!d.paused.load(Ordering::Acquire));

    let mut stale=live_display();
    stale.identity=(3,5);
    assert!(!suspend_channels(&stale));
    assert_eq!(resume_channels(&stale),Err(-19));
    assert!(take_log().is_empty());

    let failed_release=live_display();
    FAIL.set(1030);
    assert!(!suspend_channels(&failed_release));
    assert_eq!(take_log().last(),Some(&Free(CORE_CHANNEL)));

    for (failure,expected) in [
        (CORE_CHANNEL,vec![]),(208,vec![4]),(99,vec![4]),(30,vec![4]),
        (31,vec![40,30,4]),(261,vec![40,30,31,4]),(41,vec![40,30,31,4]),
    ] {
        let d=live_display();
        assert!(suspend_channels(&d));
        take_log();
        FAIL.set(failure);
        assert_eq!(resume_channels(&d),Err(-5));
        assert!(d.paused.load(Ordering::Acquire));
        let released:Vec<_>=take_log().into_iter().filter_map(|op|match op {
            Free(handle)=>Some(handle), _=>None
        }).collect();
        assert_eq!(released,expected);
    }
}
"""
