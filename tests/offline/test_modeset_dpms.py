# SPDX-License-Identifier: MIT
"""Monitor power belongs to authorized DPMS writes, never head commits."""
import unittest

from native_fixture import KERNEL, function, run_rust


class MonitorPower(unittest.TestCase):
    def test_explicit_power_control(self):
        folder = KERNEL / "nvidia-modeset"
        commit = (folder / "modeset_hw_commit_native.rs").read_text()
        self.assertNotIn("kms_set_monitor_power_native(", commit)
        source = (folder / "modeset_pushbuffer_native.rs").read_text()
        attributes = (folder / "nvkms_attributes_native.rs").read_text()
        body = attributes[attributes.index("    if let (DPMS,"):attributes.index("    apply(file,")]
        run_rust(r"""
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, Ordering::SeqCst};
mod bindings { pub const ENODEV: u32 = 19; pub const EIO: u32 = 5; }
const MONITOR_POWER: u32 = 0x00730295;
const EOPNOTSUPP: i32 = -95;
const EINVAL: i32 = -22;
static POWER: AtomicU32 = AtomicU32::new(99);
static SAVED: AtomicI64 = AtomicI64::new(-1);
static FAIL: AtomicBool = AtomicBool::new(false);
static NO_SPACE: AtomicBool = AtomicBool::new(false);
fn control(client: u32, cmd: u32, data: &mut [u32; 5]) -> u32 {
    assert_eq!((client, cmd), (1, MONITOR_POWER));
    assert_eq!(*data, [0, 8, data[2], 0, 0]);
    POWER.store(data[2], SeqCst);
    FAIL.load(SeqCst) as u32
}
""" + function(source, "kms_set_monitor_power_native") + r"""
struct Output;
impl Output {
    fn set_monitor_power(&self, dpy:u32, on:bool) -> Result<(),i32> {
        kms_set_monitor_power_native(1, dpy, on)
    }
}
#[derive(Clone,Copy)] struct Device { display:*const Output, gpu:u32 }
struct File { allowed:bool, signal:i64 }
impl File {
    fn with_state(&self, f:impl FnOnce(i64)->Result<(),i32>)->Result<(),i32>{ f(self.signal) }
}
mod permissions {
    use super::*;
    pub fn check_dpy(file:&File,_: Device,display:u32,dpy:u32)->Result<(),i32>{
        assert_eq!((display,dpy),(1,8));
        file.allowed.then_some(()).ok_or(-1)
    }
}
mod queries {
    use super::*;
    pub fn connector_digital_signal(signal:i64,_:u32,_:u32,_:u32)->Result<(Device,i64),i32>{
        Ok((Device {display:&Output,gpu:1},signal))
    }
}
struct Request;
impl Request { fn write(self,_:u32,_:&u32)->Result<(),i32>{Ok(())} }
mod attrs {
    use super::*;
    use crate as kernel;
    const DPMS:u32=29;
    enum Action { Set(i64) }
    enum Target { Connector{dpy:u32,signal:i64} }
    struct Attribute { gpu:u32, target:Target, attr:u32 }
    impl Attribute {
        fn get(&self)->Result<i64,i32>{Ok(SAVED.load(SeqCst))}
        fn set(&self,value:i64)->Result<(),i32>{
            if NO_SPACE.load(SeqCst) {return Err(-28)}
            SAVED.store(value,SeqCst); Ok(())
        }
    }
    fn owner_lock(){}
    pub fn set(allowed:bool,signal:i64,v:i64)->Result<(),i32>{
        let file=&File{allowed,signal};
        let (handle,display,dpy,attr,action,request)=(1,1,8,DPMS,Action::Set(v),Request);
""" + body + r"""
        unreachable!()
    }
}
fn main(){
    assert_eq!(attrs::set(true,1,4),Err(-22));
    assert_eq!(attrs::set(false,1,0),Err(-1));
    assert_eq!(POWER.load(SeqCst),99);
    // DisplayPort now routes to the output-specific implementation too.
    attrs::set(true,2,0).unwrap();
    assert_eq!(POWER.load(SeqCst),1);
    for v in [3,2,1,0] {
        attrs::set(true,1,v).unwrap();
        assert_eq!(POWER.load(SeqCst),u32::from(v==0));
        assert_eq!(SAVED.load(SeqCst),v);
    }
    NO_SPACE.store(true,SeqCst);
    assert_eq!(attrs::set(true,1,3),Err(-28));
    assert_eq!(POWER.load(SeqCst),1);
    assert_eq!(SAVED.load(SeqCst),0);
    NO_SPACE.store(false,SeqCst);
    FAIL.store(true,SeqCst);
    assert_eq!(attrs::set(true,1,3),Err(-5));
    assert_eq!(SAVED.load(SeqCst),0);
}
""", cfg=("nv_rs_modeset_unified",))
