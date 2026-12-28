"""Retire streaming DMA under the allocation lock before reusing a kernel mapping."""

import unittest
from native_fixture import KERNEL, function, run_rust

DMA = (KERNEL / "nvidia/rmapi_host_dma.rs").read_text()
VIEW = (KERNEL / "nvidia/rmapi_system_view.rs").read_text()


class KernelAccessUnmap(unittest.TestCase):
    def test_kernel_access_serializes_against_retirement(self):
        for name, operation in [("region", "action(ensure_mapped"), ("compare_exchange<T>", "out.write(operation")]:
            body = function(VIEW, name)
            self.assertLess(body.index("AllocLock::lock()"), body.index(operation))
            self.assertNotIn("drop(", body[:body.index(operation)])
        for name in ("nv_rs_rmapi_os_kernel_read", "nv_rs_rmapi_os_kernel_write"):
            self.assertIn("region(token,", function(VIEW, name))

    def test_device_writes_retire_once_even_across_page_boundaries(self):
        code = FIXTURE + "\n".join("unsafe " + function(DMA, name)
                                   for name in ("sync_mapping", "copy_back_locked"))
        run_rust(code + function(DMA, "unmap_all") + CASES,
                 cfg=("CONFIG_ARCH_HAS_SYNC_DMA_FOR_CPU", "CONFIG_NEED_SG_DMA_LENGTH"))


FIXTURE = r"""
#![allow(non_camel_case_types,non_upper_case_globals,unsafe_op_in_unsafe_fn)]
use std::cell::Cell;
const PAGE_SIZE:usize=4096;
thread_local! {
    static LOCK:Cell<bool>=const{Cell::new(false)};
    static COPIED:Cell<usize>=const{Cell::new(0)};
    static NOTIFIER:Cell<u64>=const{Cell::new(0)};
}
struct AllocLock;
impl AllocLock {
    fn lock()->Self {assert!(!LOCK.replace(true));Self}
}
impl Drop for AllocLock {fn drop(&mut self){assert!(LOCK.replace(false));}}
mod b {
    pub const PAGE_SHIFT:usize=12;
    pub const struct_device_flags_DEV_FLAG_DMA_COHERENT:u32=1;
    pub const DMA_ATTR_SKIP_CPU_SYNC:usize=8;
    pub struct Device {pub flags:[u32;1]}
    pub struct Sg {pub dma_address:u64,pub dma_length:u32}
    pub struct Table {pub sgl:*mut Sg,pub nents:u32}
    pub unsafe fn sg_next(s:*mut Sg)->*mut Sg {s.add(1)}
    pub fn __dma_sync_single_for_device(_: *mut Device,_:u64,_:usize,_:u32){panic!()}
    pub fn __dma_sync_single_for_cpu(_: *mut Device,address:u64,len:usize,_:u32){
        assert!(super::LOCK.get());
        assert_eq!(address, 0x1000 + super::COPIED.get() as u64);
        super::COPIED.set(super::COPIED.get()+len);
        super::NOTIFIER.set(0x1234);
    }
}
struct Mapping {
    device:*mut b::Device, direction:u32, gpu_id:u32, contiguous:bool, coherent:bool,
    needs_sync:bool,count:u64,sg_table:b::Table,sg_mapped:bool,guard_page:*mut (),
    addresses:[u64;2],expected:usize,
}
struct SyncContext {gpu_id:u32,offset:u64,length:u64,for_device:bool}
unsafe fn entry(m:*mut Mapping,i:u64)->*mut u64 { (*m).addresses.as_mut_ptr().add(i as usize) }
unsafe fn destroy(m:*mut Mapping,attrs:usize) {
    assert!(LOCK.get());
    assert_eq!(COPIED.get(),(*m).expected);
    if (*m).expected>0 {
        assert_eq!(NOTIFIER.get(),0x1234);
        // Model a notifier update after ownership has returned to the CPU.
        NOTIFIER.set(0x5678);
        if attrs & b::DMA_ATTR_SKIP_CPU_SYNC == 0 { NOTIFIER.set(0x1234); }
    } else {
        assert_eq!(attrs,0);
    }
}
"""

CASES = r"""
fn main(){
    use std::ptr::null_mut;
    for layout in 0..3 {
        for (coherent,flags,needs_sync,expected) in [
            (false,2,true,8192), (false,0,false,8192),
            (false,2,false,0), (true,0,true,0),
        ] {
            COPIED.set(0);
            NOTIFIER.set(0);
            let mut dev=b::Device{flags:[flags]};
            let mut sg=b::Sg{dma_address:0x1000,dma_length:8192};
            let mut map=Mapping{device:&mut dev,direction:0,gpu_id:1,contiguous:layout==1,
                coherent,needs_sync,count:2,sg_table:b::Table{sgl:&mut sg,nents:1},
                sg_mapped:layout==2,guard_page:null_mut(),addresses:[0x1001,0x2001],expected};
            let mut next=Some(&raw mut map);
            unmap_all(||{assert!(LOCK.get());next.take().unwrap_or(null_mut())});
            assert!(!LOCK.get());
            if expected!=0 {assert_eq!(NOTIFIER.get(),0x5678);}
        }
    }
}
"""

if __name__ == "__main__":
    unittest.main()
