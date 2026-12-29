# SPDX-License-Identifier: MIT
"""Exercise real display channel setup against injected RM and DMA failures."""
import unittest

from _modeset_source import display_setup
from native_fixture import KERNEL, function, run_rust_case


class ModesetDisplaySessionTests(unittest.TestCase):
    def test_channel_setup_failure_is_reported(self):
        session = (KERNEL / "nvidia-modeset/modeset_display_session_native.rs").read_text()
        code = (MOCK + display_setup(session, with_dma=True)
                + "\nimpl CrcNotifier {\n" + function(session, "allocate", "    ")
                + "\n}\nimpl Display {\n" + function(session, "setup_channels", "    ")
                + "\n}\n" + MAIN)
        output = run_rust_case(code, "display_session")
        self.assertIn("notify=1 core=1 win=1111 failed=none rc=0x0 err=0", output)
        self.assertIn("notify=0 core=0 win=0000 failed=none rc=0x0 err=0", output)
        self.assertIn("win=1111 failed=CRC notifier ctxdma rc=0x57 err=0", output)
        self.assertIn("win=0000 failed=core push buffer DMA alloc rc=0x0 err=-12", output)


MOCK = r"""
#![allow(dead_code,unused_unsafe)]
use std::{cell::{Cell,UnsafeCell},ffi::c_void};
mod kernel {
    macro_rules! pr_warn { ($($arg:tt)*) => {print!($($arg)*)} }
    macro_rules! pr_info { ($($arg:tt)*) => {print!($($arg)*)} }
    pub(crate) use {pr_warn,pr_info};
}
thread_local!{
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
struct Dma {dma_addr:u64,size:u64}
#[derive(Default)]
struct CrcNotifier {buffer:Dma,context:u32}
#[derive(Default)]
struct DmaChannelParams {channel_instance:u32,object_buffer:u32,control:u64,pad:u32}
type CursorChannelParams=DmaChannelParams;
#[derive(Default)]
struct Caps {display_present:u8,core_channel_class:u32,window_channel_class:u32,cursor_channel_class:u32}
#[derive(Default)]
struct Display {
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
    if FAIL.get()==200+c{0x56}else{0}
}
mod pushbuffer {
    use super::c_void;
    pub fn read_get(_:*mut c_void)->u32{0}
    pub unsafe fn nvdisp_pb_kickoff(_:*mut c_void,_:u32){}
}
impl Display {
    fn window_control(&self,_:usize)->*mut c_void {unreachable!()}
    fn allocate_display_channel(&self,h:u32,_:u32,_:&mut DmaChannelParams)->u32 {
        if FAIL.get()==h{0x57}else{0}
    }
    fn initialise_c57d_core(&self,_:u32)->bool {FAIL.get()!=99}
    fn alloc(&self,_:u32,h:u32,_:u32,_:&mut CursorChannelParams)->u32 {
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
        display.caps=Caps{display_present:1,core_channel_class:0xc57d,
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
