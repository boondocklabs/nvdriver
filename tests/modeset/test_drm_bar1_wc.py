#!/usr/bin/env python3
"""Validate the native DRM write-combined mapping and NVKMS ownership."""
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "offline"))
from native_fixture import KERNEL, function, run_rust

GEM = (KERNEL / "nvidia-drm/drm_gem_native.rs").read_text()
MEM = (KERNEL / "nvidia-modeset/modeset_memory_native.rs").read_text()


class DrmBar1WriteCombined(unittest.TestCase):
    def test_registration_under_device_access(self):
        mmap = function(GEM, "gem_mmap")
        checks = ["DeviceAccess::enter", "(*memory).bar1_phys != 0", "wc_io_protection(flags)",
                  "map_memory(memory)", "(*vma).vm_ops = &raw const GEM_VM_OPS"]
        positions = [mmap.index(step) for step in checks]
        self.assertEqual(positions, sorted(positions))

    def test_revocation_and_teardown_order(self):
        detach = function(GEM, "detach_device")
        self.assertLess(detach.index("unmap_mapping_range"), detach.index("release_gpu(gem"))
        destroy = function(MEM, "destroy", "    ")
        self.assertLess(destroy.index("self.unmap()"), destroy.index("self.release_gpu("))

    def test_failed_then_racing_registrations_and_single_unmap(self):
        run_rust(r"""
use std::{ffi::c_void, ptr, sync::{Barrier, LazyLock, atomic::{AtomicPtr,AtomicU32,AtomicUsize,Ordering}}};
const EINVAL:i32=-22;
const ENODEV:i32=-19;
struct Cache;
impl Cache {fn apply(&self, _:()) {}}
const ENOMEM:i32=-12;
struct Memory {
    kmap_addr:AtomicPtr<c_void>, is_vidmem:u8, bar1_phys:u64, size:u64,
    pages:*mut (), page_count:u32, cpu_cache:Cache, bar1_gate:AtomicU32,
}
struct Entry {memory:Memory}
static MAPS:AtomicUsize=AtomicUsize::new(0);
static UNMAPS:AtomicUsize=AtomicUsize::new(0);
static BOTH:LazyLock<Barrier>=LazyLock::new(||Barrier::new(2));
fn io_map_wc(base:u64,size:usize)->*mut c_void {
    assert_eq!((base,size),(0x10000,4096));
    let i=MAPS.fetch_add(1,Ordering::SeqCst);
    if i==0 {return ptr::null_mut()}
    BOTH.wait();
    i as *mut c_void
}
mod b {
    pub unsafe fn iounmap(_: *mut std::ffi::c_void) {
        super::UNMAPS.fetch_add(1,super::Ordering::SeqCst);
    }
}
use b as bindings;
fn kernel_page_protection(){}
fn vmap(_: *mut (), _:u32, _:usize, _:())->*mut c_void{unreachable!()}
fn vunmap(_: *mut c_void){unreachable!()}
""" + function(GEM, "pin_bar1") + "\nunsafe " + function(GEM, "map_memory") + "\nimpl Entry {\n" + function(MEM, "unmap", "    ") + r"""
}
fn main(){
    let mut entry=Entry {memory:Memory {
        kmap_addr:AtomicPtr::new(ptr::null_mut()),is_vidmem:1,bar1_phys:0x10000,
        size:4096,pages:ptr::null_mut(),page_count:1,cpu_cache:Cache,bar1_gate:AtomicU32::new(0),
    }};
    let raw = &raw mut entry.memory;
    assert_eq!(unsafe{map_memory(raw)},Err(ENOMEM));
    let address=raw as usize;
    let map=move || unsafe{map_memory(address as *mut Memory).unwrap().0 as usize};
    let thread=std::thread::spawn(map);
    let winner=map();
    assert_eq!(thread.join().unwrap(),winner);
    assert_eq!(map(),winner);
    assert_eq!(MAPS.load(Ordering::SeqCst),3);
    assert_eq!(UNMAPS.load(Ordering::SeqCst),1);
    entry.unmap();
    entry.unmap();
    assert_eq!(UNMAPS.load(Ordering::SeqCst),2);
    assert!(entry.memory.kmap_addr.load(Ordering::Acquire).is_null());
}
""")


if __name__ == "__main__":
    unittest.main()
