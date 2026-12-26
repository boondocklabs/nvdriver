"""Exercise the Rust DRM connector's custom EDID reader and hotplug fallback."""

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "offline"))
from native_fixture import KERNEL, run_rust


class ConnectorEdidTests(unittest.TestCase):
    def test_reprobe(self):
        source = (KERNEL / "nvidia-drm/drm_atomic_native.rs").read_text()
        gate = source[source.index("const CLOSED:"):source.index("impl Device {")]
        limit = source[source.index("const MAX_EDID_BYTES:"):source.index("const MAX_CONNECTORS:")]
        callbacks = source[source.index("struct Edid {"):source.index("unsafe fn query_connectors(")]
        run_rust(MOCK + gate.replace("pub(super)", "pub(crate)") + limit + callbacks + CASES)


MOCK = r"""
#![allow(non_camel_case_types,non_upper_case_globals,non_snake_case)]
use core::{ffi::c_void,ptr,sync::atomic::{AtomicU32,Ordering}};
struct Device { kms:*mut c_void, kms_users:AtomicU32 }
fn device(dev:*mut Device)->*mut Device { dev }
struct Info { dpy_id:u32 }
#[repr(C)]
struct Connector { base:d::drm_connector, info:Info }
struct Kms { marker:u8, audio:bool, len:u32, error:i32, calls:u32 }
struct Ops { get_edid: unsafe fn(*mut c_void,u32,*mut u8,u32,*mut u32)->i32 }
fn ops() -> Ops {
    Ops { get_edid: |kms,id,out,capacity,len| unsafe {
        let source = &mut *kms.cast::<Kms>();
        assert_eq!((id, capacity as usize), (8,MAX_EDID_BYTES));
        source.calls += 1;
        *len = source.len;
        *out = source.marker;
        *out.add(0x7e) = 1;
        *out.add(128) = 2;
        *out.add(131) = if source.audio { 1 << 6 } else { 0 };
        source.error
    } }
}
mod b {
    use super::*;
    pub const ENODATA: u32 = 61;
    pub const GFP_KERNEL:u32 = 1;
    pub const __GFP_ZERO:u32 = 2;
    pub static mut FAIL:bool = false;
    pub static mut LIVE:bool = false;
    pub unsafe fn msleep(_:u32) { panic!("KMS reference leaked") }
    pub unsafe fn __kmalloc_noprof(n:usize,flags:u32)->*mut c_void {
        unsafe {
            assert!(!LIVE && n==MAX_EDID_BYTES && flags==GFP_KERNEL|__GFP_ZERO);
            if FAIL { return ptr::null_mut(); }
            LIVE=true;
            Box::into_raw(Box::new([0u8; MAX_EDID_BYTES])).cast()
        }
    }
    pub unsafe fn kfree(bytes:*mut c_void) {
        unsafe {
            assert!(LIVE);
            LIVE=false;
            drop(Box::from_raw(bytes.cast::<[u8; MAX_EDID_BYTES]>()));
        }
    }
}
mod d {
    use super::*;
    pub struct drm_connector {
        pub dev:*mut Device, pub blob:u8, pub audio:bool, pub modes:i32, pub preferred:bool,
        pub reject:bool, pub updates:u32,
    }
    pub struct Parsed { marker:u8, audio:bool }
    pub unsafe fn drm_edid_read_custom(
        connector:*mut drm_connector,
        read:Option<unsafe extern "C" fn(*mut c_void,*mut u8,u32,usize)->i32>,
        context:*mut c_void,
    )->*const Parsed {
        unsafe {
            if (*connector).reject { return ptr::null(); }
            let read = read.unwrap();
            let mut base = [0u8;128];
            let mut ext = [0u8;128];
            assert_eq!(read(context,base.as_mut_ptr(),0,128),0);
            let available = read(context,ext.as_mut_ptr(),1,128)==0;
            assert_eq!(read(context,ext.as_mut_ptr(),u32::MAX,128),-61);
            let audio = base[0x7e]>0 && available && ext[0]==2 && ext[3] & 0x40 != 0;
            Box::into_raw(Box::new(Parsed { marker:base[0], audio }))
        }
    }
    pub unsafe fn drm_edid_connector_update(connector:*mut drm_connector,edid:*const Parsed) {
        unsafe {
            (*connector).updates += 1;
            (*connector).blob = edid.as_ref().map_or(0,|e| e.marker);
            (*connector).audio = edid.as_ref().is_some_and(|e| e.audio);
        }
    }
    pub unsafe fn drm_edid_connector_add_modes(connector:*mut drm_connector)->i32 {
        unsafe { (*connector).modes }
    }
    pub unsafe fn drm_edid_free(edid:*const Parsed) {
        unsafe { drop(Box::from_raw(edid.cast_mut())); }
    }
    pub fn drm_add_modes_noedid(_: *mut drm_connector,w:u32,h:u32)->i32 {
        assert_eq!((w,h),(1920,1080));
        2
    }
    pub unsafe fn drm_set_preferred_mode(c: *mut drm_connector,w:u32,h:u32) {
        assert_eq!((w,h),(1920,1080));
        unsafe { (*c).preferred = true; }
    }
}
"""

CASES = r"""
fn check(conn:&mut Connector, modes:i32, blob:u8, fallback:bool, audio:bool) {
    let updates = conn.base.updates;
    conn.base.preferred = false;
    assert_eq!(unsafe { connector_modes(ptr::from_mut(conn).cast()) },modes);
    assert_eq!(conn.base.updates,updates+1);
    assert_eq!((conn.base.blob,conn.base.preferred,conn.base.audio),(blob,fallback,audio));
    assert!(!unsafe { b::LIVE });
}

fn main() {
    let mut kms = Kms { marker:42, audio:true, len:256, error:0, calls:0 };
    let mut dev = Device { kms:(&raw mut kms).cast(), kms_users:AtomicU32::new(0) };
    let mut conn = Connector {
        base:d::drm_connector { dev:&raw mut dev, blob:0, audio:false, modes:3,
                                preferred:false, reject:false, updates:0 },
        info:Info { dpy_id:8 }
    };
    check(&mut conn,3,42,false,true);
    kms.audio = false;
    kms.marker = 43;
    check(&mut conn,3,43,false,false);
    kms.audio = true;
    check(&mut conn,3,43,false,true);
    kms.error = -5;
    check(&mut conn,2,0,true,false);
    kms.error = 0;
    kms.len = 128; // Advertised extension is outside the reported length.
    check(&mut conn,3,43,false,false);
    for len in [64, MAX_EDID_BYTES as u32 + 1] {
        kms.len = len;
        check(&mut conn,2,0,true,false);
    }
    kms.len = 256;
    conn.base.reject = true;
    check(&mut conn,2,0,true,false);
    conn.base.reject = false;
    conn.base.modes = 0; // Valid blob with no usable modes.
    check(&mut conn,2,43,true,true);
    unsafe { b::FAIL = true; }
    check(&mut conn,2,0,true,false);
    unsafe { b::FAIL = false; }
    conn.base.modes = 3;
    check(&mut conn,3,43,false,true);
    dev.kms = ptr::null_mut();
    check(&mut conn,2,0,true,false);
    dev.kms = (&raw mut kms).cast();
    check(&mut conn,3,43,false,true);
    unsafe { KmsAccess::drain(&raw mut dev); }
    let calls = kms.calls;
    check(&mut conn,2,0,true,false);
    assert_eq!(kms.calls,calls);
}
"""


if __name__ == "__main__":
    unittest.main()
