// SPDX-License-Identifier: MIT
#![allow(non_camel_case_types, non_upper_case_globals, unused_unsafe, dead_code)]
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::{ffi::c_void, ptr};
static LOCK: AtomicBool = AtomicBool::new(false);
static FAIL: AtomicBool = AtomicBool::new(false);
static ZAPS: AtomicUsize = AtomicUsize::new(0);
static CLOSED: AtomicUsize = AtomicUsize::new(0);
static SPLIT: AtomicUsize = AtomicUsize::new(0);
struct UvmGuard;
impl UvmGuard {
    fn lock() -> Self {
        assert!(!LOCK.swap(true, SeqCst));
        Self
    }
}
impl Drop for UvmGuard {
    fn drop(&mut self) {
        assert!(LOCK.swap(false, SeqCst));
    }
}
struct Buffer(*mut c_void);
struct Handle {
    state: Buffer,
}
const GFP_KERNEL_ACCOUNT: u32 = 1;
struct KBox;
impl KBox {
    fn new<T>(v: T, _: u32) -> Result<Box<T>, ()> {
        Ok(Box::new(v))
    }
    fn into_raw<T>(v: Box<T>) -> *mut T {
        Box::into_raw(v)
    }
    unsafe fn from_raw<T>(v: *mut T) -> Box<T> {
        unsafe { Box::from_raw(v) }
    }
}
mod bindings {
    use super::*;
    pub const PAGE_SHIFT: u32 = 12;
    pub const VM_WIPEONFORK: u64 = 1 << 25;
    pub const ENOMEM: u32 = 12;
    pub const vm_fault_reason_VM_FAULT_SIGBUS: u32 = 2;
    pub type vm_fault_t = u32;
    pub type vm_fault = ();
    #[derive(Clone, Copy, Default)]
    pub struct Range {
        pub vm_start: usize,
        pub vm_end: usize,
    }
    #[derive(Clone, Copy, Default)]
    pub struct Anon {
        pub __bindgen_anon_1: Range,
        pub mm_users: i32,
    }
    #[derive(Clone, Copy, Default)]
    pub struct Flags {
        pub __vma_flags: [u64; 1],
    }
    #[derive(Clone, Copy, Default)]
    pub struct Attr {
        pub flags: Flags,
        pub vm_flags: u64,
    }
    #[derive(Default)]
    pub struct address_space {
        pub host: *mut u8,
        pub a_ops: *const u8,
        pub invalidated: Option<(i64, i64)>,
    }
    pub unsafe fn address_space_init_once(mapping: *mut address_space) {
        unsafe { mapping.write(address_space::default()) };
    }
    pub type file = File;
    #[derive(Default)]
    pub struct File {
        pub private_data: *mut c_void,
        pub f_mapping: *mut address_space,
    }
    #[derive(Clone, Copy, Default)]
    pub struct vm_area_struct {
        pub __bindgen_anon_1: Anon,
        pub __bindgen_anon_2: Attr,
        pub vm_private_data: *mut c_void,
        pub vm_file: *mut File,
        pub vm_mm: *mut vm_area_struct,
        pub vm_pgoff: usize,
        pub vm_ops: *const vm_operations_struct,
        pub vm_page_prot: pgprot_t,
    }
    pub struct vm_operations_struct {
        pub fault: Option<unsafe extern "C" fn(*mut vm_fault) -> u32>,
        pub open: Option<unsafe extern "C" fn(*mut vm_area_struct)>,
        pub close: Option<unsafe extern "C" fn(*mut vm_area_struct)>,
        pub mremap: Option<unsafe extern "C" fn(*mut vm_area_struct) -> i32>,
    }
    pub fn atomic_read(p: *const i32) -> i32 {
        unsafe { *p }
    }
    pub unsafe fn unmap_mapping_range(mapping: *mut address_space, start: i64, len: i64, _: i32) {
        assert!(!LOCK.load(SeqCst));
        assert!(start >= 0 && len > 0);
        unsafe { (*mapping).invalidated = Some((start, len)) };
        ZAPS.fetch_add(1, SeqCst);
    }
    #[derive(Default, Clone, Copy)]
    pub struct pgprot_t {
        pub pgprot: u64,
    }
    pub type rw_semaphore = i32;
    pub fn vm_get_page_prot(flags: u64) -> pgprot_t {
        pgprot_t { pgprot: flags & 3 }
    }
    pub unsafe fn down_read(s: *mut i32) {
        unsafe {
            assert_eq!(*s, 0);
            *s = 1;
        }
    }
    pub unsafe fn up_read(s: *mut i32) {
        unsafe {
            assert_eq!(*s, 1);
            *s = 0;
        }
    }
    pub unsafe fn down_write(s: *mut i32) {
        unsafe {
            assert_eq!(*s, 0);
            *s = -1;
        }
    }
    pub unsafe fn downgrade_write(s: *mut i32) {
        unsafe {
            assert_eq!(*s, -1);
            *s = 1;
        }
    }
}
mod uvm_node {
    use super::*;
    pub fn nv_rs_uvm_file_vma_split(_: *mut u8, at: u64) -> i32 {
        assert!(LOCK.load(SeqCst));
        if FAIL.load(SeqCst) {
            return -12;
        }
        SPLIT.store(at as usize, SeqCst);
        0
    }
    pub fn nv_rs_uvm_file_vma_unsplit(_: *mut u8, at: u64) {
        assert!(LOCK.load(SeqCst));
        assert_eq!(SPLIT.swap(0, SeqCst), at as usize);
    }
    #[derive(Clone, Copy)]
    pub enum MappingKind {
        Semaphore,
        Eager,
    }
    pub fn close_vma(_: *mut u8, lo: u64, hi: u64, _: bool, retry: bool) -> Option<(u64, u64)> {
        assert!(LOCK.load(SeqCst));
        if FAIL.load(SeqCst) && retry {
            return Some((lo, hi));
        }
        CLOSED.fetch_add(1, SeqCst);
        None
    }
}
mod uvm_device_native {
    pub static mut SEM: i32 = 0;
    pub unsafe fn protection_lock(_: *mut super::bindings::vm_area_struct) -> *mut i32 {
        &raw mut SEM
    }
}
// PROTECTION
#[path = "VMA_SOURCE"]
mod mappings;
fn main() {
    use bindings::*;
    unsafe {
        let mut h = Handle {
            state: Buffer(ptr::null_mut()),
        };
        let mut inode_mapping = address_space {
            host: ptr::dangling_mut(),
            a_ops: ptr::dangling(),
            ..Default::default()
        };
        let mut storage = std::mem::MaybeUninit::uninit();
        let mut file = File {
            private_data: (&raw mut h).cast(),
            f_mapping: &raw mut inode_mapping,
        };
        mappings::init_file_mapping(&raw mut file, storage.as_mut_ptr());
        assert_eq!((*file.f_mapping).host, inode_mapping.host);
        assert_eq!((*file.f_mapping).a_ops, inode_mapping.a_ops);
        let mut mm = vm_area_struct::default();
        mm.__bindgen_anon_1.mm_users = 1;
        let mut orig = vm_area_struct {
            vm_mm: &raw mut mm,
            vm_file: &raw mut file,
            vm_pgoff: 4,
            ..Default::default()
        };
        orig.__bindgen_anon_1.__bindgen_anon_1 = Range {
            vm_start: 4096,
            vm_end: 16384,
        };
        for flags in [3, 1, 1, 3] {
            orig.__bindgen_anon_2.vm_flags = flags;
            let guard = protection(&raw mut orig);
            assert_eq!((&raw const uvm_device_native::SEM).read(), 1);
            assert_eq!(
                orig.vm_page_prot.pgprot,
                if flags == 3 && cfg!(target_arch = "x86_64") {
                    67
                } else {
                    flags
                }
            );
            drop(guard);
        }
        mappings::prepare(&raw mut orig).unwrap();
        mappings::finish(&raw mut orig, Err(-12));
        assert!(orig.vm_private_data.is_null() && orig.vm_ops.is_null());
        mappings::prepare(&raw mut orig).unwrap();
        mappings::finish(&raw mut orig, Ok(uvm_node::MappingKind::Eager));
        let ops = &*orig.vm_ops;
        let mut fork = orig;
        fork.vm_mm = ptr::null_mut();
        ops.open.unwrap()(&raw mut fork);
        assert!(fork.vm_private_data.is_null() && (*fork.vm_ops).close.is_none());
        assert_eq!((*fork.vm_ops).fault.unwrap()(ptr::null_mut()), 2);
        let mut moved = orig;
        moved.__bindgen_anon_1.__bindgen_anon_1 = Range {
            vm_start: 20480,
            vm_end: 32768,
        };
        ops.open.unwrap()(&raw mut moved);
        assert!(moved.vm_private_data.is_null());
        assert_eq!(ops.mremap.unwrap()(&raw mut moved), 0);
        assert_eq!(ZAPS.load(SeqCst), 1);
        let mut child = orig;
        child.__bindgen_anon_1.__bindgen_anon_1.vm_start = 8192;
        ops.open.unwrap()(&raw mut child);
        assert_eq!(SPLIT.load(SeqCst), 8192);
        child.__bindgen_anon_1.__bindgen_anon_1.vm_end = 8192;
        ops.close.unwrap()(&raw mut child);
        assert_eq!(SPLIT.load(SeqCst), 0);
        assert_eq!(CLOSED.load(SeqCst), 0);
        FAIL.store(true, SeqCst);
        child = orig;
        child.__bindgen_anon_1.__bindgen_anon_1.vm_end = 8192;
        ops.open.unwrap()(&raw mut child);
        assert!(orig.vm_private_data.is_null() && child.vm_private_data.is_null());
        assert_eq!(CLOSED.load(SeqCst), 1);
        assert_eq!(ZAPS.load(SeqCst), 4);
        FAIL.store(false, SeqCst);
        mappings::prepare(&raw mut orig).unwrap();
        mappings::finish(&raw mut orig, Ok(uvm_node::MappingKind::Semaphore));
        let mut sem = orig;
        (*sem.vm_ops).open.unwrap()(&raw mut sem);
        assert!(orig.vm_private_data.is_null() && sem.vm_private_data.is_null());
        assert_eq!(CLOSED.load(SeqCst), 2);

        // Independent opens can use identical virtual addresses and file offsets.
        let mut other_storage = std::mem::MaybeUninit::uninit();
        let mut other_handle = Handle {
            state: Buffer(ptr::null_mut()),
        };
        let mut other_file = File {
            private_data: (&raw mut other_handle).cast(),
            f_mapping: &raw mut inode_mapping,
        };
        mappings::init_file_mapping(&raw mut other_file, other_storage.as_mut_ptr());
        let mut other = orig;
        other.vm_file = &raw mut other_file;
        for v in [&raw mut orig, &raw mut other] {
            mappings::prepare(v).unwrap();
            mappings::finish(v, Ok(uvm_node::MappingKind::Eager));
        }
        (*file.f_mapping).invalidated = None;
        ops.close.unwrap()(&raw mut other);
        assert_eq!((*other_file.f_mapping).invalidated, Some((16384, 12288)));
        assert_eq!((*file.f_mapping).invalidated, None);
        assert_eq!(inode_mapping.invalidated, None);
        ops.close.unwrap()(&raw mut orig);
        assert_eq!((*file.f_mapping).invalidated, Some((16384, 12288)));
    }
}
