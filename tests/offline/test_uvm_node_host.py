"""Exercise native UVM node adapters against scripted kernel operations.

The fault worker, interval callbacks, procfs and VMA lifetime also have
dedicated Rust fixtures in test_uvm_{fault_worker,hmm_*,procfs_*,vma}.
"""
import unittest

from native_fixture import KERNEL, function, run_rust_case

NATIVE = KERNEL / "nvidia"


class UvmNodeHostTests(unittest.TestCase):
    def test_fault_handoff_owns_both_locks(self):
        device = (NATIVE / "uvm_device_native.rs").read_text()
        locks = (KERNEL.parent / "tests/kernel-module-gate/uvm_ioctl_locks.rs").read_text()
        start = device.index("fn with_node_locked<")
        run_rust_case("#![allow(dead_code)]\n" + locks + function(device, "with_node") +
                      device[start:device.index("\n}", start) + 2] + r'''
fn main() {
    for misses in [0, 3, 100] {
        state(|s| *s = State { misses, interrupt_rm: true, ..State::default() });
        let answer = with_node_locked(|| {
            state(|s| assert!(s.rm && s.uvm));
            Err::<(), i32>(-5)
        });
        assert_eq!(answer, Err(-5));
        released();
        state(|s| assert_eq!(s.rm_attempts, (misses + 1).min(9)));
    }
}
''', "uvm_node_handoff")

    def test_default_width_checked_only_on_first_page_map(self):
        memory = (NATIVE / "uvm_memory_native.rs").read_text()
        dma = (NATIVE / "uvm_dma_native.rs").read_text()
        run_rust_case(r"""
#![allow(non_camel_case_types, unused_unsafe, dead_code)]
use core::{ffi::c_void, ptr, cell::Cell};
const PAGE_SIZE: usize = 4096;
const BIDIRECTIONAL: u32 = 0;
thread_local! {
    static CHECKS: Cell<u32> = const { Cell::new(0) };
    static DEVICE: Cell<bool> = const { Cell::new(false) };
    static MAPPED: Cell<u64> = const { Cell::new(0) };
}
mod rmapi_ioctl_native {
    pub mod rmapi_device_state {
        use super::super::*;
        pub fn nv_rs_rmapi_gpu_device_get(gpu:u32) -> *mut c_void {
            if gpu != 7 { return ptr::null_mut(); }
            DEVICE.set(true);
            ptr::dangling_mut()
        }
        pub fn ensure_default_dma(gpu:u32) {
            assert!(DEVICE.get());
            assert_eq!(gpu, 7);
            CHECKS.set(CHECKS.get() + 1);
        }
    }
}
struct LedgerGuard;
impl LedgerGuard { fn lock() -> Self { Self } }
struct Mapping { page:*mut c_void, dev:*mut c_void, dma:u64 }
mod bindings {
    pub type dma_addr_t = u64;
    pub fn dma_map_page_attrs(_: *mut (), _: *mut (), _:usize, _:usize, _:u32, _:u32) -> u64 {
        assert_eq!(super::CHECKS.get(), 1);
        0x7000
    }
}
fn nv_rs_uvm_dma_find(_: *mut c_void, gpu:u32, out:&mut u64) -> bool {
    *out = MAPPED.get();
    gpu == 7 && *out != 0
}
fn nv_rs_uvm_dma_insert(_: *mut c_void, _: *mut c_void, _:u32, _: *mut c_void,
                        dma:u64, _: &mut u64) -> i32 { MAPPED.set(dma); 0 }
fn nv_rs_uvm_cpu_to_phys(_: *mut c_void) -> u64 { 0x1000 }
fn nv_rs_uvm_dma_page_get(cpu:*mut c_void) -> *mut c_void { cpu }
fn nv_rs_uvm_dma_page_put(_: *mut c_void) {}
fn nv_rs_uvm_dev_put(_: *mut c_void) {}
""" + function(memory, "get_device") + function(memory, "nv_rs_uvm_dev_get") +
                      "unsafe " + function(dma, "nv_rs_uvm_cpu_to_dma") + r"""
fn main() {
    let cpu = ptr::dangling_mut();
    unsafe {
        assert_eq!(nv_rs_uvm_cpu_to_dma(2, cpu), 0x1000);
        assert_eq!(CHECKS.get(), 0);
        for _ in 0..20 {
            assert_eq!(nv_rs_uvm_cpu_to_dma(7, cpu), 0x7000);
        }
        assert_eq!(CHECKS.get(), 1);
    }
}
""", "uvm_first_page_dma", cfg=("nv_rs_unified",))

    def test_pt_pages_dma_and_fault_ring(self):
        memory = (NATIVE / "uvm_memory_native.rs").read_text()
        stride = next(line for line in memory.splitlines() if line.startswith("const RING_ENTRY_BYTES"))
        run_rust_case(stride + function(memory, "ring_layout") +
                      "unsafe " + function(memory, "store_page_batch") + r'''
use std::{ffi::c_void, ptr, sync::atomic::{AtomicU32, Ordering::SeqCst}};
const PAGE_SIZE: usize = 4096;
const TO_DEVICE: u32 = 1;
static SYNCS: AtomicU32 = AtomicU32::new(0);
mod bindings {
    use super::*;
    pub const EINVAL: u32 = 22;
    pub unsafe fn smp_wmb() {}
    pub unsafe fn __dma_sync_single_for_cpu(_: *mut (), dma:u64, size:usize, dir:u32) {
        assert_eq!((dma, size, dir), (0x3008, 24, TO_DEVICE));
        assert_eq!(SYNCS.fetch_add(1, SeqCst), 0);
    }
    pub unsafe fn __dma_sync_single_for_device(_: *mut (), dma:u64, size:usize, dir:u32) {
        assert_eq!((dma, size, dir), (0x3008, 24, TO_DEVICE));
        assert_eq!(SYNCS.fetch_add(1, SeqCst), 1);
    }
}
fn main() {
    assert_eq!(ring_layout(0), Err(-22));
    assert_eq!(ring_layout(0x4000), Err(-22));
    assert_eq!(ring_layout(257), Ok((3 * PAGE_SIZE, 2)));
    assert_eq!(ring_layout(512), Ok((4 * PAGE_SIZE, 2)));
    let mut words = [0u64; PAGE_SIZE / 8];
    let cpu = words.as_mut_ptr().cast();
    let dev = ptr::dangling_mut();
    unsafe {
        store_page_batch(dev, cpu, 0x3000, false, 8, 3, |i| 100 + i as u64);
        assert_eq!(&words[..5], &[0, 100, 101, 102, 0]);
        for (addr, len) in [(1,1), (0,0), (4088,2), (4096,1), (8,usize::MAX)] {
            store_page_batch(dev, cpu, 0x3000, false, addr, len, |_| panic!());
        }
        store_page_batch(dev, cpu, 0x3000, true, 4088, 1, |_| 42);
        assert_eq!(words[511], 42);
    }
    assert_eq!(SYNCS.load(SeqCst), 2);
}
''', "uvm_node_dma")

    def test_detach_mm_and_ioctl_copyout(self):
        device = (NATIVE / "uvm_device_native.rs").read_text()
        run_rust_case("impl FileState {" + function(device, "detach_mm", "    ") + "}\nunsafe " +
                      function(device, "finish_ioctl") + r'''
use std::{ffi::{c_long, c_void}, ptr, sync::Arc as ARef};
struct Mm;
struct FileState { mm: Option<ARef<Mm>>, intervals_ready: bool }
mod bindings {
    use super::*;
    pub const EFAULT: i32 = 14;
    pub unsafe fn copy_to_user(dest:*mut c_void, src:*const c_void, len:usize) -> usize {
        assert!(!src.is_null());
        if dest.is_null() { return len }
        unsafe { ptr::copy_nonoverlapping(src.cast::<u8>(), dest.cast::<u8>(), len) };
        0
    }
}
fn main() {
    let mm = ARef::new(Mm);
    let mut file = FileState { mm: Some(mm.clone()), intervals_ready: true };
    let retired = file.detach_mm().unwrap();
    assert!(!file.intervals_ready && file.detach_mm().is_none());
    assert!(ARef::ptr_eq(&mm, &retired));
    let mut from = 123u64;
    let mut to = 0u64;
    let data = (&raw mut from).cast();
    let user = (&raw mut to).cast();
    unsafe {
        assert_eq!(finish_ioctl(-5, user, ptr::null_mut(), 8), -5);
        assert_eq!(finish_ioctl(0, user, ptr::null_mut(), 0), 0);
        assert_eq!(finish_ioctl(0, ptr::null_mut(), data, 8), -14);
        assert_eq!(to, 0);
        assert_eq!(finish_ioctl(0, user, data, 8), 0);
        assert_eq!(to, from);
    }
}
''', "uvm_node_ioctl")

    def test_mmap_partial_insert_preserves_page_ownership(self):
        pages = (NATIVE / "uvm_page_native.rs").read_text()
        program = "unsafe " + function(pages, "nv_rs_uvm_alloc_insert_pages") + r'''
use std::{ffi::c_void, ptr, sync::atomic::{AtomicUsize, Ordering::SeqCst}};
const PAGE_SIZE: usize = 4096;
static FREE: AtomicUsize = AtomicUsize::new(0);
static LIMIT: AtomicUsize = AtomicUsize::new(0);
static mut PAGES: [u64; 64] = [0; 64];
fn protection(_: *mut bindings::vm_area_struct) {}
mod page_layout {
    pub fn direct_address(page: *mut u64) -> *mut std::ffi::c_void { page.cast() }
}
#[allow(non_camel_case_types,non_upper_case_globals,dead_code)]
mod bindings {
    use super::*;
    #[derive(Default)] pub struct vm_area_struct { pub __bindgen_anon_1: Inner }
    #[derive(Default)] pub struct Inner { pub __bindgen_anon_1: Range }
    #[derive(Default)] pub struct Range { pub vm_start: usize, pub vm_end: usize }
    pub const EINVAL:u32=22;
    pub const ENOMEM:u32=12;
    pub const EAGAIN:u32=11;
    pub const GFP_KERNEL_ACCOUNT:u32=1;
    pub const __GFP_ZERO:u32=2;
    pub const __GFP_NOWARN:u32=4;
    pub const ___GFP_DIRECT_RECLAIM_BIT:u32=0;
    pub unsafe fn alloc_pages(_:u32, order:u32) -> *mut u64 {
        assert_eq!(order, 0);
        let i = FREE.fetch_add(1, SeqCst);
        if i >= LIMIT.load(SeqCst) { return ptr::null_mut(); }
        unsafe { (&raw mut PAGES).cast::<u64>().add(i) }
    }
    pub unsafe fn split_page(_: *mut u64, _:u32) { panic!() }
    pub unsafe fn vm_insert_page(_: *mut vm_area_struct, addr:usize, _: *mut u64) -> i32 {
        if addr == PAGE_SIZE { -11 } else { 0 }
    }
    pub unsafe fn vm_insert_pages(_: *mut vm_area_struct, _:usize, _: *mut *mut u64, left:&mut usize) -> i32 {
        *left -= 1;
        0
    }
}
fn main() {
    let mut vma = bindings::vm_area_struct::default();
    let raw = (&raw mut vma).cast();
    for (count, limit, error, owned) in [(0, 4, -22, 0), (65, 4, -22, 0),
                                        (4, 2, -12, 2), (4, 4, -11, 4), (1, 1, 0, 1)] {
        FREE.store(0, SeqCst);
        LIMIT.store(limit, SeqCst);
        let mut out = [ptr::null_mut(); 4];
        assert_eq!(unsafe { nv_rs_uvm_alloc_insert_pages(raw, 0, out.as_mut_ptr(), count) }, error);
        for (i, p) in out.iter().enumerate() { assert_eq!(p.is_null(), i >= owned); }
    }
}
'''
        for cfg in [(), ("nv_rs_vm_insert_pages",)]:
            with self.subTest(cfg=cfg):
                run_rust_case(program, "uvm_node_insert", cfg=cfg)


if __name__ == "__main__":
    unittest.main()
