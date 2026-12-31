# SPDX-License-Identifier: MIT
"""Exercise AUX retries, eDP quirks and shared SOR power control in native Rust."""
import unittest

from native_fixture import KERNEL, function, run_rust


class DisplayPortPower(unittest.TestCase):
    def test_link_power(self):
        source = (KERNEL / "nvidia-modeset/modeset_dp_power.rs").read_text()
        run_rust(r"""
extern crate self as kernel;
use std::sync::atomic::{AtomicU8,AtomicU32,Ordering::{self, Relaxed}};
const EIO:i32 = -5;
#[macro_export] macro_rules! pr_warn { ($($tt:tt)*) => {} }
struct Display { h_client:u32, dp_wake:[AtomicU8;32], dp_down:AtomicU32 }
static WRITES:AtomicU32=AtomicU32::new(0);
static RETRIES:AtomicU32=AtomicU32::new(0);
static LINKS:AtomicU32=AtomicU32::new(0);
static FAIL:AtomicU32=AtomicU32::new(0);
static DPCD:AtomicU8=AtomicU8::new(1);
mod bindings {
    pub unsafe fn ktime_get()->i64 { super::RETRIES.load(super::Relaxed) as i64*1_000_000 }
    pub unsafe fn msleep(n:u32) {
        assert_eq!(n,20);
        super::RETRIES.fetch_add(1,super::Relaxed);
    }
}
fn control(client:u32, cmd:u32, m:&mut [u32])->u32 {
    assert_eq!((client,m[1]),(7,2));
    match cmd {
        0x00731341 => {
            WRITES.fetch_add(1,Relaxed);
            m[11]=99;
            if FAIL.load(Relaxed)!=0 { return 1; }
            match m[4] {
                0x119=>assert_eq!(m[5],1),
                0x600=>DPCD.store(m[5] as u8,Relaxed),
                _=>panic!()
            }
            m[9]=1;
        }
        0x00731356 => { LINKS.fetch_add(1,Relaxed); }
        0x00731361 => { m[2]=0; }
        _=>panic!()
    }
    0
}
fn aux_read(_:u32,_:u32,address:u32,out:&mut [u8])->bool {
    out[0]=match address { 0=>0x12, 0x600=>DPCD.load(Relaxed), 0x2211=>3, _=>panic!() };
    true
}
""" + "\n".join(function(source, f) for f in
                  ("skip_poweroff", "write", "read", "main_link", "power", "wake_before_training")) + """
fn main() {
    let d=Display{h_client:7, dp_wake:std::array::from_fn(|_|AtomicU8::new(0)), dp_down:AtomicU32::new(0)};
    let mut edid=[0u8;128];
    assert!(!skip_poweroff(&edid));
    for id in [[6,0xaf,0x9b,0x10], [6,0xaf,0x9b,0x11], [0x22,0xf0,0x2f,0x19]] {
        edid[8..12].copy_from_slice(&id);
        assert!(skip_poweroff(&edid));
    }
    assert!(!wake_before_training(&d,3,false));
    assert_eq!(power(&d,2,false,false,true),Ok(false));
    assert_eq!(DPCD.load(Relaxed),2);
    assert_eq!(LINKS.load(Relaxed),0);
    assert_eq!(WRITES.load(Relaxed),2);
    assert_eq!(d.dp_down.load(Relaxed),2);
    FAIL.store(1,Relaxed);
    assert!(!wake_before_training(&d,2,false));
    assert_eq!(RETRIES.load(Relaxed),60);
    assert_eq!(d.dp_down.load(Relaxed),2);
    FAIL.store(0,Relaxed);
    assert!(wake_before_training(&d,2,false));
    assert_eq!(DPCD.load(Relaxed),1);
    assert_eq!(d.dp_down.load(Relaxed),0);
    assert_eq!(power(&d,2,false,false,false),Ok(false));
    assert_eq!(LINKS.load(Relaxed),1);
    assert!(wake_before_training(&d,2,true));
    assert_eq!(LINKS.load(Relaxed),2);
}
""")
