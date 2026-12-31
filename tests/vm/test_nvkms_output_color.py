"""Validate explicit-mode color requests using the native wire, EDID and DP link code."""
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "offline"))
from native_fixture import KERNEL, function, run_rust_case  # noqa: E402


class OutputColorTests(unittest.TestCase):
    def test_the_requested_color_decides(self):
        root = KERNEL / "nvidia-modeset"
        core = KERNEL.parent / "src/nvidia/src"
        modes = (root / "nvkms_modes_native.rs").read_text()
        queries = (root / "nvkms_queries_native.rs").read_text()
        backend = (root / "modeset_backend_native.rs").read_text()
        types = modes[modes.index("#[repr(C)]\nstruct SyncRanges"):modes.index("struct CText")]
        run_rust_case(f"""
#![allow(dead_code,unused_unsafe)]
#[path="{root}/nvkms_wire.rs"] mod wire;
#[path="{root}/hdmi_sink.rs"] mod hdmi_sink;
#[path="{root}/modeset_dp.rs"] mod dp;
#[path="{root}/modeset_route.rs"] mod route;
#[path="{core}/le.rs"] mod le;
#[path="{core}/nvkms/modes.rs"] mod modes;
mod modeset_connectors_native {{
    #[path="{root}/modeset_connector_abi.rs"] pub mod connector;
}}
""" + r"""
use modeset_connectors_native::connector::*;
use wire::{Abi,protocol};
use modes::*;
use std::{cell::Cell, mem::offset_of};
const EINVAL:i32=-22;
const ENOMEM:i32=-12;
const GFP_KERNEL:usize=0;
type Status<T=()>=Result<T,i32>;
unsafe trait FromBytes {}
unsafe trait AsBytes {
    fn as_bytes(&self)->&[u8] {
        unsafe { std::slice::from_raw_parts(std::ptr::from_ref(self).cast::<u8>(),std::mem::size_of_val(self)) }
    }
}
fn nv_rs_nvkms_edid_sync_limits(buf:&[u8])->Option<[u32;4]> { modes::extract_edid_sync_limits(buf) }
struct InfoRequest;
impl InfoRequest {
    fn parse(tail:[u8;16])->Status<Self> {assert_eq!(tail,[0;16]);Ok(Self)}
    fn write(&self,_:&StockTiming,_:bool,_:bool,_:bool)->Status<u32>{Ok(0)}
}
thread_local! {
    static PIN:Cell<bool>=Cell::new(false);
    static DEPTH:Cell<u8>=Cell::new(0xb5);
    static CLOCK:Cell<u8>=Cell::new(30);
    static LINKS:Cell<u32>=Cell::new(0);
    static ASKED:Cell<u32>=Cell::new(0);
    static VALID:Cell<u8>=Cell::new(0);
}
struct KBox<T>(T);
impl<const N:usize> KBox<[u8;N]> {
    fn zeroed(_:usize)->Result<Box<[u8;N]>,()> {Ok(Box::new([0;N]))}
}
struct Request {address:u64,size:u32,input:[u8;304]}
impl Request {
    fn exact(&self,size:u32)->Status {assert_eq!(self.size,size);Ok(())}
    fn read<T:FromBytes>(&self)->Status<T> {
        assert!(!PIN.get());
        assert_eq!(self.size as usize, size_of::<T>() + if self.size==664 {360} else {352});
        Ok(unsafe{self.input.as_ptr().cast::<T>().read_unaligned()})
    }
    fn writer(&self, offset:usize,size:usize)->Writer {
        assert!(!PIN.get());
        assert_eq!(offset+size,self.size as usize);
        Writer
    }
}
struct Writer;
impl Writer {
    fn write_slice(&self,bytes:&[u8])->Result<(),Error>{
        assert_eq!(bytes[8],4);
        assert_eq!(bytes[80],4);
        assert_eq!(bytes[160],bytes[0]);
        VALID.set(bytes[0]); Ok(())
    }
}
struct Error;
impl Error {fn to_errno(self)->i32{EINVAL}}
struct Caps{core_channel_class:u32}
impl Caps {fn uses_gmc_abi(&self)->bool{true}}
struct Display {
    route:route::Route, caps:Caps, dp:dp::Cache, rm_disp_ready:bool, h_client:u32
}
struct File {display:Display, removing:std::cell::UnsafeCell<bool>}
impl File {
    fn with_state<'a,T>(&'a self, f:impl FnOnce(&'a Self)->T)->T {f(self)}
}
static OPEN_LOCK:u32=1;
static KMS_LOCK:u32=2;
struct Opaque;
impl Opaque {fn cast_into(lock:*const u32)->*const u32{lock}}
struct Guard;
impl Guard {fn lock(_:*const u32)->Self{Self}}
fn dp_caps(client:u32,sor:u32,gmc:bool)->(u32,(),u8) {
    assert_eq!((client,sor,gmc),(7,2,true));
    LINKS.set(LINKS.get()+1); (0,(),CLOCK.get())
}
fn nv_rs_nvkms_output_bpc(edid:&[u8],dp:bool,color:&[u8;16])->Status<Option<u32>>{
    assert!(PIN.get() && dp);
    ASKED.set(ASKED.get()+1);
    modes::requested_output_bpc(edid,dp,color)
}
fn nv_rs_nvkms_mode_validate(mode:&NvkmsModeTiming,w:u32,h:u32,c:u32)->Result<(),i32>{
    modes::validate_mode_timing(mode,w,h,c)
}
mod queries {
    use super::*;
    pub const EDID_CAPACITY:usize=2048;
    pub fn display_slot(_: &File, dev:u32, disp:u32)->Status{
        if (dev,disp)==(1,1){Ok(())}else{Err(EINVAL)}
    }
    pub fn query_dpy(file:&File,abi:Abi,ids:[u32;3])->Status<(Pin<'_>,Connector,())>{
        display_slot(file,ids[0],abi.display(ids[1]))?;
        if ids[2]!=4{return Err(EINVAL)}
        assert!(!PIN.replace(true));
        Ok((Pin(file),Connector{connector_type:DP,dpy_id:4,sor_index:2,..Default::default()},()))
    }
    pub struct Pin<'a>(&'a File);
    impl Drop for Pin<'_> {fn drop(&mut self){assert!(PIN.replace(false));}}
    impl Pin<'_> {
        pub fn core_class(&self)->u32{self.0.display.caps.core_channel_class}
        pub fn read(&self,dpy:u32,b:&mut [u8])->u32 {
            assert_eq!(dpy,4);
            b[1..7].fill(255);
            b[18..21].copy_from_slice(&[1,4,DEPTH.get()]);
            b[127]=b[..127].iter().fold(0u8, |x,&y|x.wrapping_sub(y));
            128
        }
        pub(super) """ + function(queries, "output_valid", "    ") + """
    }
    impl File {
        """ + function(backend, "output_fits", "    ") + """
    }
}
""" + types + function(modes, "explicit") + r"""
fn main(){
    let mut file=File{removing:std::cell::UnsafeCell::new(false),display:Display{
        route:route::Route{id:4,..Default::default()},caps:Caps{core_channel_class:0xca7d},
        dp:unsafe{std::mem::zeroed()},rm_disp_ready:true,h_client:7,
    }};
    file.display.dp.publish(4,1,Some(dp::Sink{lanes:4,rate:30,enhanced:false,repeaters:None}));
    for abi in [Abi::R580,Abi::R615,Abi::R620] {
        let validate=|file:&File,dpy:u8,format:Option<u8>,bpc:Option<u8>,clock:u64| {
            LINKS.set(0); ASKED.set(0);
            let mut req=Request{address:4096,size:abi.validate_mode_size(),input:[0;304]};
            let b=&mut req.input;
            b[0]=1;
            b[4]=if abi==Abi::R620 {0}else{1};
            b[8]=dpy;
            let timing=if abi==Abi::R580 {192}else{
                b[188]=format.unwrap_or(0);
                b[192]=u8::from(format.is_some());
                b[196]=bpc.unwrap_or(0);
                b[200]=u8::from(bpc.is_some());
                208
            };
            b[timing..timing+8].copy_from_slice(&clock.to_ne_bytes());
            for (n,x) in [3840u16,4016,4104,4400,0,2160,2168,2178,2250].into_iter().enumerate() {
                let i=timing+12+2*n;
                b[i..i+2].copy_from_slice(&x.to_ne_bytes());
            }
            let rc=explicit(file,&req,abi);
            assert!(!PIN.get());
            (rc.map(|()|VALID.get()),ASKED.get(),LINKS.get())
        };
        let hz=594_000_000;
        assert_eq!(validate(&file,4,None,None,hz),(Ok(1),0,0));
        if abi==Abi::R580 {continue;}
        assert_eq!(validate(&file,4,Some(0),None,hz),(Ok(1),1,0));
        assert_eq!(validate(&file,4,Some(1),Some(10),hz),(Ok(0),1,0));
        assert_eq!(validate(&file,4,None,Some(10),hz),(Ok(1),1,1));
        CLOCK.set(20); // HBR2 fits 8 bpc, but a requested 10 must not fall back.
        assert_eq!(validate(&file,4,None,Some(10),hz),(Ok(0),1,1));
        assert_eq!(validate(&file,4,None,Some(8),hz),(Ok(1),1,1));
        CLOCK.set(30);
        file.display.route.rgb8=true;
        assert_eq!(validate(&file,4,None,Some(8),hz),(Ok(1),1,1));
        assert_eq!(validate(&file,4,None,Some(10),hz),(Ok(0),1,0));
        file.display.route.rgb8=false;
        assert_eq!(validate(&file,8,None,Some(10),hz),(Err(EINVAL),0,0));
        assert_eq!(validate(&file,4,Some(0),Some(10),0),(Ok(0),0,0));
    }
}
""", "nvkms_output_color")


if __name__ == "__main__":
    unittest.main()
