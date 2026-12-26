# SPDX-License-Identifier: MIT
"""Behavioral checks for the Rust RM and KMS trace producers."""
import unittest

from native_fixture import KERNEL, function, run_rust


class TraceNative(unittest.TestCase):
    def test_final_reply_and_log_suppression(self):
        src = (KERNEL / "nvidia/rmapi_trace.rs").read_text()
        run_rust(function(src, "failure") + "\n" + function(src, "report_control") + """
fn main() {
    for (esc, id_at, st_at, size) in [(0x2a,8,28,32),(0x2b,12,28,32),(0x2b,12,40,48)] {
        let mut buf = vec![0; size];
        buf[..4].copy_from_slice(&0x1234u32.to_ne_bytes());
        buf[id_at..id_at+4].copy_from_slice(&0x215u32.to_ne_bytes());
        assert_eq!(failure(esc, &buf), None);
        buf[st_at..st_at+4].copy_from_slice(&0x1fu32.to_ne_bytes());
        assert_eq!(failure(esc, &buf), Some((0x1234,0x215,0x1f)));
        for end in 0..32 {
            assert_eq!(failure(esc, &buf[..end]), None);
        }
        assert_eq!(failure(0x4e, &buf), None);
    }
    assert!(!report_control(0x215,0x1f,128));
    assert!(report_control(0x215,0x1f,127));
    assert!(!report_control(0x90960105,0x80,16));
    assert!(report_control(0x90960105,0x81,16));
    assert!(!report_control(0x20808546,0x56,0));
    assert!(report_control(0x20808546,0x1f,0));
}
""")

    def test_read_failure_never_publishes_zero(self):
        src = (KERNEL / "nvidia-modeset/modeset_semsurf_native.rs").read_text()
        run_rust("""
const EINVAL:i32=-22;
struct State { values:[u64;2] }
struct Handles { client:u32, surface:u32 }
struct Semaphore { rm:Handles }
impl Semaphore {
    fn with_state<T>(&self, f:impl FnOnce(&State)->T) -> T {
        f(&State { values:[0,1<<40] })
    }
}
fn nv_rs_modeset_read_semsurf(client:u32,surface:u32,index:u64)->Result<u64,i32>{
    assert_eq!((client,surface),(4,5));
    if index==0 { Err(-16) } else { Ok(42) }
}
""" + function(src, "read_value") + "\nunsafe " + function(src, "kms_semsurf_read") + """
fn main() {
    let mut local=Semaphore { rm:Handles {client:0,surface:0} };
    let mut rm=Semaphore { rm:Handles {client:4,surface:5} };
    let mut value=7;
    unsafe {
        assert_eq!(kms_semsurf_read(&mut rm,0,&mut value),-16);
        assert_eq!(value,7);
        assert_eq!(kms_semsurf_read(&mut rm,1,&mut value),0);
        assert_eq!(value,42);
        assert_eq!(kms_semsurf_read(&mut local,u64::MAX,&mut value),-22);
        assert_eq!(value,42);
        assert_eq!(kms_semsurf_read(&mut local,0,&mut value),0);
        assert_eq!(value,0);
        assert_eq!(kms_semsurf_read(&mut local,1,&mut value),0);
        assert_eq!(value,1<<40);
        assert_eq!(kms_semsurf_read(&mut rm,0,std::ptr::null_mut()),-22);
    }
}
""")
