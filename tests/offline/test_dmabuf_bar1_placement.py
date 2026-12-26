"""Host replay of the Rust DMA-BUF placement lifetime and VMA callbacks."""
import unittest

from native_fixture import KERNEL, run_rust


class HybridPlacement(unittest.TestCase):
    def test_dma_and_cpu_holds(self):
        source = (KERNEL / "nvidia/dmabuf_vram_native.rs").read_text()
        methods = source[source.index("impl Export {"):source.index("    fn complete(")]
        mapping = source[source.index("unsafe fn with_mapping<"):source.index('unsafe extern "C" fn map(')]
        callbacks = source[source.index('unsafe extern "C" fn vma_open('):source.index("struct VmaOps(")]
        run_rust(r"""
use std::sync::{Mutex,atomic::{AtomicUsize, Ordering::SeqCst}};
static REGISTRY: Mutex<()> = Mutex::new(());
static RM: Mutex<()> = Mutex::new(());
static CALLS: AtomicUsize = AtomicUsize::new(0);
static DROPS: AtomicUsize = AtomicUsize::new(0);
mod rmapi_ioctl_native {
    pub mod rmapi_globals {
        pub fn with_node_lock<T>(f: impl FnOnce() -> T) -> T {
            assert!(crate::REGISTRY.try_lock().is_ok());
            let _rm = crate::RM.lock().unwrap();
            f()
        }
    }
}
mod b {
    #[allow(non_camel_case_types)]
    pub struct vm_area_struct { pub vm_private_data: *mut std::ffi::c_void }
}
type Extent = u64;
struct Placement { extents: Vec<Extent> }
struct Export {
    placement: Option<Placement>, deferred: bool,
    maps: usize, vmas: usize, extents: Vec<Extent>,
}
fn place(_: &Export) -> Result<Placement, i32> {
    assert!(RM.try_lock().is_err());
    CALLS.fetch_add(1, SeqCst);
    Ok(Placement {extents: vec![0x12340000]})
}
impl Drop for Placement {
    fn drop(&mut self) {
        assert!(RM.try_lock().is_err());
        DROPS.fetch_add(1, SeqCst);
    }
}
""" + methods + "}\n" + mapping + callbacks + r"""
fn main() {
    let mut e = Export {
        placement: None, deferred: true, maps: 0, vmas: 0, extents: vec![0x1000],
    };
    let raw = &raw mut e;
    let mut vma = b::vm_area_struct { vm_private_data: raw.cast() };
    unsafe {
        assert!(e.mapped_extents().is_empty());
        // A failed scatterlist allocation cannot leak the newly mapped window.
        with_mapping(raw, |e| e.ensure_placed()).unwrap();
        assert_eq!(DROPS.load(SeqCst), 1);
        for _ in 0..2 {
            with_mapping(raw, |e| {
                e.ensure_placed().unwrap();
                e.maps += 1;
                assert_eq!(e.mapped_extents(), &[0x12340000]);
            });
        }
        with_mapping(raw, |e| { e.ensure_placed().unwrap(); e.vmas += 1; });
        vma_open(&mut vma);
        assert_eq!(CALLS.load(SeqCst), 2);
        with_mapping(raw, |e| e.maps -= 1);
        vma_close(&mut vma);
        with_mapping(raw, |e| e.maps -= 1);
        assert_eq!(DROPS.load(SeqCst), 1);
        vma_close(&mut vma);
        assert_eq!(DROPS.load(SeqCst), 2);
        assert!(e.mapped_extents().is_empty());
        // Simulate removal after CPU PTE invalidation and before VMA close.
        with_mapping(raw, |e| { e.ensure_placed().unwrap(); e.vmas += 1; });
        with_mapping(raw, |e| drop(e.placement.take()));
        vma_close(&mut vma);
        assert_eq!(DROPS.load(SeqCst), 3);
        e.deferred = false;
        with_mapping(raw, |e| {
            e.ensure_placed().unwrap();
            assert_eq!(e.mapped_extents(), &[0x1000]);
        });
        assert_eq!(CALLS.load(SeqCst), 3);
    }
}
""", cfg=("nv_rs_unified",))
