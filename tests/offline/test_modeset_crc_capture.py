# SPDX-License-Identifier: MIT
"""Exercise native Core notifier submission, timeout recovery and CRC authorization."""
import unittest

from native_fixture import KERNEL, function, run_rust_case


class CrcCapture(unittest.TestCase):
    def test_pending_detach_blocks_reuse_and_retries_at_last_close(self):
        directory = KERNEL / "nvidia-modeset"
        source = (directory / "modeset_hw_commit_native.rs").read_text()
        backend = (directory / "modeset_backend_native.rs").read_text()
        commit = function(source, "kms_hw_commit_head_native")
        self.assertLess(commit.index("retry_pending_detaches("), commit.index("match core_channel("))
        close = function(backend, "close_device")
        order = [close.index(token) for token in (
            "kms_vblank_destroy(", "if !*device.removing.get_mut()", "retry_pending_detaches(",
            "device.with_memory(", "kms_display_close(")]
        self.assertEqual(order, sorted(order))
        functions = "\n".join(function(source, method) for method in (
            "head_base", "detach_sor", "detach_head", "retry_pending_detaches"))
        run_rust_case(functions + r"""
use std::cell::{Cell,UnsafeCell};
const EBUSY:i32=-16;
const CORE_HEAD_BASE:u32=0x2000;
const CORE_WIN_SET_CTRL_BASE:u32=0x1000;
const CORE_SOR_SET_CTRL_BASE:u32=0x300;
const HEAD_SET_CTRL_CURSOR:u32=0x9c;
const HEAD_SET_DISPLAY_ID0:u32=0x20;
mod crc { pub const SET_CRC_CONTROL:u32=0x100; pub const SET_CONTEXT_DMA_CRC:u32=0x104; }
struct Dma {cpu:*mut u8}
struct Caps {core_channel_class:u32}
struct Route {id:u32,head:u32}
struct Display {
    hw_channels_ready:bool,bar:*mut u8,core_pb:Dma,core_put:UnsafeCell<u32>,caps:Caps,route:Route,
}
impl Display {
    fn crc_context(&self,_:usize)->Option<u32>{Some(1)}
    fn core_read(&self,_:u32)->u32{0}
}
struct Commit {head:u32,display:u32}
#[derive(Default,Clone,Copy)] struct Mode {hdisplay:u32}
#[derive(Default,Clone,Copy)] struct HeadState {
    active:bool,detach_pending:bool,sor:Option<u32>,display:u32,mode:Mode,
    window_off:bool,pending_off:Option<u32>,
}
mod audio {
    pub struct Audio;
    impl Audio {pub fn disable(&mut self,_:&super::Display,_:usize,_:u32){}}
}
thread_local! {
    static ROOM:Cell<bool>=Cell::new(false);
    static FAIL:Cell<u32>=Cell::new(0);
    static ATTEMPTS:Cell<u32>=Cell::new(0);
}
struct Stream<'a>{control:*mut u8,buffer:&'a Dma,put:&'a mut u32}
impl Stream<'_>{
    fn reserve(&mut self,n:u32)->bool {
        assert_eq!(n,136);assert_eq!(self.control,self.buffer.cpu);assert_eq!(*self.put,0);ROOM.get()
    }
    fn emit(&mut self,_:&[(u32,u32)]){}
}
fn detach_window(_:&Display,_:usize,state:&mut HeadState) {
    state.window_off=true; state.pending_off=Some(77);
}
fn cursor_control_disabled(_:u32)->u32{0}
mod completion {
    use super::*;
    pub fn detach(_:&Display,_:&mut Stream<'_>,head:u32)->Result<(),i32>{
        ATTEMPTS.set(ATTEMPTS.get() | (1<<head));
        if FAIL.get() & (1<<head) != 0 {Err(-110)}else{Ok(())}
    }
}
fn main(){
    let display=Display{hw_channels_ready:true,bar:std::ptr::dangling_mut(),
        core_pb:Dma{cpu:std::ptr::dangling_mut()},core_put:UnsafeCell::new(0),
        caps:Caps{core_channel_class:0xc57d},route:Route{id:0,head:0}};
    let mut audio=audio::Audio;
    let mut heads=[HeadState{active:true,..HeadState::default()};4];
    for (i,state) in heads.iter_mut().enumerate(){
        state.display=1<<i; state.sor=Some(i as u32);
    }
    assert_eq!(detach_head(&display,0,&mut heads[0],&mut audio),Err(EBUSY));
    assert!(heads[0].detach_pending && heads[0].active);
    assert_eq!((heads[0].display,heads[0].sor),(1,Some(0)));
    ROOM.set(true); FAIL.set(1);
    heads[1].detach_pending=true;
    heads[2].detach_pending=true;
    // The old display is moving from head zero to head one.
    let new=Commit{head:1,display:1};
    assert_eq!(retry_pending_detaches(&display,&mut heads,&mut audio,Some(&new)),Err(-110));
    assert_eq!(ATTEMPTS.replace(0),1);
    assert!(heads[0].detach_pending && heads[0].active);
    assert_eq!((heads[0].display,heads[0].sor),(1,Some(0)));
    FAIL.set(0);
    retry_pending_detaches(&display,&mut heads,&mut audio,Some(&new)).unwrap();
    assert_eq!(ATTEMPTS.replace(0),3);
    for state in &heads[..2] {
        assert!(!state.detach_pending && !state.active && state.window_off);
        assert_eq!((state.display,state.sor,state.pending_off),(0,None,Some(77)));
    }
    // A failed retry must not prevent the remaining retries during close.
    heads[1].detach_pending=true;
    FAIL.set(2);
    assert_eq!(retry_pending_detaches(&display,&mut heads,&mut audio,None),Err(-110));
    assert_eq!(ATTEMPTS.get(),6);
    assert!(heads[1].detach_pending && !heads[2].detach_pending && heads[3].active);
}
""", "modeset_pending_detach_retry")

    def test_waits_share_stocks_budget(self):
        capture = KERNEL / "nvidia-modeset/modeset_crc_native.rs"
        decoder = KERNEL.parent / "src/nvidia/src/nvkms/crc.rs"
        run_rust_case(f'#[path="{capture}"] mod capture; #[path="{decoder}"] mod crc;\n' + r"""
extern crate self as kernel;
use std::{cell::{RefCell, UnsafeCell}, sync::atomic::{AtomicU32, Ordering}};
const EBUSY:i32=-16;
const EOPNOTSUPP:i32=-95;
const CORE_HEAD_BASE:u32=0x2000;
const CORE_UPDATE:u32=0x200;
mod session { pub const NOTIFIER_CONTEXT:u32=0x99; }
struct Engine {
    now:i64, updates:usize, deadlines:Vec<(i64,usize)>, latency:[i64;3],
    notify:*mut u32, crc:*mut u32, done:bool, room:bool, idle:bool,
    commands:Vec<(u32,u32)>,
}
thread_local! {static GPU:RefCell<Option<Engine>>=const{RefCell::new(None)};}
fn gpu<T>(f:impl FnOnce(&mut Engine)->T)->T {GPU.with_borrow_mut(|g|f(g.as_mut().unwrap()))}
pub mod bindings {
    use super::*;
    pub const TASK_UNINTERRUPTIBLE:u32=2;
    pub const ETIMEDOUT:u32=110;
    pub const ENODEV:u32=19;
    pub const EAGAIN:u32=11;
    pub unsafe fn ktime_get()->i64 {gpu(|g|g.now*1_000_000)}
    pub unsafe fn dma_rmb(){}
    pub unsafe fn dma_wmb(){}
    pub unsafe fn usleep_range_state(_:u32,_:u32,_:u32){
        gpu(|g|{
            g.now+=1;
            for &(at,slot) in &g.deadlines {
                if at==g.now {
                    unsafe {
                        g.notify.add(slot*4).write(2<<30);
                        if g.done {
                            g.crc.add(11).write(11);g.crc.add(12).write(12);g.crc.add(13).write(13);
                            g.crc.add(19).write(99);g.crc.write(0x20001);
                        }
                    }
                }
            }
        });
    }
}
struct Dma {cpu:*mut u32,size:u64}
struct Caps {core_channel_class:u32}
struct Display {
    caps:Caps, notify_bound:bool, notify_slot:AtomicU32, crc_pending:AtomicU32,
    core_notifier:Dma, core_pb:Dma, crc:Dma, core_put:UnsafeCell<u32>, bar:u32,
}
impl Display {
    fn crc_context(&self,head:usize)->Option<u32>{ (head==1).then_some(5) }
    fn crc_buffer(&self,_:usize)->Option<&Dma>{Some(&self.crc)}
    fn crc_sample(&self,_:usize)->Option<crc::FrameCrc>{
        crc::latest(crc::NOTIFIER_WORDS, |i|unsafe{*self.crc.cpu.add(i)})
    }
}
struct Stream<'a>{control:u32,buffer:&'a Dma,put:&'a mut u32}
fn wait_idle(_:u32,_:u32)->bool{gpu(|g|g.idle)}
impl Stream<'_> {
    fn reserve(&mut self,n:u32)->bool{assert_eq!(n,216);assert!(self.buffer.size>=216);gpu(|g|g.room)}
    fn emit(&mut self,methods:&[(u32,u32)]){gpu(|g|g.commands.extend_from_slice(methods))}
    fn kickoff(&self){
        gpu(|g|{
            let c=&g.commands;
            let n=c.len();
            if c[n-1]==(CORE_UPDATE,1) {
                assert_eq!(&c[n-3..],&[(0x218,0),(0x21c,0),(0x200,1)]);
                assert_eq!(c[n-5],(0x208,0x99));
                assert_eq!(c[n-4].0,0x20c);
                assert_eq!(c[n-4].1>>12,1);
                let slot=((c[n-4].1>>4)&255) as usize;
                assert_eq!(unsafe{*g.notify.add(slot*4)},0);
                let delay=g.latency[g.updates];
                if delay>=0 {g.deadlines.push((delay+g.now,slot));}
                g.updates+=1;
            }
        });
    }
}
fn main(){
    for (pending,latency,done,err,updates,armed,ms) in [
        (false,[10;3],true,0,2,false,20),
        (true,[10;3],true,0,3,false,30),
        (false,[-1;3],true,-110,2,true,6000),
        (true,[-1;3],true,-110,1,true,3000),
        (true,[10,-1,10],true,-110,3,false,3020),
        (false,[3500,-1,-1],true,-110,2,true,6000),
        (true,[2900;3],false,-110,3,false,9000),
        (false,[10;3],false,-110,2,false,3020),
    ] {
        let mut notify=[0u32;1024];
        let mut crc=vec![0u32;crc::NOTIFIER_WORDS];
        GPU.replace(Some(Engine{now:0,updates:0,deadlines:Vec::new(),notify:notify.as_mut_ptr(),
            crc:crc.as_mut_ptr(),latency,done,room:true,idle:false,commands:Vec::new()}));
        let mut d=Display{
            caps:Caps{core_channel_class:0xc57d},notify_bound:true,notify_slot:AtomicU32::new(0),
            crc_pending:AtomicU32::new(u32::from(pending)<<1),core_put:UnsafeCell::new(0),bar:0,
            core_pb:Dma{cpu:std::ptr::dangling_mut(),size:4096},
            crc:Dma{cpu:crc.as_mut_ptr(),size:crc.len() as u64*4},
            core_notifier:Dma{cpu:notify.as_mut_ptr(),size:4096},
        };
        let result=capture::capture(&d,1,3,true);
        if err==0 {assert_eq!(result,Ok(crc::FrameCrc{compositor:11,raster:12,output:13}));}
        else {assert_eq!(result,Err(err));}
        assert_eq!(d.crc_pending.load(Ordering::Relaxed)!=0,armed);
        gpu(|g|{
            assert_eq!((g.updates,g.now),(updates,ms));
            assert!(g.commands.len()*8<=216);
            assert!(g.commands.ends_with(&[(0x208,0),(0x20c,0)]));
            if updates>=2 {
                assert!(g.commands.contains(&(0x2584,0x30001)));
                assert!(g.commands.contains(&(0x2580,5)));
                assert!(g.commands.contains(&(0x2584,0)));
            }
            g.room=false;
        });
        assert_eq!(capture::capture(&d,1,3,true),Err(EBUSY));
        d.caps.core_channel_class=0xc97d;
        assert_eq!(capture::capture(&d,1,3,true),Err(EOPNOTSUPP));
        let mut put=0;
        let mut stream=Stream{control:0,buffer:&d.core_pb,put:&mut put};
        assert_eq!(capture::detach(&d,&mut stream,1),Err(EBUSY));
        gpu(|g|{g.idle=true;g.updates=0;g.deadlines.clear();g.latency=[-1;3]});
        assert_eq!(capture::detach(&d,&mut stream,1),Ok(()));
        d.caps.core_channel_class=0xc57d;
        assert_eq!(capture::detach(&d,&mut stream,1),Err(-110));
    }
}
""", "modeset_crc_capture")

    def test_only_an_owner_may_query(self):
        controls = (KERNEL / "nvidia-modeset/nvkms_display_controls_native.rs").read_text()
        run_rust_case(r"""
use std::cell::Cell;
thread_local! {
    static LOCK:Cell<u32>=const{Cell::new(0)};
    static PINS:Cell<u32>=const{Cell::new(0)};
    static READS:Cell<u32>=const{Cell::new(0)};
}
type Status<T=()> = Result<T,i32>;
struct Guard;
fn owner_lock()->Guard {assert_eq!(LOCK.replace(1),0);Guard}
impl Drop for Guard {fn drop(&mut self){assert_eq!(LOCK.replace(0),1);}}
struct Request;
impl Request {
    fn exact(&self,n:u32)->Status{assert_eq!(n,36);Ok(())}
    fn read<T:From<[u32;3]>>(&self)->Status<T>{Ok([1,1,2].into())}
    fn write(&self,n:u32,data:&[u8;24])->Status {
        assert_eq!((LOCK.get(),PINS.get(),n),(0,0,12));
        assert_eq!((data[0],data[8],data[16]),(7,8,9));
        assert_eq!((data[4],data[12],data[20]),(1,1,1));
        Ok(())
    }
}
struct Slot{display:*mut u8}
struct File(bool);
impl File {
    fn with_state<T>(&self,f:impl FnOnce(&mut ())->T)->T{
        assert_eq!(LOCK.replace(2),1);
        let result=f(&mut ());
        assert_eq!(LOCK.replace(1),2);
        result
    }
}
struct Frame{compositor:u32,raster:u32,output:u32}
mod permissions {
    use super::*;
    pub fn require_sub_owner(_: &(),f:&File,_:u32)->Status {if f.0 {Ok(())}else{Err(-1)}}
}
mod queries {
    use super::*;
    pub fn display_head(_:&(),_:u32,_:u32,_:u32)->Status<Slot>{Ok(Slot{display:std::ptr::dangling_mut()})}
    pub struct RetainedDevice;
    impl RetainedDevice {
        pub unsafe fn retain(_:*const u8)->Option<Self>{
            assert_eq!((LOCK.get(),PINS.replace(1)),(2,0));Some(Self)
        }
        pub fn frame_crc(&self,h:u32)->Status<Frame>{
            assert_eq!((LOCK.get(),PINS.get(),h),(0,1,2));
            READS.set(READS.get()+1);
            Ok(Frame{compositor:7,raster:8,output:9})
        }
    }
    impl Drop for RetainedDevice{fn drop(&mut self){assert_eq!(PINS.replace(0),1);}}
}
fn nv_rs_nvkms_validate_query_dpy_crc32(){}
fn validate(_: &Request,_:fn(),_: [u32;3])->Status{Ok(())}
""" + function(controls, "query_crc") + """
fn main(){
    assert_eq!(query_crc(&File(false),&Request),Err(-1));
    assert_eq!(READS.get(),0);
    assert_eq!(query_crc(&File(true),&Request),Ok(()));
    assert_eq!(READS.get(),1);
}
""", "modeset_crc_authority", cfg=("nv_rs_modeset_unified",))
