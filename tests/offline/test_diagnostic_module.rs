#![allow(
    dead_code,
    unused_unsafe,
    unused_variables,
    unused_mut,
    non_camel_case_types,
    non_upper_case_globals
)]
extern crate self as kernel;
use core::{
    ffi::{c_long, c_ulong, c_void},
    mem::{offset_of, size_of, MaybeUninit},
    ptr,
};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
#[path = "NATIVE_PATH/file_cleanup.rs"]
mod file_cleanup;
#[path = "NATIVE_PATH/ioctl_envelope.rs"]
mod ioctl_envelope;
use file_cleanup::{Attempt, Cleanup};
use ioctl_envelope::Request;
mod ffi {
    pub use core::ffi::c_char;
}
macro_rules! static_lock_class {
    () => {
        &[0u8]
    };
}
macro_rules! printk {
    ($($token:tt)*) => {
        ()
    };
}
static FAIL: AtomicUsize = AtomicUsize::new(0);
static LIVE: AtomicUsize = AtomicUsize::new(0);
static HELD: AtomicUsize = AtomicUsize::new(0);
static PINS: AtomicUsize = AtomicUsize::new(0);
static LOG: std::sync::Mutex<Vec<i32>> = std::sync::Mutex::new(Vec::new());
static mut DEVICE_LOCK: Opaque<bindings::mutex> = Opaque(0);
static mut DEVICE_STATE: *mut c_void = ptr::null_mut();
static mut CLOSE_QUEUE: *mut bindings::workqueue_struct = ptr::null_mut();
static mut PROTOCOL_VERSION: u32 = 0;
static mut RUN_SELFTEST: bool = true;
static mut LAST: *mut bindings::work_struct = ptr::null_mut();
static mut NESTED: u32 = 0;
struct Opaque<T>(T);
impl<T> Opaque<T> {
    fn cast_into(p: *const Self) -> *mut T {
        p.cast_mut().cast()
    }
}
fn fail(step: usize) -> bool {
    FAIL.load(SeqCst) == step
}
fn stage(step: i32) -> i32 {
    LOG.lock().unwrap().push(step);
    if step > 0 && fail(step as usize) {
        -step
    } else {
        0
    }
}
mod bindings {
    use super::*;
    pub const EINVAL: u32 = 22;
    pub const ENOMEM: u32 = 12;
    pub const EFAULT: u32 = 14;
    pub const EBADFD: u32 = 77;
    pub const EOVERFLOW: u32 = 75;
    pub const ERESTARTSYS: u32 = 512;
    pub const GFP_KERNEL: u32 = 1;
    pub const __GFP_ZERO: u32 = 2;
    pub const ARCH_KMALLOC_MINALIGN: usize = 16;
    pub const TIMER_IRQSAFE: u32 = 1;
    pub const MISC_DYNAMIC_MINOR: i32 = 255;
    pub const wq_flags_WQ_UNBOUND: u32 = 1;
    pub const wq_flags___WQ_ORDERED: u32 = 2;
    pub const wq_flags_WQ_MEM_RECLAIM: u32 = 4;
    pub const wq_misc_consts_WORK_CPU_UNBOUND: i32 = -1;
    pub type mutex = u8;
    pub type work_struct = u8;
    pub type workqueue_struct = u8;
    pub type inode = u8;
    pub struct delayed_work {
        pub work: work_struct,
        pub timer: u8,
    }
    pub static mut __this_module: u8 = 0;
    pub struct file {
        pub private_data: *mut c_void,
    }
    pub struct file_operations {
        pub owner: *mut u8,
        pub open: Option<unsafe extern "C" fn(*mut inode, *mut file) -> i32>,
        pub release: Option<unsafe extern "C" fn(*mut inode, *mut file) -> i32>,
        pub unlocked_ioctl: Option<unsafe extern "C" fn(*mut file, u32, c_ulong) -> c_long>,
        pub compat_ioctl: Option<unsafe extern "C" fn(*mut file, u32, c_ulong) -> c_long>,
        pub other: usize,
    }
    pub struct miscdevice {
        pub minor: i32,
        pub name: *const i8,
        pub fops: *const file_operations,
        pub mode: u32,
        pub other: usize,
    }
    pub fn __module_get(_: *mut u8) {
        PINS.fetch_add(1, SeqCst);
    }
    pub fn module_put(_: *mut u8) {
        PINS.fetch_sub(1, SeqCst);
    }
    pub fn __kmalloc_noprof(n: usize, _: u32) -> *mut c_void {
        if fail(20) {
            return ptr::null_mut();
        }
        assert!(n <= 65536);
        LIVE.fetch_add(1, SeqCst);
        Box::into_raw(Box::new([0u64; 8192])).cast()
    }
    pub unsafe fn kfree(p: *mut c_void) {
        if !p.is_null() {
            LIVE.fetch_sub(1, SeqCst);
            unsafe { drop(Box::from_raw(p.cast::<[u64; 8192]>())) };
        }
    }
    pub fn mutex_unlock(p: *mut u8) {
        assert_eq!(unsafe { p.replace(0) }, 1);
        HELD.fetch_sub(1, SeqCst);
    }
    pub fn mutex_lock(p: *mut u8) {
        assert_eq!(unsafe { p.replace(1) }, 0);
        HELD.fetch_add(1, SeqCst);
    }
    pub fn mutex_lock_interruptible(p: *mut u8) -> i32 {
        if fail(21) || (fail(22) && HELD.load(SeqCst) == 1) {
            return 1;
        }
        mutex_lock(p);
        0
    }
    pub fn mutex_destroy(p: *mut u8) {
        assert_eq!(unsafe { *p }, 0);
    }
    pub fn __mutex_init(p: *mut u8, _: *const i8, _: *const u8) {
        unsafe { *p = 0 }
    }
    pub fn init_work_with_key(
        _: *mut u8,
        _: Option<unsafe extern "C" fn(*mut u8)>,
        _: bool,
        _: *const i8,
        _: *const u8,
    ) {
    }
    pub fn timer_init_key(_: *mut u8, _: Option<fn()>, _: u32, _: *const i8, _: *const u8) {}
    pub fn delayed_work_timer_fn() {}
    pub fn alloc_workqueue_noprof(_: *const i8, flags: u32, n: i32) -> *mut u8 {
        assert_eq!((flags, n), (7, 1));
        if stage(3) != 0 {
            ptr::null_mut()
        } else {
            ptr::dangling_mut()
        }
    }
    pub fn destroy_workqueue(_: *mut u8) {
        stage(-3);
    }
    pub fn queue_delayed_work_on(_: i32, _: *mut u8, w: *mut delayed_work, _: u64) -> bool {
        unsafe { LAST = &raw mut (*w).work };
        true
    }
    pub fn __msecs_to_jiffies(n: u64) -> u64 {
        n
    }
    pub fn __printk_ratelimit(_: *const i8) -> i32 {
        0
    }
    pub fn msleep(_: u32) {
        panic!()
    }
    pub fn nonseekable_open(_: *mut u8, _: *mut file) -> i32 {
        0
    }
    pub fn misc_register(p: *mut miscdevice) -> i32 {
        assert_eq!(unsafe { (*p).mode }, 0o600);
        assert_eq!(unsafe { (*p).fops }, &raw const FOPS);
        stage(9)
    }
    pub fn misc_deregister(_: *mut miscdevice) {
        stage(-9);
    }
    pub unsafe fn copy_from_user(dst: *mut c_void, src: *const c_void, n: usize) -> usize {
        assert_eq!(HELD.load(SeqCst), 0);
        if src.is_null() || (fail(23) && n == 4) {
            return n;
        }
        unsafe { ptr::copy_nonoverlapping(src, dst, n) };
        0
    }
    pub unsafe fn copy_to_user(dst: *mut c_void, src: *const c_void, n: usize) -> usize {
        if fail(24) || (fail(25) && n == 4) {
            return n;
        }
        unsafe { copy_from_user(dst, src, n) }
    }
}
fn nv_rs_protocol_version() -> u32 {
    3
}
fn nv_rs_gpu_capabilities() -> u64 {
    u64::from(fail(10))
}
fn nv_rs_state_align() -> usize {
    if fail(11) {
        64
    } else {
        8
    }
}
fn nv_rs_device_size() -> usize {
    if fail(12) {
        NESTED_MAX + 1
    } else {
        256
    }
}
fn nv_rs_file_size() -> usize {
    if fail(13) {
        65537
    } else {
        128
    }
}
fn nv_rs_gpu_owner_init_globals() {}
fn nv_rs_event_selftest() -> i32 {
    stage(1)
}
fn nv_rs_device_init(_: *mut c_void) -> i32 {
    stage(2)
}
fn nv_rs_event_workqueue_init() -> i32 {
    stage(4)
}
fn nv_rs_event_workqueue_destroy() {
    stage(-4);
}
fn nv_rs_software_manager_lock_init() {}
fn nv_rs_software_manager_init() -> i32 {
    stage(5)
}
fn nv_rs_software_manager_shutdown() -> i32 {
    stage(-5)
}
fn nv_rs_hwmon_init() {}
fn nv_rs_rmapi_node_init() -> i32 {
    stage(6)
}
fn nv_rs_rmapi_node_exit() {
    stage(-6);
}
fn nv_rs_uvm_node_init() -> i32 {
    stage(7)
}
fn nv_rs_uvm_node_exit() {
    stage(-7);
}
fn nv_rs_pci_driver_register() -> i32 {
    stage(8)
}
fn nv_rs_pci_driver_unregister() {
    stage(-8);
}
fn nv_rs_gpu_module_init_commit() {
    stage(14);
}
fn nv_rs_vram_export_init() {}
fn nv_rs_vram_export_flush() {}
fn nv_rs_file_open(_: *mut c_void, _: *mut c_void) -> i32 {
    stage(15)
}
fn nv_rs_file_close(_: *mut c_void, _: *mut c_void) -> i32 {
    stage(16)
}
fn nv_rs_nested_copy_error(_: u32, _: *mut u8, _: usize, out: bool) -> i32 {
    if out {
        -73
    } else {
        -72
    }
}
fn nv_rs_nested_plan(_: u32, _: *const u8, _: usize, p: *mut u64, n: *mut usize) -> i32 {
    unsafe {
        *p = (&raw mut NESTED).expose_provenance() as u64;
        *n = if fail(27) { NESTED_MAX + 1 } else { 4 }
    };
    if fail(28) {
        -75
    } else {
        0
    }
}
fn nv_rs_rm_preflight(_: *mut c_void, _: *mut c_void, _: u32, _: *mut u8, _: usize) -> i32 {
    assert_eq!(HELD.load(SeqCst), 2);
    if fail(29) {
        1
    } else {
        stage(30)
    }
}
fn nv_rs_rm_ioctl(
    _: *mut c_void,
    _: *mut c_void,
    _: u32,
    _: *mut u8,
    _: usize,
    p: *mut u8,
    n: usize,
) -> i32 {
    assert_eq!(HELD.load(SeqCst), 2);
    assert_eq!(n, 4);
    unsafe { *p = 99 };
    0
}
fn nv_rs_ioctl(_: *mut c_void, _: *mut c_void, _: u32, p: *mut u8, _: usize) -> i32 {
    assert_eq!(HELD.load(SeqCst), 2);
    unsafe { *p = 123 };
    -22
}
fn main() {
    unsafe {
        for n in 1..=13 {
            FAIL.store(n, SeqCst);
            LOG.lock().unwrap().clear();
            let expected = match n {
                3 => -12,
                10.. => -22,
                _ => -(n as i32),
            };
            assert_eq!(init_module(), expected);
            assert_eq!(LIVE.load(SeqCst), 0);
            let unwind: Vec<_> = LOG
                .lock()
                .unwrap()
                .iter()
                .copied()
                .filter(|&x| x < 0)
                .collect();
            let start = if n == 5 {
                6
            } else if n > 9 {
                0
            } else {
                n
            };
            assert_eq!(
                unwind,
                (3..start).rev().map(|v| -(v as i32)).collect::<Vec<_>>()
            );
        }
        FAIL.store(0, SeqCst);
        assert_eq!(init_module(), 0);
        let mut file = bindings::file {
            private_data: ptr::null_mut(),
        };
        let inode = ptr::null_mut();
        assert_eq!(ioctl(&mut file, 0, 0), -77);
        for n in [20, 15, 0] {
            FAIL.store(n, SeqCst);
            assert_eq!(
                open(inode, &mut file),
                if n == 20 { -12 } else { -(n as i32) }
            );
        }
        let mut data = [0u8; 8];
        let p = data.as_mut_ptr().expose_provenance() as c_ulong;
        assert_eq!(ioctl(&mut file, 0, 0), -25);
        assert_eq!(ioctl(&mut file, 0xc008462b, 0), -14);
        assert_eq!(ioctl(&mut file, 0xc0084601, p), -22);
        assert_eq!(data[0], 123);
        for (n, rc) in [
            (20, -12),
            (21, -512),
            (22, -512),
            (23, -72),
            (24, -14),
            (25, -73),
            (27, -12),
            (28, -72),
            (29, 0),
            (30, -30),
            (0, 0),
        ] {
            FAIL.store(n, SeqCst);
            assert_eq!(ioctl(&mut file, 0xc008462b, p), rc);
            assert_eq!(HELD.load(SeqCst), 0);
            assert_eq!(LIVE.load(SeqCst), 3);
        }
        assert_eq!(NESTED as u32, 99);
        FAIL.store(16, SeqCst);
        assert_eq!(release(inode, &mut file), -16);
        assert!(file.private_data.is_null());
        assert_eq!(PINS.load(SeqCst), 1);
        close_worker(LAST);
        FAIL.store(0, SeqCst);
        close_worker(LAST);
        assert_eq!(PINS.load(SeqCst), 0);
        assert_eq!(release(inode, &mut file), 0);
        cleanup_module();
        assert_eq!(LIVE.load(SeqCst), 0);
    }
}
