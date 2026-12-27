#![allow(non_upper_case_globals, non_camel_case_types, dead_code, unused_unsafe)]
extern crate self as kernel;
use std::{
    ffi::c_void,
    pin::Pin,
    ptr,
    sync::atomic::{AtomicPtr, AtomicUsize, Ordering, Ordering::SeqCst},
};
const GFP_KERNEL: u32 = 1;
const GFP_ATOMIC: u32 = 2;
static FAIL: AtomicUsize = AtomicUsize::new(0);
static LOCKS: AtomicUsize = AtomicUsize::new(0);
static QUEUES: AtomicUsize = AtomicUsize::new(0);
static CURRENT: AtomicPtr<bindings::work_struct> = AtomicPtr::new(ptr::null_mut());
static PENDING: AtomicPtr<bindings::work_struct> = AtomicPtr::new(ptr::null_mut());
static LAST: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());
static CALLS: AtomicUsize = AtomicUsize::new(0);

struct Mutex<T>(std::sync::Mutex<T>);
impl<T> Mutex<T> {
    fn lock(&self) -> std::sync::MutexGuard<'_, T> {
        self.0.lock().unwrap()
    }
}
#[repr(transparent)]
struct Opaque<T>(std::cell::UnsafeCell<std::mem::MaybeUninit<T>>);
impl<T> Opaque<T> {
    fn uninit() -> Self {
        Self(std::cell::UnsafeCell::new(std::mem::MaybeUninit::uninit()))
    }
    fn get(&self) -> *mut T {
        self.0.get().cast()
    }
    fn ffi_init(f: impl FnOnce(*mut T)) -> Self {
        let result = Self::uninit();
        f(result.get());
        result
    }
}
macro_rules! pin_init {
    (Domain {$queue:ident, controls <- $controls:expr, drained <- $drained:expr,}) => {
        Domain {
            queue: $queue,
            controls: $controls,
            drained: $drained,
        }
    };
}
macro_rules! new_mutex {
    ($value:expr) => {
        Mutex(std::sync::Mutex::new($value))
    };
}
macro_rules! static_lock_class {
    () => {
        &[0u8]
    };
}
macro_rules! container_of {
    ($p:expr,$ty:ty,$field:ident) => {
        $p.wrapping_byte_sub(std::mem::offset_of!($ty, $field))
            .cast::<$ty>()
    };
}
pub(crate) use container_of;
struct KBox;
impl KBox {
    fn new<T>(v: T, flags: u32) -> Result<Box<T>, ()> {
        if FAIL.load(SeqCst) == flags as usize {
            Err(())
        } else {
            Ok(Box::new(v))
        }
    }
    fn pin_init<T>(v: T, flags: u32) -> Result<Pin<Box<T>>, ()> {
        Self::new(v, flags).map(Box::into_pin)
    }
    fn into_raw<T>(v: Box<T>) -> *mut T {
        Box::into_raw(v)
    }
    unsafe fn from_raw<T>(p: *mut T) -> Box<T> {
        unsafe { Box::from_raw(p) }
    }
}
fn nv_rs_clock_store_process_context() -> bool {
    FAIL.load(SeqCst) != 3
}
fn nv_rs_thread_lock_create() -> *mut c_void {
    if FAIL.load(SeqCst) == 4 {
        return ptr::null_mut();
    }
    LOCKS.fetch_add(1, SeqCst);
    ptr::dangling_mut()
}
fn nv_rs_thread_lock_destroy(_: *mut c_void) {
    LOCKS.fetch_sub(1, SeqCst);
}
fn nv_rs_thread_lock(_: *mut c_void) -> u64 {
    1
}
fn nv_rs_thread_unlock(_: *mut c_void, f: u64) {
    assert_eq!(f, 1)
}
mod bindings {
    use super::*;
    pub const EINVAL: i32 = 22;
    pub const EBUSY: i32 = 16;
    pub const EIO: i32 = 5;
    pub const ENOMEM: i32 = 12;
    pub const EDEADLK: i32 = 35;
    pub const EWOULDBLOCK: i32 = 11;
    pub const EALREADY: i32 = 114;
    pub const wq_flags_WQ_UNBOUND: u32 = 1;
    pub const wq_flags___WQ_ORDERED: u32 = 2;
    pub const wq_flags_WQ_MEM_RECLAIM: u32 = 4;
    pub const wq_misc_consts_WORK_CPU_UNBOUND: i32 = -1;
    pub struct workqueue_struct;
    pub struct work_struct {
        pub func: Option<unsafe extern "C" fn(*mut work_struct)>,
    }
    pub type completion = bool;
    pub fn init_completion(p: *mut bool) {
        unsafe { *p = false };
    }
    pub fn complete(p: *mut bool) {
        unsafe { *p = true };
    }
    pub fn wait_for_completion(p: *mut bool) {
        // A closing owner runs after shutdown has withdrawn the domain.
        assert!(DOMAIN.load(SeqCst).is_null());
        unsafe {
            assert!(!*p);
            assert_eq!(nv_rs_event_work_close(LAST.load(SeqCst)), 0);
            assert!(*p);
        }
    }
    pub fn alloc_workqueue_noprof(_: *const i8, flags: u32, n: u32) -> *mut workqueue_struct {
        assert_eq!((flags, n), (7, 1));
        if FAIL.load(SeqCst) == 5 {
            return ptr::null_mut();
        }
        QUEUES.fetch_add(1, SeqCst);
        ptr::dangling_mut()
    }
    pub fn destroy_workqueue(_: *mut workqueue_struct) {
        QUEUES.fetch_sub(1, SeqCst);
    }
    pub fn init_work_with_key(
        w: *mut work_struct,
        func: Option<unsafe extern "C" fn(*mut work_struct)>,
        _: bool,
        _: *const i8,
        _: *const u8,
    ) {
        unsafe { w.write(work_struct { func }) }
    }
    pub fn queue_work_on(_: i32, _: *mut workqueue_struct, w: *mut work_struct) -> bool {
        if FAIL.load(SeqCst) == 6 {
            return false;
        }
        assert!(PENDING.swap(w, SeqCst).is_null());
        true
    }
    pub fn current_work() -> *mut work_struct {
        CURRENT.load(SeqCst)
    }
    pub fn __flush_workqueue(_: *mut workqueue_struct) {
        if FAIL.load(SeqCst) == 7 {
            return;
        }
        let w = PENDING.swap(ptr::null_mut(), SeqCst);
        if !w.is_null() {
            CURRENT.store(w, SeqCst);
            unsafe { (*w).func.unwrap()(w) };
            CURRENT.store(ptr::null_mut(), SeqCst);
        }
    }
}
unsafe extern "C" fn callback(payload: *mut c_void) {
    assert_eq!(payload.addr(), 99);
    assert_eq!(unsafe { nv_rs_event_work_close(LAST.load(SeqCst)) }, -35);
    CALLS.fetch_add(1, SeqCst);
}
fn main() {
    unsafe {
        let mut owner = ptr::null_mut();
        let payload = ptr::without_provenance_mut(99);
        for failure in [1, 5] {
            FAIL.store(failure, SeqCst);
            assert_eq!(nv_rs_event_workqueue_init(), -12);
            assert_eq!(QUEUES.load(SeqCst), 0);
        }
        FAIL.store(0, SeqCst);
        assert_eq!(nv_rs_event_workqueue_init(), 0);
        assert_eq!(nv_rs_event_workqueue_init(), -114);
        assert_eq!(nv_rs_event_work_enqueue(owner), -22);
        assert_eq!(nv_rs_event_work_close(owner), -22);
        assert_eq!(nv_rs_event_work_create(None, payload, &mut owner), -22);
        assert_eq!(
            nv_rs_event_work_create(Some(callback), ptr::null_mut(), &mut owner),
            -22
        );
        assert_eq!(
            nv_rs_event_work_create(Some(callback), payload, ptr::null_mut()),
            -22
        );
        for (failure, error) in [(3, -11), (4, -12), (1, -12)] {
            FAIL.store(failure, SeqCst);
            assert_eq!(
                nv_rs_event_work_create(Some(callback), payload, &mut owner),
                error
            );
            assert!(owner.is_null());
            assert_eq!(LOCKS.load(SeqCst), 0);
        }
        FAIL.store(0, SeqCst);
        assert_eq!(
            nv_rs_event_work_create(Some(callback), payload, &mut owner),
            0
        );
        LAST.store(owner, SeqCst);
        for (failure, error) in [(2, -12), (6, -5), (3, 0)] {
            FAIL.store(failure, SeqCst);
            assert_eq!(nv_rs_event_work_enqueue(owner), error);
        }
        assert_eq!(nv_rs_event_work_close(owner), -11);
        FAIL.store(7, SeqCst);
        assert_eq!(nv_rs_event_work_close(owner), -16);
        assert_eq!(nv_rs_event_work_enqueue(owner), -16);
        assert_eq!(LOCKS.load(SeqCst), 1);
        FAIL.store(0, SeqCst);
        nv_rs_event_workqueue_destroy();
        nv_rs_event_workqueue_destroy();
        assert_eq!(CALLS.load(SeqCst), 1);
        assert_eq!(QUEUES.load(SeqCst), 0);
        assert_eq!(LOCKS.load(SeqCst), 0);
    }
}
