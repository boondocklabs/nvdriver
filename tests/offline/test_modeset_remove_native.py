# SPDX-License-Identifier: MIT
import unittest

from native_fixture import KERNEL, run_rust


class ModesetRemoval(unittest.TestCase):
    def test_irq_readers_drain_before_close(self):
        src = (KERNEL / "nvidia-drm/drm_atomic_native.rs").read_text()
        gate = src[src.index("const CLOSED:"):src.index("impl Device {")]
        run_rust("""
use std::sync::atomic::{AtomicU32, Ordering};
use std::ffi::c_void;
mod b { pub unsafe fn msleep(_: u32) { std::thread::yield_now(); } }
struct Device { kms_users: AtomicU32, kms: *mut c_void }
mod driver {
    use super::*;
""" + gate + """
}
fn main() {
    use driver::KmsAccess;
    let mut device = Device { kms_users: AtomicU32::new(0), kms: std::ptr::null_mut() };
    let raw = std::ptr::from_mut(&mut device);
    let held = unsafe { KmsAccess::enter(raw) }.unwrap();
    let address = raw as usize;
    let closer = std::thread::spawn(move || unsafe { KmsAccess::drain(address as *mut Device) });
    while device.kms_users.load(Ordering::Acquire) == 1 { std::thread::yield_now(); }
    assert!(!closer.is_finished());
    assert!(unsafe { KmsAccess::enter(raw) }.is_none());
    drop(held);
    closer.join().unwrap();
    assert!(unsafe { KmsAccess::enter(raw) }.is_none());
}
""")

    def test_shared_pages_leave_inventory_once_and_survive_first_put(self):
        src = (KERNEL / "nvidia-modeset/modeset_memory_native.rs").read_text()
        inventory = src[src.index("pub(super) struct Inventory"):src.index("    pub(super) fn close(")]
        run_rust("""
mod driver {
use std::ptr;
use std::sync::atomic::{AtomicU32, Ordering};
type KBox<T> = Box<T>;
struct Memory { refcount: AtomicU32, is_vidmem:u8, bar1_gate:AtomicU32 }
struct Entry { next: *mut Entry, memory: Memory, _pages: Option<u32> }
""" + inventory + """
}
pub fn test() {
    let mut live = Inventory::new();
    let mut detached = Inventory::new();
    let make = |pages, refs| Box::new(Entry {
        next: ptr::null_mut(), memory: Memory { refcount: AtomicU32::new(refs), is_vidmem:0, bar1_gate:AtomicU32::new(0) }, _pages: pages,
    });
    let shared = live.insert(make(Some(42), 2));
    let vram = live.insert(make(None, 1));
    assert!(live.detach_pages(vram).is_none());
    let entry = live.detach_pages(shared).unwrap();
    assert_eq!(detached.insert(entry), shared);
    assert!(live.detach_pages(shared).is_none());
    assert!(live.take_reference(vram).is_some());
    assert!(live.head.is_null());
    assert!(detached.take_reference(shared).is_none());
    assert_eq!(detached.take_reference(shared).unwrap()._pages, Some(42));
    assert!(detached.head.is_null());
}
}
fn main() { driver::test(); }
""")
