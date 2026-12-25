"""Exercise the native AMD-Vi guard policy and DMA walk with mock Linux segments."""
import unittest
from native_fixture import KERNEL, function, run_rust

SRC = (KERNEL / "nvidia/rmapi_host_dma.rs").read_text()


class Guard(unittest.TestCase):
    def test_coverage_and_charge(self):
        run_rust("\n".join(function(SRC, name) for name in (
            "amd_coverage", "guard_benefits", "guard_charges"
        )) + """
fn main() {
    for offset in 0..128u64 {
        for base in 0..128u64 {
            for pages in [1, 2, 3, 127, 128, 129, 255, 256, 512] {
                let (mut small, mut large, mut at) = (0, 0, 0);
                while at < pages {
                    let aligned = |n| (offset + at) % n == 0 && (base + at) % n == 0 && at + n <= pages;
                    if aligned(128) { large += 128; at += 128; }
                    else if aligned(2) { small += 2; at += 2; }
                    else { at += 1; }
                }
                assert_eq!(amd_coverage(offset*4096, base*4096, pages*4096),
                           (small*4096, large*4096));
            }
        }
    }
    let mb = 1 << 20;
    assert!(guard_benefits(32*mb, 4*mb, 0, 16*mb));
    assert!(guard_benefits(512*mb, 32*mb, 31*mb, 0));
    assert!(!guard_benefits(32*mb - 4096, 8*mb, 0, 0));
    assert!(!guard_benefits(32*mb, 4*mb - 1, 0, 0));
    assert!(!guard_benefits(32*mb, 4*mb, 4*mb, 0));
    assert!(!guard_benefits(32*mb, 4*mb, 0, 16*mb + 1));
    for (entries, peak, keep) in [(1,4,2), (127,4,2), (128,5,3), (129,6,3), (255,7,4)] {
        assert_eq!(guard_charges(entries, 128), (peak, keep));
    }
}
""")

    def test_segments(self):
        program = r"""
#![allow(non_camel_case_types, dead_code, unused_variables, unsafe_op_in_unsafe_fn)]
use std::{mem,ptr};
const PAGE_SIZE: usize = 4096;
const MAX_SEGMENT: u32 = 1 << 31;
struct Allocation { pages: [usize; 2] }
struct SyncContext { gpu_id:u32, offset:u64, length:u64, for_device:bool }
#[derive(Default)]
struct Mapping {
    count:u64, device:usize, direction:u32, gpu_id:u32, coherent:bool, contiguous:bool,
    sg_table:b::Table, guard_page:*mut u8, sg_mapped:bool, needs_sync:bool, encoded:[u64;2],
}
unsafe fn entry(m:*mut Mapping,i:u64)->*mut u64 { (&raw mut (*m).encoded).cast::<u64>().add(i as usize) }
fn page_at(_: *mut Allocation, _:u64) {}
fn address_needs_sync(_:usize, _:u64, _:())->bool {false}
fn single_sync_check(_: *mut Mapping, _: *mut Allocation) -> Option<bool> {None}
mod mem_ops_native {
    pub unsafe fn fill_bytes(p:*mut u8,v:u8,n:usize) {p.write_bytes(v,n)}
}
unsafe fn try_guard(m:*mut Mapping,_:*mut Allocation){ (*m).guard_page=ptr::dangling_mut(); }
unsafe fn free_guard(m:*mut Mapping){ (*m).guard_page=ptr::null_mut(); }
mod b {
    pub const PAGE_SHIFT:u32=12;
    pub const GFP_KERNEL_ACCOUNT:u32=0;
    pub const DMA_ATTR_SKIP_CPU_SYNC:usize=1;
    pub type page=u8;
    #[derive(Default)]
    pub struct Sg {pub dma_address:u64, pub length:u32, pub dma_length:u32}
    #[derive(Default)]
    pub struct Table {pub sgl:*mut Sg, pub nents:u32, pub attempts:u32, pub entries:[Sg;2]}
    pub unsafe fn sg_alloc_table_from_pages_segment(t:*mut Table,_:*mut *mut page,_:u32,_:u32,
        _:usize,_:u32,_:u32)->i32 {(*t).sgl=(&raw mut (*t).entries).cast();0}
    pub unsafe fn dma_map_sgtable(mode:usize,t:*mut Table,_:u32,_:u32)->i32 {
        (*t).attempts+=1;
        let first=(*t).attempts==1 && cfg!(CONFIG_IOMMU_API);
        if first && mode==2 {return -1}
        let (n,len)=match (first,mode) {
            (true,0)=>(1,12288), (true,1)=>(2,4096), (true,3)=>(1,8192), _=>(1,8192)
        };
        (*t).nents=n;
        (*t).entries=[Sg{dma_address:0x10000,length:len,dma_length:len},
                      Sg{dma_address:0x50000,length:8192,dma_length:8192}];
        0
    }
    pub unsafe fn sg_next(s:*mut Sg)->*mut Sg {s.add(1)}
    pub fn dma_unmap_sgtable(_:usize,_:*mut Table,_:u32,_:usize){}
    pub fn sg_free_table(_:*mut Table){}
    pub static mut SYNC:u64=0;
    pub unsafe fn __dma_sync_single_for_device(_:usize,a:u64,n:usize,_:u32){assert_eq!(n,10);SYNC=a;}
    pub use self::__dma_sync_single_for_device as __dma_sync_single_for_cpu;
}
""" + function(SRC, "span_base") + "\n".join("unsafe " + function(SRC, name) for name in (
            "linear_sg", "encoded_at", "map_whole", "map_sg_attempt", "sync_mapping"
        )) + """
fn main() {
    for mode in 0..4 {
        let mut m=Mapping{count:2,device:mode,..Mapping::default()};
        let mut alloc=Allocation{pages:[0;2]};
        unsafe {map_whole(&mut m,&mut alloc)};
        assert!(m.sg_mapped);
        let padded=mode<2 && cfg!(CONFIG_IOMMU_API);
        assert_eq!(m.guard_page.is_null(),!padded);
        assert_eq!(m.sg_table.attempts,if mode>=2 && cfg!(CONFIG_IOMMU_API) {2} else {1});
        let base=if !padded {0x10000} else if mode==0 {0x11000} else {0x50000};
        assert_eq!(unsafe {encoded_at(&mut m, 0)},base+1);
        assert_eq!(unsafe {encoded_at(&mut m, 1)},base+4097);
        if m.sg_table.nents == 1 {assert_eq!(m.encoded[1],0);}
        unsafe {
            sync_mapping(&mut m,&SyncContext{gpu_id:0,offset:4103,length:10,for_device:true});
            let synced=b::SYNC;
            assert_eq!(synced,base+4103);
        }
    }
}
"""
        for flags in [(), ("CONFIG_IOMMU_API",), ("CONFIG_IOMMU_API", "CONFIG_NEED_SG_DMA_LENGTH")]:
            run_rust(program, cfg=("nv_rs_unified", *flags))
