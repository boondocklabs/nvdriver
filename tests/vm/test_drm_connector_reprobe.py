"""Exercise native Rust DRM connector detection with changing KMS snapshots."""

import sys
import unittest
from functools import partial
from pathlib import Path

if __package__:
    from .cc_helper import run_probe
else:
    from cc_helper import run_probe

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "offline"))
from native_fixture import KERNEL, function, run_rust


class ConnectorReprobeTests(unittest.TestCase):
    def test_detect_reflects_completed_snapshots(self):
        source = (KERNEL / "nvidia-drm/drm_atomic_native.rs").read_text()
        gate = source[source.index("const CLOSED:"):source.index("impl Device {")]
        callbacks = source[source.index("unsafe fn query_connectors("):source.index(
            "ops_table!(", source.index("unsafe extern \"C\" fn connector_detect("))]
        run_rust(MOCK + gate.replace("pub(super)", "pub(crate)") +
                 function(source, "connection_status") + "\nunsafe " + function(source, "crtc_mask") +
                 callbacks + CASES, runner=partial(run_probe, case_name="drm_connector_reprobe"))


MOCK = r"""
#![allow(non_camel_case_types,non_upper_case_globals)]
use core::{ffi::c_void,ptr,sync::atomic::{AtomicU32,Ordering}};
const MAX_CONNECTORS: usize = 2;
mod b { pub unsafe fn msleep(_:u32) { panic!("KMS reference leaked") } }
mod d {
    pub type drm_connector_status = bool;
    pub const drm_connector_status_connector_status_connected: bool = true;
    pub const drm_connector_status_connector_status_disconnected: bool = false;
    #[derive(Default,Clone,Copy)]
    pub struct nv_rs_kms_connector_info {
        pub dpy_id:u32, pub connected:u8, pub sor_index:u32, pub type_:u32, pub possible_heads:u32,
    }
    pub struct drm_connector { pub dev: *mut super::Device }
}
use d::nv_rs_kms_connector_info as Info;
struct CrtcBase { index:u32 }
struct Crtc { base:CrtcBase }
struct Device { kms:*mut c_void, kms_users:AtomicU32, heads:u32, crtcs:[Crtc;2] }
fn device(dev:*mut Device)->*mut Device { dev }
struct Encoder { possible_crtcs:u32 }
#[repr(C)]
struct Connector { base:d::drm_connector, encoder:Encoder, info:Info }
#[derive(Default)]
struct Kms { listed:[Info;MAX_CONNECTORS], count:u32, calls:u32, error:i32 }
struct Ops { query_connectors: unsafe fn(*mut c_void,*mut Info,u32,*mut u32)->i32 }
fn ops() -> Ops {
    Ops { query_connectors: |kms, out, capacity, count| unsafe {
        let state = &mut *kms.cast::<Kms>();
        assert_eq!(capacity as usize, MAX_CONNECTORS);
        state.calls += 1;
        ptr::copy_nonoverlapping(state.listed.as_ptr(),out,state.count.min(capacity) as usize);
        *count = state.count;
        state.error
    } }
}
"""

CASES = r"""
fn main() {
    let mut kms = Kms::default();
    let mut dev = Device {
        kms: (&raw mut kms).cast(), kms_users:AtomicU32::new(0), heads:2,
        crtcs:[3,1].map(|index| Crtc { base:CrtcBase { index } }),
    };
    let mut conn = Connector {
        base:d::drm_connector { dev:&raw mut dev }, encoder:Encoder { possible_crtcs:0 },
        info:Info { dpy_id:8, connected:1, ..Info::default() }
    };
    let raw = (&raw mut conn).cast();
    let detect = |force| unsafe { connector_detect(raw,force) };
    kms.listed[0] = Info { dpy_id:4, connected:1, ..Info::default() };
    kms.count = 1;
    assert!(detect(false) && kms.calls == 0);
    kms.error = -1;
    assert!(detect(true) && kms.calls == 1);
    kms.error = 0;
    for count in [MAX_CONNECTORS as u32, u32::MAX] {
        kms.count = count;
        assert!(detect(true), "a full snapshot can omit other displays");
    }
    kms.count = 1;
    assert!(!detect(true));
    kms.listed[0] = Info { dpy_id:8, connected:1, sor_index:3, type_:5, possible_heads:2 };
    assert!(detect(true));
    assert_eq!((conn.info.sor_index,conn.info.type_,conn.info.possible_heads), (3,5,2));
    assert_eq!(conn.encoder.possible_crtcs,1 << 1);
    kms.listed[0].possible_heads = 0;
    assert!(detect(true));
    assert_eq!(conn.encoder.possible_crtcs,(1 << 1) | (1 << 3));
    kms.count = 0;
    assert!(!detect(true));
    unsafe { KmsAccess::drain(&raw mut dev); }
    let calls = kms.calls;
    kms.count = 1;
    assert!(!detect(true) && kms.calls == calls);
}
"""


if __name__ == "__main__":
    unittest.main()
