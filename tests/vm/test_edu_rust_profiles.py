"""Run the EDU GP100 model and RAM insertion callbacks with deterministic Linux shims."""

from pathlib import Path
import sys
import unittest

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tests/offline"))
from native_fixture import run_rust_case


COMMON = r'''
#![allow(dead_code, unused_imports, unused_unsafe, unused_macros, non_camel_case_types)]
extern crate self as kernel;
pub mod sync {
    pub use crate::global_lock;
    pub struct Mutex<T>(pub std::sync::Mutex<T>);
    impl<T> Mutex<T> {
        pub fn lock(&self) -> std::sync::MutexGuard<'_, T> { self.0.lock().unwrap() }
        pub unsafe fn init(&self) {}
    }
}
#[macro_export]
macro_rules! global_lock {
    (unsafe(uninit) static $name:ident: Mutex<$t:ty> = $init:expr;) => {
        static $name: crate::sync::Mutex<$t> = crate::sync::Mutex(std::sync::Mutex::new($init));
    }
}
macro_rules! pr_err { ($($arg:tt)*) => { eprint!($($arg)*) } }
macro_rules! pr_warn { ($($arg:tt)*) => { eprint!($($arg)*) } }
macro_rules! pr_info { ($($arg:tt)*) => { print!($($arg)*) } }
'''

GPU = r'''
mod b {
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
    use crate::model::{read, write, vm_gp100_dma_closed, quiesce_error};
    pub const PCI_COMMAND: u32 = 4;
    pub const PCI_COMMAND_MASTER: u32 = 4;
    pub const IOMMU_DOMAIN_DMA: u32 = 3;
    pub const IOMMU_DOMAIN_DMA_FQ: u32 = 4;
    pub const ENODEV: u32 = 19;
    pub const ENOENT: u32 = 2;
    pub const EIO: u32 = 5;
    pub const ETIMEDOUT: u32 = 110;
    pub const O_RDONLY: u32 = 0;
    pub struct iommu_domain { pub type_: u32 }
    #[derive(Default)] pub struct pci_dev { pub dev: device }
    #[derive(Default)] pub struct device {
        pub init_name: *const i8, pub kobj: kobject, pub dma: *mut iommu_domain,
    }
    #[derive(Default)] pub struct kobject { pub name: *const i8 }
    pub unsafe fn iommu_get_domain_for_dev(dev:*mut device)->*mut iommu_domain { unsafe { (*dev).dma } }
    pub unsafe fn iommu_iova_to_phys(_: *mut iommu_domain, iova:u64)->u64 {
        if PAGE.load(Relaxed) != 0 && iova == u64::from(PAGE.load(Relaxed)) << 8 { 4096 } else { 0 }
    }
    static PAGE: AtomicU32 = AtomicU32::new(0);
    static MASTER: AtomicU32 = AtomicU32::new(0);
    pub static PRESENT: AtomicBool = AtomicBool::new(false);
    pub fn pci_read_config_dword(_: *mut pci_dev, reg:i32, value:&mut u32)->i32 {
        assert_eq!(reg,4); *value=MASTER.load(Relaxed); 0
    }
    pub fn scnprintf(_: *mut u8,_:usize,_:*const u8,_:*const i8) {}
    pub fn filp_close(_:(),_:*mut ()){}
    fn retire() -> i32 {
        MASTER.store(0,Relaxed);
        if quiesce_error() != 0 { return quiesce_error(); }
        if read(0x88004) & 4 != 0 { return -5; }
        write(0x100c10,0);
        vm_gp100_dma_closed(1);
        PAGE.store(0,Relaxed);
        0
    }
    pub fn filp_open(_: *const u8,_:i32,_:i32)->i32 {
        if !PRESENT.load(Relaxed) { return -2; }
        if read(0x100c10) != 0 {
            let rc=retire();
            if rc!=0 { return rc; }
        }
        assert_eq!(PAGE.swap(0x12340,Relaxed),0);
        write(0x100c10,0x12340);
        MASTER.store(4,Relaxed);
        if read(0x100ce0)==0 || read(0x2240c)!=2 {
            assert_eq!(retire(),0);
            return -5;
        }
        for (r,v) in [(0x100cd4,2),(0x100cd4,3),(0x160,0x200),
                      (0x409500,0),(0x409504,0x10)] { write(r,v); }
        retire()
    }
    pub struct Error(i32);
    impl Error {pub fn to_errno(self)->i32 {self.0} }
    pub fn from_err_ptr(rc:i32)->Result<(),Error> { if rc==0 {Ok(())} else {Err(Error(rc))} }
}
mod owner {
    pub struct ProbeInfo {
        pub vendor:u16,pub device:u16,pub subvendor:u16,pub subdevice:u16,
        pub boot0:u32,pub boot1:u32,pub boot42:u32,
    }
    pub fn nv_rs_gpu_owner_queue_init()->i32 {0}
    pub fn nv_rs_gpu_owner_queue_destroy(){}
    pub fn nv_rs_gpu_owner_pending()->u32 {0}
    pub fn nv_rs_gpu_owner_create(_:*mut (),info:&ProbeInfo,_:&mut *mut ())->i32 {
        assert_eq!((info.device,info.boot0),(0x15f8,0x130000a1));0
    }
    pub fn nv_rs_gpu_owner_register_open(_:*mut ())->i32 {
        crate::b::PRESENT.store(true,std::sync::atomic::Ordering::Relaxed);0
    }
    pub fn nv_rs_gpu_owner_remove(_:*mut ()){
        crate::b::PRESENT.store(false,std::sync::atomic::Ordering::Relaxed);
    }
}
mod pci {
    pub fn nv_rs_pci_open(_:*mut (),_:&mut *mut ())->i32 {0}
    pub fn nv_rs_pci_get(_:*mut ())->bool {true}
    pub fn nv_rs_pci_mark_removed(_:*mut ()){}
    pub fn nv_rs_pci_put(_:*mut ()){}
    pub mod bars {
        pub fn nv_rs_pci_read32(_:*mut (),_:u64,_:&mut u32)->i32 {-19}
        pub fn nv_rs_pci_write32(_:*mut (),_:u64,_:u32)->i32 {-19}
    }
}
fn main() {
    let mut device=b::pci_dev::default();
    let mut domain=b::iommu_domain {type_: b::IOMMU_DOMAIN_DMA_FQ};
    unsafe {model::init(); model::run(&mut device)};
    device.dev.dma=&mut domain;
    unsafe {model::run(&mut device)};
}
mod model {
use core::{ptr,sync::atomic::{AtomicU32,Ordering}};
use crate::{owner,pci,b,b::from_err_ptr};
fn enabled()->bool {true}
'''

BATCH = r'''
use std::sync::atomic::{AtomicUsize,Ordering::Relaxed};
static SCALARS: AtomicUsize = AtomicUsize::new(0);
static BATCHES: AtomicUsize = AtomicUsize::new(0);
mod b {
    use super::*;
    use std::sync::atomic::AtomicI32;
    pub struct page(pub AtomicI32);
    #[derive(Default)] pub struct vm_area_struct {
        pub vm_pgoff:usize, pub vm_ops:*const (),pub vm_private_data:*mut (),pub error:i32,
    }
    pub const PAGE_SHIFT:usize=12;
    pub const VM_DONTEXPAND:u32=1;
    pub const VM_DONTDUMP:u32=2;
    pub fn dma_mmap_attrs(_:usize,_:*mut vm_area_struct,_:*mut (),_:usize,_:usize,_:i32)->i32 {42}
    pub unsafe fn vm_insert_pages(vma:*mut vm_area_struct,base:usize,pages:*mut *mut page,left:&mut usize)->i32 {
        assert_eq!(base,0x10000); BATCHES.fetch_add(1,Relaxed);
        let error=unsafe {(*vma).error};
        let insert=if error!=0 { *left / 2 } else {*left};
        for i in 0..insert {unsafe { (**pages.add(i)).0.fetch_add(1,Relaxed) }; }
        *left -= insert;
        if error<0 {error} else {0}
    }
    pub unsafe fn vm_insert_page(_:*mut vm_area_struct,_:usize,p:*mut page)->i32 {
        SCALARS.fetch_add(1,Relaxed);
        unsafe {(*p).0.fetch_add(1,Relaxed)};0
    }
}
mod edu_page_batch {
    use super::*;
    use core::sync::atomic::{AtomicBool,Ordering};
    static ENABLED:AtomicBool=AtomicBool::new(true);
    static FAIL:AtomicBool=AtomicBool::new(false);
    pub fn set_mode(mode:bool,fail:bool) {ENABLED.store(mode,Relaxed);FAIL.store(fail,Relaxed);}
    mod page_ref {
        use super::*;
        pub fn compound_head(p:*mut b::page)->*mut b::page {p}
        pub unsafe fn folio_refcount<'a>(p:*mut b::page)->Option<&'a std::sync::atomic::AtomicI32> {
            Some(unsafe { &(*p).0 })
        }
    }
%GUEST%
}
#[repr(C)]
struct Allocation {
    external:*mut (),count:u64,gtt:bool,coherent_cpu:*mut (),coherent_dev:usize,
    coherent_dma:usize,coherent_bytes:usize,pages:[*mut b::page;0],
}
impl Allocation {fn page_cache(&self)->u8 {0}}
#[repr(C)]
struct Backing {allocation:Allocation,ptrs:[*mut b::page;20]}
#[derive(Clone,Copy)]
struct FileMapping { owner:u64,page_index:u64,allocation:*mut (),io_bytes:u64,protection:u32 }
fn apply_protection(_:*mut b::vm_area_struct,_:u32,_:u32){}
fn update_flags(_:*mut b::vm_area_struct,_:u32,_:u32){}
const ERANGE:i32=-34;
const EAGAIN:i32=-11;
#[allow(non_upper_case_globals)]
static nv_rs_rmapi_vm_operations:()=();
%MAP%
fn main() {
    let mut pages:[b::page;20]=std::array::from_fn(|_|b::page(1.into()));
    let mut backing=Backing {allocation:unsafe {std::mem::zeroed()},ptrs:std::array::from_fn(|i|&raw mut pages[i])};
    backing.allocation.count=20;
    let mapping=FileMapping {owner:8,page_index:2,allocation:(&raw mut backing.allocation).cast(),
                             io_bytes:4096*16,protection:3};
    let mut vma=b::vm_area_struct::default();
    let map=|vma:&mut _,count|unsafe {map_ram(vma,mapping,0x10000,count)};
    let unwind=|count:usize| {
        for (i,p) in pages.iter().enumerate() {
            let inserted=(2..(2 + count)).contains(&i);
            assert_eq!(p.0.swap(1,Relaxed),if inserted {2} else {1});
        }
    };
    assert_eq!(map(&mut vma,19),ERANGE);
    assert_eq!(map(&mut vma,16),0);unwind(16);
    #[cfg(not(nv_rs_vm_insert_pages))]
    {assert_eq!(SCALARS.load(Relaxed),16);assert_eq!(BATCHES.load(Relaxed),0);}
    #[cfg(nv_rs_vm_insert_pages)]
    {
        assert_eq!(BATCHES.load(Relaxed),1);
        for error in [-12,1] {
            vma.error=error;assert_eq!(map(&mut vma,16),EAGAIN);unwind(8);
        }
        assert_eq!(SCALARS.load(Relaxed),0);
        vma.error=0;
    }
    #[cfg(nv_rs_rmapi_edu)]
    {
        edu_page_batch::set_mode(true,true);
        assert_eq!(map(&mut vma,16),EAGAIN);unwind(8);
        assert_eq!(map(&mut vma,16),0);unwind(16);
        edu_page_batch::set_mode(false,false);
        assert_eq!(map(&mut vma,16),0);unwind(16);assert_eq!(SCALARS.load(Relaxed),16);
        edu_page_batch::set_mode(true,true);
        assert_eq!(map(&mut vma,16),EAGAIN);
        assert_eq!(map(&mut vma,16),EAGAIN);unwind(8);
    }
    unsafe { (*mapping.allocation.cast::<Allocation>()).gtt=true; }
    assert_eq!(map(&mut vma,17),ERANGE);
    unsafe { (*mapping.allocation.cast::<Allocation>()).coherent_cpu=std::ptr::dangling_mut(); }
    assert_eq!(map(&mut vma,16),42);
}
'''


class EduProfiles(unittest.TestCase):
    def test_gp100_start_retry_and_removal(self):
        src = (ROOT / "tests/vm/gp100_profile.rs").read_text()
        # Include all register rules, assertions and probe sequencing.
        model = src[src.index("const PMC_INTR_EN_SET:"):].replace("#[no_mangle]", "#[unsafe(no_mangle)]")
        result = run_rust_case(COMMON + GPU + model + "\n}", "GP100 EDU register model")
        self.assertEqual(result.splitlines(), [
            'NV_RS_VM_GP100_PASS {"checks":89,"iommu_dma_domain":' + flag + ',"gpu_parity":false}'
            for flag in ("false", "true")
        ])

    def test_ram_insertion_and_partial_failure(self):
        src = (ROOT / "kernel-open/nvidia/rmapi_mmap.rs").read_text()
        start = src.index("#[cfg(any(not(nv_rs_vm_insert_pages), nv_rs_rmapi_edu))]")
        mapping = src[start:src.index("#[no_mangle]", start)]
        guest = (ROOT / "tests/vm/edu_page_batch.rs").read_text()
        probe = COMMON + BATCH.replace("%MAP%", mapping).replace("%GUEST%", guest[guest.index("pub(crate) fn enabled"):])
        for cfg in [(), ("nv_rs_vm_insert_pages",), ("nv_rs_vm_insert_pages", "nv_rs_rmapi_edu")]:
            with self.subTest(cfg=cfg):
                output = run_rust_case(probe, "RMAPI RAM insertion", cfg=cfg)
                if "nv_rs_rmapi_edu" in cfg:
                    self.assertEqual(output.count("NV_RS_VM_BATCH_PARTIAL_FAIL"), 2)
                    self.assertEqual(output.count("NV_RS_VM_BATCH_REFS_RESTORED"), 1)
                else:
                    self.assertEqual(output, "")


if __name__ == "__main__":
    unittest.main()
