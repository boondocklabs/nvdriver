"""Run the native pageable migration range walk against scripted placement and lifetime changes."""
import os
from pathlib import Path
import sys
import unittest

ROOT = Path(os.environ.get("NV_RS_TEST_ROOT", Path(__file__).resolve().parents[2])).resolve()
sys.path.insert(0, str(ROOT / "tests/offline"))
from native_fixture import function, run_rust  # noqa: E402


class NativeMigrate(unittest.TestCase):
    def test_gpu_migration(self):
        native = (ROOT / "kernel-open/nvidia/uvm_device_native.rs").read_text()
        run_rust(function(native, "hmm_migration_enabled") + function(native, "populate_pageable") + r'''
use std::sync::atomic::{AtomicBool,AtomicUsize,Ordering::*};
type ARef<T>=std::sync::Arc<T>;
type NvStatus=u32;
mod status {
    pub const OK:u32=0;
    pub const INVALID_ADDRESS:u32=1;
    pub const BUSY_RETRY:u32=2;
    pub const NO_MEMORY:u32=3;
    pub const RC_ERROR:u32=4;
}
static mut UVM_HMM_MIGRATION:bool=true;
static LOCKED:AtomicBool=AtomicBool::new(false);
static CPU:AtomicUsize=AtomicUsize::new(0);
static GPU:AtomicUsize=AtomicUsize::new(0);
static MODE:AtomicUsize=AtomicUsize::new(0);
struct Task;
impl Task { fn signal_pending(&self)->bool { MODE.load(Relaxed)==7 } }
macro_rules! current { () => { Task }; }
mod kernel {
    pub(crate) use current;
    pub mod page { pub const PAGE_SIZE:usize=4096; }
}
mod entry_gate { use super::*; pub fn closing()->bool { MODE.load(Relaxed)==6 } }
mod bindings { pub unsafe fn msleep(_:u32){} }
mod uvm_memory_native { pub fn reschedule(){} }
struct UvmGuard;
impl UvmGuard { fn lock()->Self { assert!(!LOCKED.load(Relaxed));Self } }
struct Buffer(*mut FileState);
struct Handle { state:Buffer }
struct FileState { mm:Option<ARef<MmWithUser>>, intervals_ready:bool }
struct MmWithUser;
impl MmWithUser {
    fn as_raw(&self)->usize { 1 }
    fn mmap_read_lock(&self)->Mmap {
        assert!(!LOCKED.swap(true,Relaxed));
        Mmap
    }
}
struct Mmap;
impl Mmap {
    fn vma_lookup(&self,a:usize)->Option<Vma>{
        (a!=4096 || MODE.load(Relaxed)!=3).then_some(Vma(a+4096))
    }
}
impl Drop for Mmap { fn drop(&mut self) { LOCKED.store(false, Relaxed); } }
#[derive(Clone,Copy)]
struct Vma(usize);
impl Vma { fn end(&self)->usize { self.0 } }
fn eligible_vma(vma:Vma)->bool { vma.end()!=8192 || MODE.load(Relaxed)!=4 }
fn populate_vma(_:Vma,_:usize,_:usize)->NvStatus { CPU.fetch_add(1,Relaxed);status::OK }
mod uvm_node {
    use super::*;
    #[derive(Clone,Copy)]
    pub struct Request { pub base:u64,pub length:u64,pub gpu_va_space:Option<u64> }
    pub struct DeferredMigration { pub request:Request,pub target:Option<Target> }
    #[derive(Clone,Copy)]
    pub struct Target;
    impl Target {
        pub unsafe fn check(self)->Result<bool,NvStatus> {
            match MODE.load(Relaxed) {
                5 => Ok(false),
                8 => Err(status::RC_ERROR),
                _ => Ok(true)
            }
        }
    }
}
mod hmm { pub mod device {
    use crate::*;
    pub struct FaultWork;
    impl FaultWork {
        pub fn migrate(_: &MmWithUser, _:uvm_node::Target,addr:u64,last:bool)->NvStatus {
            assert!(!LOCKED.load(Relaxed));
            let n=GPU.fetch_add(1,Relaxed);
            match MODE.load(Relaxed) {
                1 if !last=>status::BUSY_RETRY,
                1=>{assert_eq!(n%100,99);status::OK},
                2=>status::RC_ERROR,
                _=>{assert_eq!(addr,n as u64*4096);status::OK},
            }
        }
    }
}}
fn main() {
    let mm=ARef::new(MmWithUser);
    let mut state=FileState { mm:Some(mm.clone()),intervals_ready:true };
    let mut handle=Handle {state:Buffer(&raw mut state)};
    let mut work=uvm_node::DeferredMigration {
        request:uvm_node::Request {base:0,length:8192,gpu_va_space:Some(0)},
        target:Some(uvm_node::Target),
    };
    for (mode,status,count) in [(0,0,2),(1,0,200),(2,4,1),(3,1,0),(4,1,0),(5,0,0),(6,0,0),(7,2,0),(8,4,0)] {
        MODE.store(mode,Relaxed);
        GPU.store(0,Relaxed);
        assert_eq!(populate_pageable(&mm,&work,&mut handle),status);
        assert_eq!(GPU.load(Relaxed),count);
        assert_eq!(CPU.load(Relaxed),0);
    }
    MODE.store(0,Relaxed);
    state.intervals_ready=false;
    assert_eq!(populate_pageable(&mm,&work,&mut handle),status::NO_MEMORY);
    state.mm=None;
    assert_eq!(populate_pageable(&mm,&work,&mut handle),status::INVALID_ADDRESS);
    work.target=None;
    assert_eq!(populate_pageable(&mm,&work,&mut handle),status::OK);
    assert_eq!(CPU.load(Relaxed),0);
    work.request.gpu_va_space=None;
    assert_eq!(populate_pageable(&mm,&work,&mut handle),status::OK);
    assert_eq!(CPU.load(Relaxed),2);
    // SAFETY: This single-threaded fixture owns the simulated module parameter.
    unsafe { UVM_HMM_MIGRATION=false };
    work.request.gpu_va_space=Some(0);
    work.target=Some(uvm_node::Target);
    assert_eq!(populate_pageable(&mm,&work,&mut handle),status::OK);
    assert_eq!(CPU.load(Relaxed),4);
}
''', cfg=("nv_rs_unified", "CONFIG_HMM_MIRROR", "CONFIG_MMU_NOTIFIER", "CONFIG_DEVICE_PRIVATE",
          "CONFIG_MIGRATION", "nv_rs_migrate_device_range", "nv_rs_folio_pgmap"))


if __name__ == "__main__":
    unittest.main()
