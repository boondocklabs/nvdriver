# SPDX-License-Identifier: MIT
import unittest

from native_fixture import KERNEL, function, run_rust


class BridgeMemorySlotsTest(unittest.TestCase):
    def test_void_free_releases_all_bridge_slots(self):
        src = (KERNEL / "uvm_bridge/uvm_memory.rs").read_text()
        free = function(src, "nvUvmInterfaceMemoryFree", "    ")
        run_rust("""
use std::sync::Mutex;
struct Allocation { space:u64, address:u64 }
struct Slots(Mutex<Vec<Option<Allocation>>>);
impl Slots {
    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<Option<Allocation>>> { self.0.lock().unwrap() }
}
static ALLOCATIONS: Slots = Slots(Mutex::new(Vec::new()));
type UvmGpuPointer = u64;
#[allow(non_camel_case_types)]
type uvmGpuAddressSpaceHandle = u64;
fn handle(space:u64) -> u64 { space }
unsafe fn nv_rs_uvm_iface_memory_free(_:u64, _:u64) { assert!(ALLOCATIONS.0.try_lock().is_ok()); }
""" + function(src, "remove") + free + """
fn main() {
    for space in 1..=2 {
        for address in 0..256 { ALLOCATIONS.lock().push(Some(Allocation { space, address })); }
    }
    for address in 0..256 {
        nvUvmInterfaceMemoryFree(1,address);
        nvUvmInterfaceMemoryFree(1,address);
    }
    assert_eq!(ALLOCATIONS.lock().iter().flatten().count(), 256);
    for address in 0..256 { nvUvmInterfaceMemoryFree(2,address); }
    assert!(ALLOCATIONS.lock().iter().all(Option::is_none));
}
""")

    def test_channel_pages_are_freed_only_after_confirmed_teardown(self):
        src = (KERNEL / "uvm_bridge/uvm_channel.rs").read_text()
        destroy = function(src, "nvUvmInterfaceChannelDestroy", "    ")
        run_rust("""
use std::sync::{Mutex, atomic::{AtomicU32, Ordering::Relaxed}};
struct Channel { id:u64 }
static DROPS: AtomicU32 = AtomicU32::new(0);
static RETAINED: AtomicU32 = AtomicU32::new(0);
impl Drop for Channel { fn drop(&mut self) { DROPS.fetch_add(1, Relaxed); } }
impl Channel { fn handoff(self) { RETAINED.fetch_add(1, Relaxed); std::mem::forget(self); } }
struct Slots(Mutex<[Option<Channel>;2]>);
impl Slots {
    fn lock(&self) -> std::sync::MutexGuard<'_,[Option<Channel>;2]> { self.0.lock().unwrap() }
}
static CHANNELS: Slots = Slots(Mutex::new([Some(Channel{id:1}),Some(Channel{id:2})]));
const NV_OK:u32=0;
#[allow(non_camel_case_types)]
type uvmGpuChannelHandle = u64;
fn handle(id:u64) -> u64 { id }
macro_rules! trace_abi { ($($t:tt)*) => {} }
unsafe fn nv_rs_uvm_iface_channel_destroy(id:u64) -> u32 { if id==1 { 1 } else { NV_OK } }
""" + destroy + """
fn main() {
    nvUvmInterfaceChannelDestroy(1);
    nvUvmInterfaceChannelDestroy(1);
    assert_eq!(RETAINED.load(Relaxed),1);
    assert_eq!(DROPS.load(Relaxed),0);
    nvUvmInterfaceChannelDestroy(2);
    assert_eq!(DROPS.load(Relaxed),1);
}
""")
