# SPDX-License-Identifier: MIT
"""User copies must not stall hot unplug with a display reference held."""
import unittest

from native_fixture import KERNEL, function, run_rust_case


def body(module, name):
    return function((KERNEL / f"nvidia-modeset/nvkms_{module}_native.rs").read_text(), name)


class UserCopyBeforeKmsRefTests(unittest.TestCase):
    def test_notify_vblank_writes_before_waiter(self):
        notify = body("events", "notify")
        reply = notify.index("request.write(16, &0u32)?")
        self.assertLess(reply, notify.index("event.into_raw()"))
        self.assertLess(reply, notify.index("kms_standalone_arm_vblank("))
        self.assertEqual(notify.count("request.write("), 1)

    def test_flip_reads_before_permissions(self):
        flip = body("display_controls", "flip")
        check = flip.index("permissions::require_flip(")
        self.assertLess(flip.index("request.read::<FlipRequest>"), check)
        self.assertLess(check, flip.index("UserSlice::new"))
        self.assertLess(flip.index(".read_slice("), flip.index("file.with_state("))
        self.assertEqual(flip.count("UserSlice::new"), 1)

    def test_flip_validates_all_heads_on_one_snapshot(self):
        src = (KERNEL / "nvidia-modeset/nvkms_display_controls_native.rs").read_text()
        wire = KERNEL / "nvidia-modeset/nvkms_wire.rs"
        flip = src[src.index("#[repr(C)]\nstruct FlipRequest"):src.index("fn dynamic_interest(")]
        run_rust_case(f'#![allow(unused_variables, dead_code)]\n#[path="{wire}"] mod wire;\n' + r"""
const FLIP_HEAD_BYTES:usize=wire::Abi::R580.flip_head_size() as usize;
type Status<T = ()> = Result<T, i32>;
const EINVAL:i32 = -22;
const ENOMEM:i32 = -12;
const GFP_KERNEL:u32 = 0;
unsafe trait FromBytes {}
mod kernel { pub mod bindings { pub const ENODEV:u32 = 19; } }
static mut RECORDS: [u8; 4 * FLIP_HEAD_BYTES] = [0; 4 * FLIP_HEAD_BYTES];
static mut READABLE: usize = 4 * FLIP_HEAD_BYTES;
static mut FAIL: bool = false;
static mut GETS: u32 = 0;
static mut LOCKED: bool = false;
struct Fault;
impl Fault {fn to_errno(&self) -> i32 {-14}}
struct UserPtr;
impl UserPtr { fn from_addr(addr:usize)->Self {Self} }
struct UserSlice(usize);
impl UserSlice {
    fn new(_:UserPtr,n:usize)->Self{Self(n)}
    fn reader(self)->Self{self}
    fn read_slice(&self, dst:&mut [u8])->Result<(),Fault> {
        assert_eq!(self.0, dst.len());
        unsafe {
            assert!(!LOCKED);
            if self.0 > READABLE {return Err(Fault)}
            dst.copy_from_slice(&RECORDS[..self.0]);
        }
        Ok(())
    }
}
struct KVVec(Vec<u8>);
impl KVVec {
    fn with_capacity(n:usize,_:u32)->Result<Self,()> {
        if unsafe {FAIL} {Err(())} else {Ok(Self(Vec::with_capacity(n)))}
    }
    fn resize(&mut self,n:usize,b:u8,_:u32)->Result<(),()> {self.0.resize(n,b);Ok(())}
}
impl std::ops::Deref for KVVec { type Target=[u8]; fn deref(&self)->&[u8]{ &self.0 } }
impl std::ops::DerefMut for KVVec { fn deref_mut(&mut self)->&mut [u8]{ &mut self.0 } }
struct Display;
impl Display { fn flip_ready(&self)->bool {true} }
struct Device {display:*const Display,heads:u32}
struct File;
impl File {
    fn with_state(&self, f:impl FnOnce(&File)->Status)->Status {
        unsafe { LOCKED=true; GETS+=1; }
        let r=f(self);
        unsafe { LOCKED=false; }
        r
    }
    fn device(&self,_:u32)->Option<Device> {Some(Device {display:&Display,heads:3})}
}
struct Request {address:u64,size:u32,count:u32,commit:u8}
impl Request {
    fn exact(&self,_:u32)->Status{Ok(())}
    fn read<T:FromBytes>(&self)->Status<T>{
        let request = FlipRequest {device:1,_pad:0,heads:2,count:self.count,commit:self.commit,_tail:[0;3]};
        assert_eq!(size_of::<T>(), size_of::<FlipRequest>());
        Ok(unsafe {std::mem::transmute_copy(&request)})
    }
}
mod permissions {pub fn require_flip(_:&super::File,_:u32)->super::Status{Ok(())}}
""" + flip.replace("super::wire::", "wire::") + r"""
fn main() {
    let check = |count,commit,want| {
        let r=flip(&File, &Request {address:1,size:3112,count,commit}, wire::Abi::R580);
        assert_eq!(r,want);
        assert!(!unsafe {LOCKED});
    };
    unsafe {
        RECORDS[4]=2;
        RECORDS[2*FLIP_HEAD_BYTES+4]=1;
        check(1,0,Ok(())); check(3,0,Ok(())); check(3,1,Err(-19));
        for head in [2u32,3,u32::MAX] {
            RECORDS[2*FLIP_HEAD_BYTES+4..2*FLIP_HEAD_BYTES+8].copy_from_slice(&head.to_ne_bytes());
            check(3,0,Err(-22)); check(3,1,Err(-22));
        }
        RECORDS[2*FLIP_HEAD_BYTES+4..2*FLIP_HEAD_BYTES+8].copy_from_slice(&1u32.to_ne_bytes());
        RECORDS[FLIP_HEAD_BYTES]=1;
        check(3,0,Err(-22));
        RECORDS[FLIP_HEAD_BYTES]=0;
        GETS=0;
        READABLE=3*FLIP_HEAD_BYTES-1;
        check(3,0,Err(-14));
        FAIL=true;
        check(1,0,Err(-12));
        assert_eq!({ GETS },0);
    }
}
""", "nvkms_flip_heads")

    def test_dynamic_edid_override_releases_device_before_user_copy(self):
        query = body("queries", "dpy_dynamic")
        read = query.index("device.read(info.dpy_id")
        self.assertLess(query.index("if connected && !ignore_edid && !override_edid {"), read)
        self.assertLess(read, query.index("drop(device);"))
        self.assertLess(query.index("drop(device);"), query.index(".read_slice(&mut edid"))
        self.assertLess(query.index("drop(device);"), query.index(".writer(DYNAMIC_REPLY"))
        index = body("modes", "index")
        self.assertLess(index.index("drop(pin);"), index.index("request.write("))
