# SPDX-License-Identifier: MIT
"""Exercise the native control submission and delegated head checks."""
import unittest

from native_fixture import KERNEL, function, run_rust_case

ROOT = KERNEL / "nvidia-modeset"


class TestModesetCursorOff(unittest.TestCase):
    def test_cursor_off_updates_cached_state(self):
        src = (ROOT / "modeset_hw_commit_native.rs").read_text()
        constants = "\n".join(line for line in src.splitlines() if line.startswith((
            "const CORE_HEAD_BASE:", "const CORE_UPDATE:", "const HEAD_SET_CTX_CURSOR",
            "const HEAD_SET_OFF_CURSOR", "const HEAD_SET_CTRL_CURSOR",
        )))
        run_rust_case(constants + """
use std::cell::UnsafeCell;
use std::ptr;
const EBUSY:i32=-16;
mod bindings { pub const ENODEV:u32=19; }
#[derive(Default)] struct CursorState(u64);
struct HeadState { cursor:CursorState, lut_sequence:u32 }
struct Caps { core_channel_class:u32 }
struct Dma { cpu:*mut u8, room:u32 }
struct Display {
    bar:*mut u32, hw_channels_ready:bool, cursor_ready:[bool;4],
    core_pb:Dma, core_put:UnsafeCell<u32>, caps:Caps,
}
impl Display {
    fn core_read(&self, offset:u32)->u32 { unsafe { *self.bar.add((offset/4) as usize) } }
}
struct Stream<'a> { control:*mut u32, buffer:&'a Dma, put:&'a mut u32 }
impl Stream<'_> {
    fn reserve(&mut self,n:u32)->bool { self.buffer.room >= n }
    fn emit(&mut self,methods:&[(u32,u32)]) {
        for &(k,v) in methods {
            unsafe { *self.control.add(*self.put as usize)=k; *self.control.add(*self.put as usize+1)=v; }
            *self.put+=2;
        }
    }
    fn kickoff(&self) { unsafe { *self.control.add(19)=*self.put } }
}
fn move_cursor_imm(_: &Display,_:usize,_:i32,_:i32)->Result<(),i32> { unreachable!() }
""" + function(src, "cursor_control_disabled") + "\n" + function(src, "disable_cursor")
            + "\n" + src[src.index("pub(crate) enum HeadControl"):src.index("fn move_cursor_imm(")] + """
fn main(){
    for (class,control,base) in [(0xc37d,0,0x2400),(0xc57d,0xcf,0x2400),(0xca7d,0xcf,0x2800)] {
        let mut buf=[0;20];
        let mut d=Display { bar:buf.as_mut_ptr(), hw_channels_ready:true, cursor_ready:[true;4],
            core_pb:Dma {cpu:ptr::dangling_mut(),room:63}, core_put:UnsafeCell::new(0),
            caps:Caps { core_channel_class:class } };
        let mut state=HeadState {cursor:CursorState(9),lut_sequence:0};
        assert_eq!(submit_control(&d,1,&mut state,HeadControl::CursorOff),Err(-16));
        assert_eq!(state.cursor.0,9);
        assert_eq!(buf,[0;20]);
        d.core_pb.room=64;
        d.cursor_ready[1]=false;
        assert_eq!(submit_control(&d,1,&mut state,HeadControl::CursorOff),Err(-19));
        assert_eq!(state.cursor.0,9);
        d.cursor_ready[1]=true;
        assert_eq!(submit_control(&d,1,&mut state,HeadControl::CursorOff),Ok(0));
        assert_eq!(state.cursor.0,0);
        let i=if class<0xc97d {8} else {0};
        if i!=0 { assert_eq!(&buf[..8], &[base+0x88,0,base+0x8c,0,base+0x90,0,base+0x94,0]); }
        assert_eq!(&buf[i..i+6], &[base+0xa0,0x72ff,base+0x9c,control,0x200,1]);
        assert_eq!(buf[19],(i+6) as u32);
        d.core_pb.room=7;
        assert_eq!(submit_control(&d,1,&mut state,HeadControl::LutOff),Err(-16));
        assert_eq!(state.lut_sequence,0);
        d.core_pb.room=8;
        assert_eq!(submit_control(&d,1,&mut state,HeadControl::LutOff),Ok(0));
        assert_eq!(state.lut_sequence,1);
        assert_eq!(&buf[i+6..i+8], &[0x200,1]);
        assert_eq!(submit_control(&d,1,&mut state,HeadControl::LutNotifier),Ok(0));
        buf[0]=buf[1];
        assert_eq!(submit_control(&d,1,&mut state,HeadControl::LutNotifier),Ok(1));
    }
}
""", "modeset_cursor_off_updates_cached_state")
        self.assertIn("disable_cursor(", function(src, "core_cursor"))
        changed = src.index("else if state.cursor != cursor_state")
        emit = src.index("core_cursor(display, commit", changed)
        self.assertGreater(src.index("state.cursor = cursor_state", changed), emit)

    def test_masks_delegation_and_rebinding(self):
        src = (ROOT / "nvkms_permissions_native.rs").read_text()
        controls = (ROOT / "nvkms_display_controls_native.rs").read_text()
        run_rust_case("""
const EINVAL:i32=-22;
const EPERM:i32=-1;
mod kernel {pub mod bindings { pub const ENODEV:u32=19; } }
type Status<T=()> = Result<T,i32>;
struct Output(u32);
impl Output {
    fn control_head(&self,_:u32,_:HeadControl,check:impl FnOnce(u32)->Status)->Status<u8> {
        check(self.0)?;
        Ok(0)
    }
}
#[derive(Clone,Copy)] struct Device {gpu:u32,handle:u32,heads:u32,display:*const Output}
struct State(Device);
struct File(u64,State);
impl File {
    fn id(&self)->u64 { self.0 }
    fn with_state<T>(&self,f:impl FnOnce(&State)->T)->T { f(&self.1) }
}
#[derive(Clone,Copy)] enum HeadControl {CursorOff,LutOff,LutNotifier}
fn owner_lock() {}
fn require_owner(_: &State, f:&File,_:u32)->Status { (f.id()==1).then_some(()).ok_or(EPERM) }
unsafe fn nv_rs_nvkms_surface_exists(_:u64,_:u32,s:u32)->u8 { u8::from(s==5) }
mod queries {
    use super::*;
    pub fn display_head(s:&State,_:u32,_:u32,_:u32)->Status<Device> { Ok(s.0) }
}
mod permissions {
    use super::*;
    const MODESET:u32=2;
    unsafe fn nv_rs_nvkms_ownership_is_owner(_:u32,id:u64,_:u32)->bool { id==1 }
    unsafe fn nv_rs_nvkms_perm_has_head(_:u64,gpu:u32,disp:u32,head:u32,dpy:u32,layers:u8)->bool {
        gpu==3 && disp==0 && head==2 && dpy&8!=0 && layers<=1
    }
""" + "\n".join("pub(super) " + function(src, n) for n in ("head_allowed","check_dpy","drm_payload"))
            + "\n}\nmod controls { use super::*; pub(super) " + function(controls,"control") + """
}
fn main() {
    let d=Device {gpu:3,handle:5,heads:8,display:&Output(8)};
    let f=File(2,State(d));
    assert_eq!(permissions::drm_payload(8,2)[..5],[8,8,8,8,0]);
    assert_eq!(permissions::drm_payload(0,3)[..3],[1,0,0]);
    assert_eq!(permissions::check_dpy(&f,d,1,8),Ok(()));
    assert_eq!(permissions::check_dpy(&f,d,1,4),Err(EPERM));
    assert_eq!(permissions::check_dpy(&f,d,2,8),Err(EPERM));
    assert_eq!(permissions::check_dpy(&f,Device{heads:2,..d},1,8),Err(EPERM));
    let submit=|file:&File,op,surface| controls::control(file,[5,1,2],op,[0,surface],false);
    assert_eq!(submit(&f,HeadControl::CursorOff,0),Err(EPERM));
    assert_eq!(submit(&File(1,State(d)),HeadControl::CursorOff,0),Ok(0));
    assert_eq!(submit(&f,HeadControl::LutOff,0),Ok(0));
    assert_eq!(submit(&f,HeadControl::LutOff,3),Err(EINVAL));
    assert_eq!(submit(&f,HeadControl::LutOff,5),Err(-19));
    let rebound=File(2,State(Device{display:&Output(4),..d}));
    assert_eq!(submit(&rebound,HeadControl::LutOff,0),Err(EPERM));
}
""", "modeset_masks_delegation_and_rebinding")
