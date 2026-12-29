"""Replay BAR1 border changes through the Rust exporter with mock importers."""
import unittest

from native_fixture import KERNEL, run_rust


MOCKS = r"""
#![allow(non_camel_case_types, non_upper_case_globals, dead_code)]
use std::{ptr, sync::{Mutex, atomic::{AtomicUsize, Ordering::SeqCst}}};
const BASE: u64 = 1 << 32;
const MIB: u64 = 1 << 20;
const BORDER: u64 = 64 * MIB;
static UNPINS: AtomicUsize = AtomicUsize::new(0);
static UNPLACED: AtomicUsize = AtomicUsize::new(0);
static FLUSHES: AtomicUsize = AtomicUsize::new(0);
static RM: Mutex<()> = Mutex::new(());
static REVOKING: Mutex<()> = Mutex::new(());
struct Lock(Mutex<Registry>);
impl Lock {
    fn lock(&self) -> std::sync::MutexGuard<'_, Registry> { self.0.try_lock().unwrap() }
}
static REGISTRY: Lock = Lock(Mutex::new(Registry {
    removing: ptr::null_mut(), live: ptr::null_mut(), revoked: ptr::null_mut(),
    deferred: ptr::null_mut(),
}));
struct Removal { device: *mut b::pci_dev, next: *mut Removal }
struct Extent { physical: u64, size: u64 }
type Table<T> = Vec<T>;
struct MemoryPin { dynamic: bool }
struct Placement { cookie: u64, extents: Vec<Extent> }
impl Drop for Placement {
    fn drop(&mut self) {
        assert!(RM.try_lock().is_err());
        UNPLACED.fetch_add(1, SeqCst);
    }
}
struct Export {
    gem: Option<()>,
    next: *mut Export, device: *mut b::pci_dev, gpu: u32, dmabuf: *mut b::dma_buf,
    revoked: bool, power: Option<Box<u8>>, maps: usize, vmas: usize,
    deferred: bool, placement: Option<Placement>, extents: Vec<Extent>, pins: Vec<MemoryPin>,
}
fn place(entry: &Export) -> Result<Placement, i32> {
    assert!(RM.try_lock().is_err());
    let offset = entry.extents[0].physical;
    let dynamic = offset >= BORDER && FLUSHES.load(SeqCst) != 0;
    let physical = BASE + if dynamic { 128 * MIB } else { offset };
    Ok(Placement { cookie: if dynamic {7} else {0}, extents: vec![Extent {physical, size: MIB}] })
}
fn flush_unpins() {
    assert!(RM.try_lock().is_ok());
    FLUSHES.fetch_add(1, SeqCst);
}
mod abi {
    pub fn needs_dynamic(p: &super::MemoryPin) -> bool { p.dynamic }
}
mod rmapi_ioctl_native {
    pub mod rmapi_globals {
        pub fn with_node_lock<T>(f: impl FnOnce() -> T) -> T {
            assert!(crate::REGISTRY.0.try_lock().is_ok());
            let _rm = crate::RM.try_lock().unwrap();
            f()
        }
    }
}
mod rmapi_node {
    use super::*;
    pub unsafe fn uvm_unpin_video(_: &MemoryPin) {
        assert!(RM.try_lock().is_err());
        UNPINS.fetch_add(1, SeqCst);
    }
}
mod pci_adapter_native {
    pub enum GpuBar { Video }
    impl GpuBar {
        pub unsafe fn resource_index(self, _: *mut super::b::pci_dev) -> usize { 0 }
    }
}
mod b {
    use super::*;
    pub struct pci_dev { pub resource: [Bar; 1] }
    pub struct Bar { pub start: u64 }
    pub struct dma_buf { pub file: *mut File, pub resv: *mut Resv, pub owner: *mut Export }
    pub struct File { pub f_mapping: *mut usize, pub refs: usize }
    pub struct Resv { pub lock: bool, pub invalidated: bool }
    pub const dma_resv_usage_DMA_RESV_USAGE_BOOKKEEP: u32 = 1;
    pub unsafe fn get_file_active(p: *mut *mut File) -> *mut File {
        unsafe { (**p).refs += 1; *p }
    }
    pub unsafe fn unmap_mapping_range(p: *mut usize, _: u64, _: u64, _: i32) {
        unsafe { *p += 1 }
    }
    pub unsafe fn ww_mutex_lock(p: *mut bool, _: *mut ()) { unsafe { *p = true } }
    pub unsafe fn ww_mutex_unlock(p: *mut bool) { unsafe { *p = false } }
    pub unsafe fn dma_buf_invalidate_mappings(d: *mut dma_buf) {
        unsafe {
            let resv = &mut *(*d).resv;
            assert!(resv.lock && !resv.invalidated);
            assert_eq!(*(*(*d).file).f_mapping, 1);
            resv.invalidated = true;
            with_mapping((*d).owner, |e| {
                assert!(e.revoked && e.power.is_none());
                e.maps = 0;
            });
        }
    }
    pub unsafe fn dma_resv_wait_timeout(p: *mut Resv, _: u32, _: bool, _: usize) {
        unsafe { assert!(!(*p).lock && (*p).invalidated) }
    }
    pub unsafe fn dma_buf_put(d: *mut dma_buf) {
        unsafe {
            assert!((*(*d).owner).pins.is_empty());
            (*(*d).file).refs -= 1;
        }
    }
    pub unsafe fn msleep(_: i32) { panic!("importer should have drained") }
}
"""

EXERCISE = r"""
fn owned<T>(v: T) -> *mut T { Box::into_raw(Box::new(v)) }
fn export(device: *mut b::pci_dev, offset: u64, deferred: bool, pinned: bool) -> *mut Export {
    let mut registry = REGISTRY.lock();
    let dmabuf = owned(b::dma_buf {
        file: owned(b::File { f_mapping: owned(0), refs: 1 }),
        resv: owned(b::Resv {lock: false, invalidated: false}), owner: ptr::null_mut(),
    });
    let physical = if deferred {offset} else {BASE + offset};
    let entry = owned(Export {
        gem: None, next: registry.live, device, dmabuf, gpu: 3, revoked: false, power: Some(Box::new(0)),
        maps: 0, vmas: 0, deferred, placement: None, extents: vec![Extent {physical, size: MIB}],
        pins: if pinned {vec![MemoryPin {dynamic: false}]} else {vec![]},
    });
    unsafe { (*dmabuf).owner = entry };
    registry.live = entry;
    entry
}
fn map(entry: *mut Export, cpu: bool) {
    unsafe {
        with_mapping(entry, |e| {
            e.ensure_placed().unwrap();
            if cpu { e.vmas += 1; } else { e.maps += 1; }
        });
    }
}
fn expect(raw: *mut Export, revoked: bool) {
    unsafe {
        let e = &*raw;
        let file = &*(*e.dmabuf).file;
        assert_eq!(file.refs, 1);
        assert_eq!(*file.f_mapping, usize::from(revoked));
        assert_eq!(e.revoked, revoked);
        if revoked {
            assert!(e.pins.is_empty() && e.maps == 0 && e.placement.is_none());
        }
    }
}
fn main() {
    let gpu = owned(b::pci_dev { resource: [b::Bar {start: BASE}] });
    let other = owned(b::pci_dev { resource: [b::Bar {start: BASE}] });
    let raw_low = export(gpu, 10*MIB, false, false);
    let raw_high = export(gpu, 100*MIB, false, false);
    let pin_low = export(gpu, BORDER-MIB, false, true);
    let pin_edge = export(gpu, BORDER-4096, false, true);
    let pin_high = export(gpu, 100*MIB, false, true);
    let held_low = export(gpu, 10*MIB, true, true);
    let held_high = export(gpu, 100*MIB, true, true);
    let cpu_high = export(gpu, 100*MIB, true, true);
    let idle_high = export(gpu, 100*MIB, true, true);
    let foreign = export(other, 100*MIB, false, true);
    let split = export(gpu, 0, false, true);
    unsafe { (*split).extents.push(Extent {physical: BASE+BORDER, size: MIB}) };
    for e in [pin_low, pin_high, held_low, held_high] { map(e, false); }
    map(cpu_high, true);
    revoke_above(gpu, BORDER);
    for e in [raw_low, pin_low, held_low, idle_high, foreign] { expect(e, false); }
    for e in [raw_high, pin_edge, pin_high, held_high, cpu_high, split] { expect(e, true); }
    assert_eq!(UNPINS.load(SeqCst), 5);
    assert_eq!(UNPLACED.load(SeqCst), 2);
    unsafe { with_mapping(cpu_high, |e| e.vmas -= 1) };
    assert_eq!(UNPLACED.load(SeqCst), 2);

    let dynamic = export(gpu, 100*MIB, true, true);
    unsafe { (&mut (*dynamic).pins)[0].dynamic = true };
    map(dynamic, false);
    map(idle_high, false);
    unsafe { assert_eq!((*idle_high).placement.as_ref().unwrap().cookie, 7); }
    revoke_above(gpu, BORDER);
    expect(idle_high, false);
    expect(dynamic, false);
    revoke_dynamic(gpu);
    assert_eq!(UNPINS.load(SeqCst), 5);
    rmapi_ioctl_native::rmapi_globals::with_node_lock(|| unsafe { drop_revoked_pins(3) });
    for e in [idle_high, dynamic] { expect(e, true); }
    for e in [pin_low, held_low, foreign] { expect(e, false); }
    assert_eq!(UNPINS.load(SeqCst), 7);
    assert_eq!(UNPLACED.load(SeqCst), 4);

    unsafe { (*gpu).resource[0].start = BASE + 1; }
    revoke_above(gpu, u64::MAX);
    expect(raw_low, false);
    let below = export(gpu, 0, false, false);
    revoke_above(gpu, u64::MAX);
    expect(below, true);
    unsafe { (*gpu).resource[0].start = 0; }
    revoke_above(gpu, u64::MAX);
    expect(raw_low, true);
}
"""


class DmabufBar1BorderTest(unittest.TestCase):
    def test_a_lower_border_revokes_what_lies_above_it(self):
        src = (KERNEL / "nvidia/dmabuf_vram_native.rs").read_text()
        methods = src[src.index("impl Export {"):src.index("    fn complete(")] + "}\n"
        registry = src[src.index("struct Registry {"):src.index("kernel::sync::global_lock!")]
        pins = src[src.index("unsafe fn unlink("):src.index('unsafe extern "C" fn unpin_work(')]
        mapping = src[src.index("unsafe fn with_mapping<"):src.index('unsafe extern "C" fn map(')]
        revoke = src[src.index("enum Scope {"):src.index("#[no_mangle]", src.index("enum Scope {"))]
        run_rust(MOCKS + methods + registry + pins + mapping + revoke + EXERCISE,
                 cfg=("nv_rs_unified",))


if __name__ == "__main__":
    unittest.main()
