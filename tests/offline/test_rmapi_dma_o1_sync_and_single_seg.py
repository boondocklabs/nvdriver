"""Compile the Rust single-segment fast path with instrumented Linux DMA operations."""
import unittest
from native_fixture import KERNEL, function, run_rust

SRC = (KERNEL / "nvidia/rmapi_host_dma.rs").read_text()


class SingleSegment(unittest.TestCase):
    def test_sync_and_bounds(self):
        program = (r"""
#![allow(non_camel_case_types,non_upper_case_globals,unsafe_op_in_unsafe_fn)]
use std::sync::atomic::{AtomicUsize,Ordering};
const PAGE_SIZE:usize=4096;
static CHECKS:AtomicUsize=AtomicUsize::new(0);
mod b {
    #[cfg(CONFIG_DMA_NEED_SYNC)]
    pub const struct_device_flags_DEV_FLAG_DMA_SKIP_SYNC:u32=3;
    pub const struct_device_flags_DEV_FLAG_DMA_COHERENT:u32=1;
    pub const SG_DMA_SWIOTLB:u32=2;
    pub const PAGE_SHIFT:u32=12;
    pub struct device {pub flags:[usize;1]}
}
struct Pci {dev:b::device,untrusted:u32}
impl Pci {fn untrusted(&self)->u32{self.untrusted}}
struct Ref(*mut Pci);
mod rmapi_device_state {
    pub static mut DEVICE:*mut super::Pci=std::ptr::null_mut();
    pub fn pci_device(_:u32)->Option<super::Ref>{Some(super::Ref(unsafe{DEVICE}))}
}
struct Sg {dma_flags:u32}
struct Table {sgl:*mut Sg,nents:u32}
struct Mapping {sg_table:Table,device:*mut b::device,gpu_id:u32,sg_mapped:bool,encoded:[u64;2]}
struct Allocation;
fn page_at(_: *mut Allocation,i:u64)->u64 {assert_eq!(i,0);i}
fn address_needs_sync(_: *mut b::device,a:u64,_:u64)->bool {
    CHECKS.fetch_add(1,Ordering::Relaxed);assert_eq!(a,0x2000);false
}
mod native {
use super::*;
unsafe fn entry(m:*mut Mapping,i:u64)->*mut u64 {
    assert!(i<2); (&raw mut (*m).encoded).cast::<u64>().add(i as usize)
}
""" + "pub " + function(SRC, "span_base") + "\n".join(
            "pub unsafe " + function(SRC, f) for f in ("linear_sg", "encoded_at", "single_sync_check")
        ) + r"""
}
fn main(){
    use native::*;
    assert_eq!(span_base(8192,2,1),Ok(16384));
    for (base,start,n) in [(1,0,1),(0,0,0),(0,u64::MAX,1),(0,1,u64::MAX),
                            (u64::MAX-4095,0,1),(u64::MAX-8191,1,1)] {
        assert_eq!(span_base(base,start,n),Err(0x1e));
    }
    assert_eq!(span_base(u64::MAX-8191,0,1),Ok(u64::MAX-8191));
    let mut pci=Pci{dev:b::device{flags:[10]},untrusted:0};
    let mut sg=Sg{dma_flags:0};
    let mut m=Mapping{device:&raw mut pci.dev,gpu_id:0,sg_mapped:true,
        sg_table:Table{nents:1,sgl:&raw mut sg},encoded:[8193,7000]};
    unsafe {
        rmapi_device_state::DEVICE=&raw mut pci;
        assert_eq!(encoded_at(&mut m,1_000_000),8193+4096*1_000_000u64);
        for flags in [0,2,8,10] {
            for untrusted in [0,1] {
                for bounce in [0,2] {
                    for entries in [1,2] {
                        pci.dev.flags[0]=flags;pci.untrusted=untrusted;(*m.sg_table.sgl).dma_flags=bounce;
                        m.sg_table.nents=entries;
                        let skip_sync = !cfg!(CONFIG_DMA_NEED_SYNC) || flags & 8 != 0;
                        let eligible=flags & 2 != 0 && skip_sync && untrusted==0 && bounce==0 && entries==1;
                        assert_eq!(single_sync_check(&mut m,&mut Allocation),eligible.then_some(false));
                    }
                }
            }
        }
        assert_eq!(CHECKS.load(Ordering::Relaxed), if cfg!(CONFIG_DMA_NEED_SYNC) {1} else {2});
        assert_eq!(encoded_at(&mut m,1),7000);
    }
}
""")
        for features in [(), ("CONFIG_DMA_NEED_SYNC",)]:
            with self.subTest(features=features):
                run_rust(program, cfg=(*features, "CONFIG_ARCH_HAS_SYNC_DMA_FOR_DEVICE", "CONFIG_SWIOTLB"))

    def test_default_dma_width(self):
        state = (KERNEL / "nvidia/rmapi_device_state.rs").read_text()
        methods = "\n".join(function(state, name) for name in (
            "nv_rs_rmapi_gpu_dma_bits", "nv_rs_rmapi_gpu_negotiate_dma",
            "ensure_default_dma", "negotiate_width",
        ))
        run_rust(r"""
use std::{ffi::c_void,ptr,sync::atomic::{AtomicBool,AtomicU32,Ordering::SeqCst}};
static LOCKED:AtomicBool = AtomicBool::new(false);
static LOOKUPS:AtomicU32 = AtomicU32::new(0);
static GETS:AtomicU32 = AtomicU32::new(0);
static REFS:AtomicU32 = AtomicU32::new(0);
static WIDENED:AtomicU32 = AtomicU32::new(0);
static mut NODE:*mut GpuNode = ptr::null_mut();
struct Device { dma_mask:*mut u64 }
struct GpuNode { live:bool, gpu_id:u32, dma_bits:u8, boot0:u32, device:*mut Device, owner:*mut u8 }
struct DeviceLock;
impl DeviceLock {
    fn lock()->Self {
        assert!(!LOCKED.swap(true,SeqCst));
        LOOKUPS.fetch_add(1,SeqCst);
        Self
    }
    fn node(&self,id:u32)->Option<*mut GpuNode> {
        assert!(LOCKED.load(SeqCst));
        // SAFETY: the single-threaded fixture retains NODE through all queries.
        unsafe { ((*NODE).live && (*NODE).gpu_id == id).then_some(NODE) }
    }
}
impl Drop for DeviceLock {
    fn drop(&mut self) { assert!(LOCKED.swap(false,SeqCst)); }
}
fn nv_rs_uvm_dma_bits_for_boot0(_:u32)->u8 {47}
mod gpu_owner_native {
    use super::*;
    pub unsafe fn owner_pci_get(owner:*mut u8)->*mut c_void {
        assert!(LOCKED.load(SeqCst));
        assert_eq!(owner,ptr::dangling_mut());
        GETS.fetch_add(1,SeqCst);
        assert_eq!(REFS.fetch_add(1,SeqCst),0);
        owner.cast()
    }
}
mod pci_adapter_native {
    use super::*;
    pub unsafe fn widen_dma(lease:*mut c_void,bits:u32)->Result<(),i32> {
        assert!(!LOCKED.load(SeqCst));
        assert_eq!(lease,ptr::dangling_mut());
        assert_eq!(REFS.load(SeqCst),1);
        assert_eq!(WIDENED.swap(bits,SeqCst),0);
        Err(-5) // Every attempt must release the lease, even on a PCI error.
    }
    pub unsafe fn lease_put(lease:*mut c_void) {
        assert!(!LOCKED.load(SeqCst));
        assert_eq!(lease,ptr::dangling_mut());
        assert_eq!(REFS.fetch_sub(1,SeqCst),1);
    }
}
""" + methods + r"""
fn check(lookups:u32,bits:u32) {
    assert!(!LOCKED.load(SeqCst));
    assert_eq!(LOOKUPS.swap(0,SeqCst),lookups);
    assert_eq!(WIDENED.swap(0,SeqCst),bits);
    assert_eq!(GETS.swap(0,SeqCst),u32::from(bits!=0));
    assert_eq!(REFS.load(SeqCst),0);
}
fn main() {
    let mut mask = Box::new(u64::from(u32::MAX));
    let mut dev = Device {dma_mask:&raw mut *mask};
    let mut node = Box::new(GpuNode {live:true,gpu_id:2,dma_bits:0,boot0:0,
                            device:&raw mut dev,owner:ptr::dangling_mut()});
    // SAFETY: all calls are synchronous while node, dev and mask are live.
    unsafe { NODE=&raw mut *node };
    for (width,from32) in [(0,47),(32,0),(40,40),(47,47),(64,64)] {
        node.dma_bits=width;
        for ready in [false,true] {
            *mask=if ready {u64::MAX} else {u64::from(u32::MAX)};
            let expected=if ready {0} else {from32};
            nv_rs_rmapi_gpu_negotiate_dma(2,nv_rs_rmapi_gpu_dma_bits(2));
            check(2,expected);
            ensure_default_dma(2);
            check(1,expected);
        }
    }
    *mask=u64::from(u32::MAX);
    node.dma_bits=40;
    nv_rs_rmapi_gpu_negotiate_dma(2,64);
    check(1,40);
    ensure_default_dma(1);
    check(1,0);
    node.live=false;
    ensure_default_dma(2);
    check(1,0);
}
""", cfg=("nv_rs_unified",))
