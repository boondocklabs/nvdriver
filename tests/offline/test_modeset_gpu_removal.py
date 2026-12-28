# SPDX-License-Identifier: MIT
"""Run the native NVKMS file removal and slot release paths on the host."""
import unittest

from native_fixture import KERNEL, function, run_rust_case


class ModesetGpuRemovalTests(unittest.TestCase):
    def test_removal_frees_the_devices_of_the_removed_instance_only(self):
        src = (KERNEL / "nvidia-modeset/nvkms_device_native.rs").read_text()
        # The Rust path holds FILES_LOCK throughout open and publication,
        # eliminating the separate in-progress allocation list.
        alloc = function(src, "allocate_device")
        steps = ["files_lock()", "standalone_open(", "*slot = Device", "drop(files)"]
        positions = [alloc.index(step) for step in steps]
        self.assertEqual(positions, sorted(positions))
        methods = src[src.index("impl File {"):src.index("#[repr(C)]\nstruct Request")]
        run_rust_case(r"""
use std::{cell::UnsafeCell, mem, ptr, sync::atomic::{AtomicBool, AtomicU32, Ordering::*}};
type Status = Result<(), i32>;
const EINVAL: i32 = -22;
static GPU: AtomicU32 = AtomicU32::new(0);
static CLOSED: AtomicU32 = AtomicU32::new(0);
static LIST: AtomicBool = AtomicBool::new(false);
static OWNER: AtomicBool = AtomicBool::new(false);
static STATE: AtomicBool = AtomicBool::new(false);
struct Lock(&'static AtomicBool);
impl Lock {
    fn acquire(flag: &'static AtomicBool) -> Self {
        assert!(!flag.swap(true, Relaxed)); Self(flag)
    }
}
impl Drop for Lock { fn drop(&mut self) { assert!(self.0.swap(false, Relaxed)); } }
fn owner_lock() -> Lock { Lock::acquire(&OWNER) }
fn files_lock() -> Lock { Lock::acquire(&LIST) }
mod modeset_hw_commit_native {
    pub mod backend {
        use super::super::*;
        pub fn begin_remove(gpu: u32) {
            assert!(LIST.load(Relaxed)); GPU.store(gpu, Relaxed);
        }
    }
}
mod surface { pub fn drain() {} }
mod events {
    use super::*;
    pub struct Display(pub u32, pub u32);
    impl Display { pub fn gpu_id(&self) -> u32 { self.0 } }
    pub unsafe fn kms_standalone_close(raw: *mut Display) {
        assert!(LIST.load(Relaxed));
        assert!(!STATE.load(Relaxed) && !OWNER.load(Relaxed));
        // SAFETY: These file slots refer to live stack displays in main.
        let d = unsafe { &*raw };
        assert_eq!(d.0, GPU.load(Relaxed));
        assert_eq!(CLOSED.fetch_or(d.1, Relaxed) & d.1, 0, "double close");
    }
}
unsafe fn nv_rs_nvkms_ownership_release_device(_: u64, _: u32) {
    assert!(OWNER.load(Relaxed) && STATE.load(Relaxed));
}
unsafe fn nv_rs_nvkms_surface_release_device(_: u64, _: u32) {}
unsafe fn nv_rs_nvkms_state_rel_dev(_: u64, _: u32) {}
#[derive(Clone, Copy)]
struct Device { handle: u32, display: *mut events::Display }
struct State { devices: [Device; 2] }
struct File {
    next: UnsafeCell<*mut File>,
    lock: std::cell::Cell<&'static AtomicBool>,
    state: UnsafeCell<State>,
}
static mut FILES: *mut File = ptr::null_mut();
""" + methods + function(src, "remove_gpu") + r"""
fn main() {
    let slot = |handle, display| Device { handle, display };
    let file = |next, devices| File { next: UnsafeCell::new(next),
        lock: std::cell::Cell::new(&STATE), state: UnsafeCell::new(State { devices }) };
    let mut a = events::Display(100, 1);
    let mut b = events::Display(200, 2);
    let mut c = events::Display(100, 4);
    let mut d = events::Display(100, 8);
    let mut second = file(ptr::null_mut(), [slot(1, &mut c), slot(2, ptr::null_mut())]);
    let mut first = file(&raw mut second, [slot(1, &mut a), slot(2, &mut b)]);
    // SAFETY: The list and slots stay live for this single-threaded test.
    unsafe { FILES = &raw mut first };
    remove_gpu(100);
    assert_eq!(CLOSED.load(Relaxed), 5);
    assert_eq!(first.release_device(1), Err(EINVAL));
    assert_eq!(second.release_device(1), Err(EINVAL));
    remove_gpu(100);
    assert_eq!(CLOSED.load(Relaxed), 5);
    first.with_state(|s| s.devices[0] = slot(3, &mut d));
    assert_eq!(first.release_device(1), Err(EINVAL)); // stale handle after rebind
    remove_gpu(200);
    assert_eq!(CLOSED.load(Relaxed), 7);
    remove_gpu(100);
    assert_eq!(CLOSED.load(Relaxed), 15);
    assert!(!LIST.load(Relaxed));
}
""", "modeset_gpu_removal")
