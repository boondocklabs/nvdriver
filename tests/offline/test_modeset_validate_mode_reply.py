# SPDX-License-Identifier: MIT
"""NVKMS native validation reply, mode usage and bounded text copyout."""
import unittest

from native_fixture import KERNEL, run_rust


class ValidateModeReply(unittest.TestCase):
    def test_range_resolution_and_mode_usage(self):
        source = (KERNEL / "nvidia-modeset/nvkms_modes_native.rs").read_text()
        policy = source[source.index("#[repr(C)]\nstruct SyncRanges"):source.index("    fn accepts(")]
        run_rust("""
unsafe trait AsBytes {
    fn as_bytes(&self) -> &[u8] {
        unsafe { core::slice::from_raw_parts(core::ptr::from_ref(self).cast(),size_of_val(self)) }
    }
}
fn nv_rs_nvkms_edid_sync_limits(edid:&[u8])->Option<[u32;4]>{
    (!edid.is_empty()).then_some([30_000,75_000,48_000,144_000])
}
""" + policy + """
}
fn main(){
    let mut params:Validation=unsafe{core::mem::zeroed()};
    let mut r=[0;148];
    params.horizontal._flags=1;
    params.horizontal.count=1;
    params.horizontal.bounds[0]=[32_000,30_000];
    params.vertical._flags=3;
    params.vertical.count=1;
    params.vertical.bounds[0]=[61_000,58_000];
    params.resolve(&[1],&mut r);
    assert_eq!((r[4],r[76]),(1,2));
    assert_eq!(params.horizontal.bounds[0],[32_000,30_000]);
    assert_eq!(params.vertical.bounds[0],[144_000,48_000]);
    params._ignore_edid=1;
    params.horizontal.count=9;
    params.vertical._flags=3;
    params.resolve(&[1],&mut r);
    assert_eq!((r[0],r[4],r[76]),(1,4,3));
    assert_eq!(params.horizontal.bounds[0],[55_000,28_000]);
    let mut usage=[0u8;192];
    params.max_depth[0]=8;
    params.usage(0xc57d,&mut usage);
    assert_eq!(u64::from_ne_bytes(usage[16..24].try_into().unwrap()),1);
    assert_eq!(u64::from_ne_bytes(usage[40..48].try_into().unwrap()),0x9_ffff_efff);
    assert_eq!((usage[0],usage[8],usage[168]),(1,1,1));
    usage.fill(0);
    params.usage(0xc07d,&mut usage);
    assert_eq!((usage[0],usage[8],usage[24],usage[48]),(1,0,1,0));
}
""")

    def test_info_limit_termination_and_rejection(self):
        source = (KERNEL / "nvidia-modeset/nvkms_modes_native.rs").read_text()
        timing = source[source.index("#[derive(Default)]\nstruct StockTiming"):source.index("// SAFETY: All bytes")]
        ctext = source[source.index("struct CText"):source.index("fn describe(")]
        info = source[source.index("struct InfoRequest"):source.index("fn index(")]
        run_rust(r"""
#![allow(dead_code)]
extern crate self as kernel;
use core::fmt::{self,Write};
mod bindings {pub const EPERM:i32=1;}
const ENOMEM:i32=-12;
const GFP_KERNEL:u32=0;
type Status<T>=Result<T,i32>;
struct KBox<T>(T);
impl<const N:usize> KBox<[u8;N]> {
    fn zeroed(_:u32)->Result<Box<[u8;N]>,()>{Ok(Box::new([0;N]))}
}
struct Request {address:u64,size:u32,command:u32}
struct Error;
impl Error {fn to_errno(self)->i32{-14}}
impl Request {
    fn writer(self,off:usize,n:usize)->Self{
        assert_eq!((off,n),(0,self.size as usize)); self
    }
    fn write_slice(self,data:&[u8])->Result<(),Error>{
        assert_eq!(data.len(),self.size as usize);
        unsafe {core::ptr::copy_nonoverlapping(data.as_ptr(),self.address as *mut u8,data.len());}
        Ok(())
    }
}
""" + timing + ctext + info + r"""
fn main() {
    let mut tail=[0;16];
    tail[..4].copy_from_slice(&2049u32.to_ne_bytes());
    assert!(InfoRequest::parse(tail).is_err());
    tail[..4].copy_from_slice(&2048u32.to_ne_bytes());
    tail[8..].fill(255);
    assert!(InfoRequest::parse(tail).is_err());
    let mut dst=[0xa5u8;2049];
    tail[8..].copy_from_slice(&(dst.as_mut_ptr() as u64).to_ne_bytes());
    let mut info=InfoRequest::parse(tail).unwrap();
    let timing=StockTiming{horizontal:[1920,2008,2052,2200,0],vertical:[1080,1084,1089,1125],
        refresh_mhz:60000,clock_hz:148500000,..Default::default()};
    let n=info.write(&timing,true,false,false).unwrap() as usize;
    let s=std::str::from_utf8(&dst[..n-1]).unwrap();
    assert!(s.contains("1920 x 1080 @ 60 Hz") && s.contains("148.50 MHz"));
    assert!(s.contains("Requested output color is unsupported"));
    assert_eq!((dst[n-1],dst[n]),(0,0xa5));
    dst.fill(0xa5);
    info.capacity=1;
    assert_eq!(info.write(&timing,false,true,true),Ok(0));
    assert_eq!(dst[0],0xa5);
    assert_eq!(info.write(&timing,true,true,true),Ok(1));
    assert_eq!((dst[0],dst[1]),(0,0xa5));
    info.capacity=6;
    assert_eq!(info.write(&timing,true,true,true),Ok(6));
    assert_eq!(&dst[..7],b"1920 \0\xa5");
}
""")
