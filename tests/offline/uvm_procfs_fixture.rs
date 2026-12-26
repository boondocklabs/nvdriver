// SPDX-License-Identifier: MIT
#![allow(dead_code, non_camel_case_types, non_upper_case_globals, unused_unsafe)]
use std::{
    ffi::{CStr, c_char, c_ulong, c_void},
    mem::offset_of,
    ptr,
    sync::{
        LazyLock, Barrier, Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering, Ordering::SeqCst},
    },
};

#[path = "CORE_PATH/le.rs"]
pub mod le;
mod nv_rs_core { pub use crate::le; }
#[path = "CORE_PATH/uvm/gpu_slots.rs"]
mod gpu_slots;
#[path = "CORE_PATH/uvm/procfs.rs"]
mod procfs;

mod gpu {
    pub mod gsp_boot {
        pub fn format_libos_record(_: &[u8], args: &[u64], out: &mut [u8]) -> usize {
            let value = args[0].to_string();
            out[..value.len()].copy_from_slice(value.as_bytes());
            value.len()
        }
    }
}
mod rmapi {
    pub mod gpu {
        // UUID
    }
}

use gpu_slots::{GpuSlots, Publication, Pending, PARENT_SLOTS};
use procfs::{EntryNames, GpuInfo, INFO_TEXT_MAX};

macro_rules! silent { ($($message:tt)*) => {{}}; }
mod kernel {
    pub(crate) use silent as pr_info_once;
    pub(crate) use silent as pr_warn_once;
}

type Dir = *mut u8;
const DIR_MODE: u16 = 0o40555;
static mut SLOTS: GpuSlots = GpuSlots::new();
static UVM: Mutex<()> = Mutex::new(());
static RM: Mutex<()> = Mutex::new(());
struct UvmGuard(MutexGuard<'static, ()>);
struct RmapiGuard(MutexGuard<'static, ()>);
impl UvmGuard {
    fn lock() -> Self {
        Self(UVM.lock().unwrap())
    }
}
fn with_node(_: bool) -> Result<(UvmGuard, RmapiGuard), i32> {
    let rm = RmapiGuard(RM.lock().unwrap());
    Ok((UvmGuard::lock(), rm))
}
fn unlocked() {
    assert!(UVM.try_lock().is_ok() && RM.try_lock().is_ok());
}

static QUEUED: AtomicBool = AtomicBool::new(false);
static FOREIGN: AtomicBool = AtomicBool::new(false);
static HOLD: AtomicBool = AtomicBool::new(false);
static CHANGE_GEN: AtomicBool = AtomicBool::new(false);
static FAIL_LINKS: AtomicUsize = AtomicUsize::new(0);
static MADE: AtomicUsize = AtomicUsize::new(0);
static REMOVED: AtomicUsize = AtomicUsize::new(0);
static LOOKUPS: AtomicUsize = AtomicUsize::new(0);
static REFS: AtomicUsize = AtomicUsize::new(0);
static BARRIER: LazyLock<Barrier> = LazyLock::new(|| Barrier::new(2));

mod b {
    use super::*;
    pub type work_struct = u8;
    pub type module_state = u32;
    pub const module_state_MODULE_STATE_COMING: u32 = 1;
    pub const module_state_MODULE_STATE_GOING: u32 = 2;
    pub struct seq_file { pub private: *mut c_void, pub out: String }
    pub unsafe fn seq_write(seq: *mut seq_file, data: *const c_void, len: usize) {
        let bytes = unsafe { std::slice::from_raw_parts(data.cast(), len) };
        unsafe { (*seq).out = std::str::from_utf8(bytes).unwrap().to_owned() };
    }
    pub struct kobject { pub kset: *mut u8 }
    pub struct module_kobject { pub kobj: kobject, pub mod_: *mut module }
    pub struct module { pub name: [u8; 11], pub mkobj: module_kobject, pub state: module_state }
    pub struct notifier_block {
        pub notifier_call: Option<unsafe extern "C" fn(*mut notifier_block, c_ulong, *mut c_void) -> i32>,
        pub priority: i32,
        pub next: *mut notifier_block,
    }
    const EMPTY: module = module {
        name: *b"nvidia_uvm\0",
        mkobj: module_kobject {
            kobj: kobject { kset: ptr::dangling_mut() },
            mod_: ptr::null_mut(),
        },
        state: 0,
    };
    pub static mut __this_module: module = EMPTY;
    pub static mut STOCK: module = EMPTY;
    pub static mut MEMBER: *mut kobject = ptr::null_mut();
    pub unsafe fn kset_find_obj(_: *mut u8, name: *const c_char) -> *mut kobject {
        assert_eq!(unsafe { CStr::from_ptr(name) }, c"nvidia_uvm");
        if !unsafe { MEMBER }.is_null() { REFS.fetch_add(1, SeqCst); }
        unsafe { MEMBER }
    }
    pub fn kobject_put(_: *mut kobject) { assert_eq!(REFS.fetch_sub(1, SeqCst), 1); }
    pub fn flush_work(_: *mut work_struct) { flush() }
    pub fn unregister_module_notifier(_: *mut notifier_block) {
        unlocked();
        assert!(!QUEUED.load(SeqCst));
        assert!(!locked(|t| t.retiring()));
    }
}

fn queue_reap() { QUEUED.store(true, SeqCst); }
fn work() -> *mut b::work_struct { ptr::dangling_mut() }
fn flush() {
    unlocked();
    let mut runs = 0;
    while QUEUED.swap(false, SeqCst) {
        runs += 1;
        assert!(runs < 10, "persistent errors must not spin");
        unsafe { reap(work()) };
    }
}
fn closest_node(id: u32) -> i32 { id as i32 }
fn gpu_id_of_uuid(uuid: &[u8; 16]) -> Option<u32> { Some(uuid[0].into()) }
unsafe fn with_parent_slots<R>(f: impl FnOnce(&mut GpuSlots) -> R) -> R {
    assert!(UVM.try_lock().is_err());
    f(unsafe { &mut *ptr::addr_of_mut!(SLOTS) })
}
fn tree_exists() -> bool {
    unlocked();
    LOOKUPS.fetch_add(1, SeqCst);
    if CHANGE_GEN.swap(false, SeqCst) {
        locked(|tree| tree.generation += 1);
        return true;
    }
    FOREIGN.load(SeqCst)
}
fn entry() -> Dir { ptr::without_provenance_mut(MADE.fetch_add(1, SeqCst) + 1) }
unsafe fn proc_mkdir_mode(name: *const c_char, mode: u16, parent: Dir) -> Dir {
    assert_eq!(mode, 0o40555);
    let name = unsafe { CStr::from_ptr(name) };
    assert_eq!(name == c"driver/nvidia-uvm", parent.is_null());
    assert!(RM.try_lock().is_err() && UVM.try_lock().is_err());
    entry()
}
unsafe fn proc_symlink(name: *const c_char, parent: Dir, target: *const c_char) -> Dir {
    assert!(!parent.is_null());
    assert!(!unsafe { CStr::from_ptr(name) }.is_empty());
    assert!(unsafe { CStr::from_ptr(target) }.to_bytes().ends_with(b"/0"));
    if FAIL_LINKS.load(SeqCst) != 0 {
        FAIL_LINKS.fetch_sub(1, SeqCst);
        ptr::null_mut()
    } else { entry() }
}
unsafe fn proc_create_single_data(
    name: *const c_char, mode: u16, dir: Dir,
    callback: unsafe extern "C" fn(*mut b::seq_file, *mut c_void) -> i32,
    data: *mut c_void,
) -> Dir {
    assert_eq!(unsafe { CStr::from_ptr(name) }, c"info");
    assert_eq!(mode, 0o444);
    assert!(!dir.is_null());
    let mut seq = b::seq_file { private: data, out: String::new() };
    assert_eq!(unsafe { callback(&mut seq, ptr::null_mut()) }, 0);
    assert!(seq.out.starts_with("GPU ID "));
    assert!(!seq.out.contains("retained_count                         0\n"));
    entry()
}
fn proc_remove(dir: Dir) {
    unlocked();
    if dir.is_null() { return; }
    if HOLD.swap(false, SeqCst) {
        BARRIER.wait();
        BARRIER.wait();
    }
    REMOVED.fetch_add(1, SeqCst);
}

// NATIVE

mod routes { pub const UVM_REGISTER_GPU: u32 = 0x25; }
fn register(n: u8) -> usize {
    use crate as procfs;
    let command = routes::UVM_REGISTER_GPU;
    // GUARDS
    let _guards = guards.unwrap();
    unsafe {
        with_parent_slots(|slots| with_tree(|tree| {
            slots.retain_with_procfs(tree, n.into(), &[n; 16], gpu_id_of_uuid).unwrap()
        }))
    }
}
fn release(n: u8) {
    locked(|tree| unsafe { with_parent_slots(|slots| slots.release_with_procfs(tree, &[n; 16])) });
}
fn count(index: usize) -> u64 { unsafe { INFO[index].retained.load(SeqCst) } }
fn event(state: u32) {
    unsafe { assert_eq!(module_event(ptr::null_mut(), state.into(), (&raw mut b::STOCK).cast()), 0); }
}
fn main() {
    // SCENARIO
}
