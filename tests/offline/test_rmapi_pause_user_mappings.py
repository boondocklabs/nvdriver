"""Compile both Rust BAR fault paths against Linux file, PFN and lock mocks."""
import unittest

from native_fixture import KERNEL, function, run_rust_case


NVIDIA = KERNEL / "nvidia"
PRELUDE = r"""
#![allow(non_camel_case_types, non_upper_case_globals, unused_imports, dead_code)]
extern crate self as kernel;
use std::{ffi::c_void, ptr, sync::{Mutex, MutexGuard}};
use bindings as b;
use rmapi_sleep_io as io;
use rmapi_bar1_dynamic as dynamic;
use rmapi_userd::UserdLock;

pub mod alloc {
    pub mod flags { pub const GFP_KERNEL: () = (); }
    pub struct KBox;
    impl KBox {
        pub fn new<T>(value:T,_:())->Result<Box<T>,()> { Ok(Box::new(value)) }
        pub fn into_raw<T>(value:Box<T>)->*mut T { Box::into_raw(value) }
        pub unsafe fn from_raw<T>(p:*mut T)->Box<T> { unsafe { Box::from_raw(p) } }
    }
}
#[macro_export]
macro_rules! global_lock {
    (unsafe(uninit) static $name:ident: Mutex<$t:ty> = $value:expr;) => {
        static $name: Mutex<$t> = Mutex(std::sync::Mutex::new($value));
    };
}
pub mod sync {
    pub use crate::global_lock;
    pub struct Mutex<T>(pub std::sync::Mutex<T>);
    impl<T> Mutex<T> {
        pub unsafe fn init(&self) {}
        pub fn lock(&self)->std::sync::MutexGuard<'_,T> { self.0.try_lock().unwrap() }
    }
}

const MAX_GPUS:usize = 2;
mod rmapi_bar1_lifecycle {
    pub struct Lifecycle { pub pm_blocked: bool }
    pub fn init_workers() {}
    pub fn drain_worker(_:usize) {}
}
struct GpuNode {
    bar1:rmapi_bar1_lifecycle::Lifecycle,
    gpu_id:u32, live:bool, generation:u32, mapping_state:io::State,
    dyn_bar1_live:bool, dyn_bar1_lost:bool, static_bar1_end:Option<u64>, pdev:*mut b::pci_dev,
}
const fn node(gpu_id:u32)->GpuNode {
    GpuNode { bar1:rmapi_bar1_lifecycle::Lifecycle { pm_blocked:false }, gpu_id, live:true, generation:7, mapping_state:io::State::Active,
        dyn_bar1_live:true, dyn_bar1_lost:false, static_bar1_end:None, pdev:ptr::dangling_mut() }
}
static mut GPUS:[GpuNode;MAX_GPUS] = [node(0x100),node(0x200)];
fn gpu_node(i:usize)->*mut GpuNode {
    assert!(i<MAX_GPUS);
    unsafe { (&raw mut GPUS).cast::<GpuNode>().add(i) }
}
mod rmapi_device_state {
    use super::*;
    pub static DEVICE:Mutex<()> = Mutex::new(());
    pub struct DeviceLock(MutexGuard<'static,()>);
    impl DeviceLock {
        pub fn lock()->Self { Self(DEVICE.try_lock().unwrap()) }
        pub fn node(&self,gpu:u32)->Option<*mut GpuNode> {
            (0..MAX_GPUS).map(gpu_node).find(|&p| unsafe { (*p).live && (*p).gpu_id==gpu })
        }
    }
}
mod rmapi_userd {
    use super::*;
    pub static FAULT:Mutex<()> = Mutex::new(());
    pub static REVOKE:Mutex<()> = Mutex::new(());
    pub struct UserdLock(MutexGuard<'static,()>);
    impl UserdLock { pub fn lock()->Self { Self(FAULT.try_lock().unwrap()) } }
    pub struct RevokeLock(MutexGuard<'static,()>);
    impl RevokeLock { pub fn lock()->Self { Self(REVOKE.try_lock().unwrap()) } }
}
mod dmabuf_native { pub mod vram {
    pub fn revoke_above(_: *mut crate::b::pci_dev, _: u64) { unreachable!() }
    pub fn revoke_dynamic(_: *mut crate::b::pci_dev) { unreachable!() }
} }

static INSERTED:Mutex<Vec<usize>> = Mutex::new(Vec::new());
static ZAPS:Mutex<Vec<(i64,i64)>> = Mutex::new(Vec::new());
mod bindings {
    use super::*;
    pub const PAGE_SHIFT:u32=12;
    pub const ENODEV:u32=19;
    pub const ERANGE:u32=34;
    pub type vm_fault_t = u32;
    pub const vm_fault_reason_VM_FAULT_SIGBUS:u32 = 2;
    pub const vm_fault_reason_VM_FAULT_NOPAGE:u32 = 256;
    pub struct pci_dev;
    pub struct file { pub private_data:*mut c_void, pub f_mapping:*mut u8, pub refs:i32, pub active:bool }
    #[derive(Default)]
    pub struct vm_area_struct {
        pub vm_file:*mut file, pub vm_private_data:*mut c_void, pub vm_page_prot:usize,
        pub vm_pgoff:usize, pub vm_ops:*const vm_operations_struct,
    }
    pub struct vm_fault { pub __bindgen_anon_1: Input }
    #[derive(Clone,Copy)]
    pub struct Input { pub vma:*mut vm_area_struct, pub pgoff:usize, pub address:usize }
    pub struct vm_operations_struct {
        pub open:Option<unsafe extern "C" fn(*mut vm_area_struct)>,
        pub close:Option<unsafe extern "C" fn(*mut vm_area_struct)>,
        pub fault:Option<unsafe extern "C" fn(*mut vm_fault)->vm_fault_t>,
        pub unused:usize,
    }
    pub unsafe fn pci_dev_get(p:*mut pci_dev)->*mut pci_dev {p}
    pub unsafe fn pci_dev_put(_: *mut pci_dev) {}
    pub unsafe fn arch_io_reserve_memtype_wc(_:u64,_:u64)->i32 {0}
    pub unsafe fn arch_io_free_memtype_wc(_:u64,_:u64) {}
    pub unsafe fn get_file_active(p:*mut *mut file)->*mut file {
        unsafe {
            if !(**p).active { return ptr::null_mut(); }
            (**p).refs+=1;
            *p
        }
    }
    pub unsafe fn fput(p:*mut file) {
        unsafe { assert!((*p).refs>0); (*p).refs-=1; }
    }
    pub unsafe fn unmap_mapping_range(inode:*mut u8, offset:i64, bytes:i64, even_cows:i32) {
        assert!(!inode.is_null() && even_cows==1);
        // Zapping may block. Both the fixed and dynamic fault locks must be free.
        assert!(rmapi_device_state::DEVICE.try_lock().is_ok());
        assert!(rmapi_userd::FAULT.try_lock().is_ok());
        assert!(!dynamic::occupied(ptr::null_mut()));
        if offset >= (io::FIRST_PAGE as i64) << PAGE_SHIFT {
            assert!(rmapi_userd::REVOKE.try_lock().is_err());
        }
        ZAPS.lock().unwrap().push((offset,bytes));
    }
    pub unsafe fn vmf_insert_pfn_prot(_: *mut vm_area_struct, _:usize, pfn:usize, _:usize)->vm_fault_t {
        INSERTED.lock().unwrap().push(pfn);
        vm_fault_reason_VM_FAULT_NOPAGE
    }
}
struct FileContext {
    owner:u64, gpu:i32, generation:u32, file:*mut b::file,
    io_pgoff:usize, io_bytes:u64, io_next:*mut FileContext,
}
mod rmapi_file {
    use super::*;
    pub struct FileMapping { pub is_io:bool, pub io_phys:u64, pub io_bytes:u64, pub allocation:*mut c_void }
}
mod rmapi_mmap {
    use super::*;
    pub const PAGE_SIZE:usize=1<<b::PAGE_SHIFT;
    pub const IO_FLAGS:u64=1;
    pub static mut SCATTER:*mut c_void=ptr::null_mut();
    pub fn lookup(_: &UserdLock,owner:u64)->Option<rmapi_file::FileMapping> {
        let allocation=if owner==3 {unsafe {SCATTER}} else {ptr::null_mut()};
        Some(rmapi_file::FileMapping {is_io:true, io_phys:0xabc000,
            io_bytes:if owner==3 {0x3000} else {0x1000}, allocation})
    }
    pub unsafe fn update_flags(_: *mut b::vm_area_struct,_:u64,_:u64) {}
    pub unsafe fn apply_protection(_: *mut b::vm_area_struct,_:u32,_:u32) {}
}
"""

MAIN = r"""
    #[repr(C)]
    pub struct TestScatter(ScatterHeader,[Segment;2]);
    impl TestScatter {
        pub fn new()->Self {
            Self(ScatterHeader{count:2,pad:0}, [
                Segment{io_phys:0x10000,io_bytes:0x1000,end:0x1000},
                Segment{io_phys:0x90000,io_bytes:0x2000,end:0x3000},
            ])
        }
        pub fn scatter(&mut self)->Scatter { Scatter(&raw mut self.0) }
    }
}

struct Handle { file:Box<b::file>, context:Box<FileContext>, vma:b::vm_area_struct }
impl Handle {
    fn new(owner:u64,gpu:i32,inode:*mut u8)->Self {
        let mut context=Box::new(FileContext{owner,gpu,generation:7,file:ptr::null_mut(),
            io_pgoff:0,io_bytes:0,io_next:ptr::null_mut()});
        let mut file=Box::new(b::file{private_data:(&raw mut *context).cast(),f_mapping:inode,refs:0,active:true});
        context.file=&raw mut *file;
        let vma=b::vm_area_struct{vm_file:context.file,..Default::default()};
        Self{file,context,vma}
    }
    fn fixed(&mut self,bytes:u64) {
        let guard=UserdLock::lock();
        unsafe {
            let first=io::track(&guard,&raw mut *self.context,bytes).unwrap();
            assert_eq!(io::track(&guard,&raw mut *self.context,bytes),Some(first));
            assert_eq!(io::track(&guard,&raw mut *self.context,bytes+4096),None);
            self.vma.vm_pgoff=first;
            self.vma.vm_ops=&raw const io::OPS;
        }
    }
    fn dynamic(&mut self,scatter:rmapi_mmio::Scatter) {
        unsafe {
            dynamic::register(&raw mut *self.context,0x100,self.context.owner,0x3000,false,scatter).unwrap();
            assert_eq!(dynamic::mmap(self.context.file,&mut self.vma,0x3000),Some(0));
        }
    }
    fn zap(&self,bytes:i64)->(i64,i64) { ((self.vma.vm_pgoff as i64)<<b::PAGE_SHIFT,bytes) }
    fn check(&mut self,page:isize,expected:u32,pfns:&[usize]) {
        let mut fault=b::vm_fault{__bindgen_anon_1:b::Input{
            vma:&mut self.vma,pgoff:self.vma.vm_pgoff.checked_add_signed(page).unwrap(),address:0x8000}};
        let result=unsafe { (*self.vma.vm_ops).fault.unwrap()(&mut fault) };
        assert_eq!(result,expected);
        assert_eq!(std::mem::take(&mut *INSERTED.lock().unwrap()),pfns);
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            if self.context.io_pgoff!=0 {
                io::unlink(&UserdLock::lock(),&raw mut *self.context);
            } else if !self.vma.vm_ops.is_null() {
                (*self.vma.vm_ops).close.unwrap()(&mut self.vma);
                dynamic::release(self.context.file);
            }
        }
        assert_eq!(self.file.refs,0);
    }
}

fn main() {
    use b::{vm_fault_reason_VM_FAULT_NOPAGE as OK, vm_fault_reason_VM_FAULT_SIGBUS as BUS};
    use io::{pause_user_mappings as pause,fail_user_mappings as fail};
    let mut inode=1u8;
    let mut scatter=rmapi_mmio::TestScatter::new();
    unsafe {rmapi_mmap::SCATTER=(&raw mut scatter).cast()};
    let mut doorbell=Handle::new(1,0,&raw mut inode);
    let mut other=Handle::new(2,1,&raw mut inode);
    let mut fixed=Handle::new(3,0,&raw mut inode);
    let mut memory=Handle::new(4,0,&raw mut inode);
    let mut stale=Handle::new(5,0,&raw mut inode);
    let mut revoked=Handle::new(6,0,&raw mut inode);
    let mut inactive=Handle::new(7,0,&raw mut inode);
    assert!(unsafe {io::track(&UserdLock::lock(),&raw mut *doorbell.context,0)}.is_none());
    assert!(unsafe {io::track(&UserdLock::lock(),&raw mut *doorbell.context,4097)}.is_none());
    doorbell.fixed(0x1000);
    other.fixed(0x1000);
    fixed.fixed(0x3000);
    memory.dynamic(scatter.scatter());
    revoked.dynamic(scatter.scatter());
    inactive.dynamic(scatter.scatter());
    inactive.file.active=false;
    unsafe { (*gpu_node(0)).generation=6; }
    stale.context.generation=6;
    stale.dynamic(scatter.scatter());
    unsafe { (*gpu_node(0)).generation=7; }
    dynamic::revoke_cookie(0x100,6);
    assert_eq!(std::mem::take(&mut *ZAPS.lock().unwrap()),[revoked.zap(0x3000)]);
    doorbell.check(0,OK,&[0xabc]);
    memory.check(2,OK,&[0x91]);

    pause(0x100,true);
    let mut expected=[doorbell.zap(0x1000),fixed.zap(0x3000),memory.zap(0x3000)];
    expected.sort();
    let mut zaps=std::mem::take(&mut *ZAPS.lock().unwrap());
    zaps.sort();
    assert_eq!(zaps,expected);
    assert_eq!((doorbell.file.refs,memory.file.refs),(0,0));
    doorbell.check(0,OK,&[]);
    fixed.check(1,OK,&[]);
    memory.check(2,OK,&[]);
    other.check(0,OK,&[0xabc]);
    stale.check(0,BUS,&[]);
    revoked.check(0,BUS,&[]);

    fail(0x100);
    doorbell.check(0,BUS,&[]);
    memory.check(2,BUS,&[]);
    other.check(0,OK,&[0xabc]);
    pause(0x100,false);
    doorbell.check(0,OK,&[0xabc]);
    memory.check(2,OK,&[0x91]);
    fixed.check(0,OK,&[0x10]);
    fixed.check(1,OK,&[0x90]);
    fixed.check(2,OK,&[0x91]);
    fixed.check(3,BUS,&[]);
    fixed.check(-1,BUS,&[]);
    memory.check(3,BUS,&[]);
    doorbell.context.generation=6;
    doorbell.check(0,BUS,&[]);
    pause(0x999,true);
    assert!(ZAPS.lock().unwrap().is_empty());
}
"""


class PauseUserMappings(unittest.TestCase):
    def test_accesses_wait_until_the_resume(self):
        mmio = (NVIDIA / "rmapi_mmio.rs").read_text()
        records = mmio[mmio.index("#[repr(C)]\npub(super) struct Segment"):
                       mmio.index('unsafe extern "C" {')]
        run_rust_case(PRELUDE + f"""
#[path="{NVIDIA / 'rmapi_sleep_io.rs'}"] mod rmapi_sleep_io;
#[path="{NVIDIA / 'rmapi_bar1_dynamic.rs'}"] mod rmapi_bar1_dynamic;
mod rmapi_mmio {{
    use std::{{mem,slice}};
""" + records + """
    pub(super) struct Scatter(*mut ScatterHeader);
    impl Scatter {
        pub(super) """ + function(mmio, "segments", "    ") + """
        pub(super) """ + function(mmio, "physical_at", "    ") + """
    }
    pub(super) unsafe """ + function(mmio, "scatter_physical") + MAIN,
                      "rmapi_pause_user_mappings")


if __name__ == "__main__":
    unittest.main()
