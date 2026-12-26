# SPDX-License-Identifier: MIT
import unittest

from native_fixture import KERNEL, function, run_rust_case


class BridgeMemorySlotsTest(unittest.TestCase):
    def test_void_free_releases_all_bridge_slots(self):
        src = (KERNEL / "uvm_bridge/uvm_memory.rs").read_text()
        free = function(src, "nvUvmInterfaceMemoryFree", "    ")
        run_rust_case("""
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
""", f"uvm_bridge_memory_slots:{self._testMethodName}")

    def test_channel_pages_are_freed_only_after_confirmed_teardown(self):
        src = (KERNEL / "uvm_bridge/uvm_channel.rs").read_text()
        destroy = function(src, "nvUvmInterfaceChannelDestroy", "    ")
        run_rust_case("""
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
""", f"uvm_bridge_memory_slots:{self._testMethodName}")

    def test_access_bits_uses_the_driver_and_preserves_a_failed_free(self):
        source = (KERNEL / "uvm_bridge/uvm_mapping.rs").read_text()
        functions = "\n".join(function(source, "nvUvmInterfaceAccessBits" + name, "    ")
                              for name in ("BufAlloc", "BufFree", "Dump"))
        run_rust_case("""
#![allow(non_snake_case, non_camel_case_types)]
use std::ptr;
type NV_STATUS = u32;
type uvmGpuDeviceHandle = *mut u8;
const NV_OK: u32 = 0;
const NV_ERR_INVALID_ARGUMENT: u32 = 31;
const NV_RS_UVM_ACCESS_BITS_DUMP_MODE_CURRENT: u32 = 2;
struct UVM_ACCESS_BITS_DUMP_MODE(u32);
struct UvmGpuAccessBitsBufferAlloc {
    accessBitsBufferHandle: u32,
    bDirtyBits: u8,
    granularity: u32,
    enabledMask: [u64; 64],
    currentBits: [u64; 64],
}
fn handle(device: uvmGpuDeviceHandle) -> u64 { device.addr() as u64 }

unsafe fn nv_rs_uvm_iface_access_bits_buf_alloc(
    d: u64, buffer: *mut u64, dirty: *mut u8, gran: *mut u32, enabled: *mut u64,
) -> u32 {
    assert!(d == 1 || d == 2);
    if d == 2 { return 99; }
    unsafe {
        *buffer = u32::MAX.into();
        *dirty = 1;
        *gran = 7;
        *enabled.add(63) = 0xabc;
    }
    NV_OK
}
unsafe fn nv_rs_uvm_iface_access_bits_buf_dump(
    d: u64, h: u64, mode: u32, out: *mut u64, count: *mut u32,
) -> u32 {
    assert_eq!((d, h), (1, u64::from(u32::MAX)));
    assert!(mode <= 2 && count.is_null());
    unsafe { *out.add(63) = u64::from(mode) + 1; }
    NV_OK
}
unsafe fn nv_rs_uvm_iface_access_bits_buf_free(d: u64, h: u64) -> u32 {
    assert_eq!(h, u64::from(u32::MAX));
    if d == 1 { NV_OK } else { 91 }
}
""" + functions + """
fn main() {
    let dev = ptr::without_provenance_mut(1);
    let fail = ptr::without_provenance_mut(2);
    let mut info = UvmGpuAccessBitsBufferAlloc {
        accessBitsBufferHandle: 17, bDirtyBits: 0, granularity: 0,
        enabledMask: [0; 64], currentBits: [9; 64],
    };
    assert_eq!(nvUvmInterfaceAccessBitsBufAlloc(ptr::null_mut(), &mut info), 31);
    assert_eq!(nvUvmInterfaceAccessBitsBufAlloc(dev, ptr::null_mut()), 31);
    assert_eq!(nvUvmInterfaceAccessBitsBufAlloc(fail, &mut info), 99);
    assert_eq!((info.accessBitsBufferHandle, info.currentBits[63]), (0, 9));
    assert_eq!(nvUvmInterfaceAccessBitsBufAlloc(dev, &mut info), NV_OK);
    assert_eq!((info.accessBitsBufferHandle, info.bDirtyBits, info.granularity), (u32::MAX, 1, 7));
    assert_eq!(info.enabledMask[63], 0xabc);
    assert_eq!(info.currentBits, [0; 64]);
    for mode in 0..=2 {
        assert_eq!(nvUvmInterfaceAccessBitsDump(dev, &mut info, UVM_ACCESS_BITS_DUMP_MODE(mode)), NV_OK);
        assert_eq!(info.currentBits[63], u64::from(mode) + 1);
    }
    assert_eq!(nvUvmInterfaceAccessBitsDump(dev, &mut info, UVM_ACCESS_BITS_DUMP_MODE(3)), 31);
    assert_eq!(nvUvmInterfaceAccessBitsBufFree(fail, &mut info), 91);
    assert_eq!(info.accessBitsBufferHandle, u32::MAX);
    assert_eq!(nvUvmInterfaceAccessBitsBufFree(dev, &mut info), NV_OK);
    assert_eq!(info.accessBitsBufferHandle, 0);
}
""", f"uvm_bridge_memory_slots:{self._testMethodName}")
