// SPDX-License-Identifier: MIT
//! CPU-only fixture for the Rust adapters. Only Linux's allocator, locks,
//! task references and timer operations are substituted.
#![allow(non_camel_case_types, non_upper_case_globals, dead_code, unused_unsafe)]
extern crate self as kernel;

use core::{
    alloc::Layout,
    cell::{Cell, RefCell},
    ffi::c_void,
    ptr,
};
use std::collections::HashMap;

#[path = "../../kernel-open/nvidia/clock_store_native.rs"]
mod clock_store_native;
#[path = "../../kernel-open/nvidia/nano_timer_native.rs"]
mod nano_timer_native;
#[path = "../../kernel-open/nvidia/thread_state_native.rs"]
mod thread_state_native;

thread_local! {
    static CONTEXT: Cell<u32> = const {Cell::new(0)};
    static OOM: Cell<bool> = const {Cell::new(false)};
    static ALLOCS: Cell<u32> = const {Cell::new(0)};
    static LIVE: RefCell<HashMap<*const c_void, Layout>> = RefCell::new(HashMap::new());
    static BOXES: Cell<usize> = const {Cell::new(0)};
    static ACTIVE: Cell<bool> = const {Cell::new(false)};
    static OWNER: Cell<*mut c_void> = const {Cell::new(ptr::null_mut())};
    static FIRED: Cell<*mut c_void> = const {Cell::new(ptr::null_mut())};
    static EXPIRES: Cell<u64> = const {Cell::new(0)};
    static CANCELS: Cell<u32> = const {Cell::new(0)};
    static HIGHRES: Cell<*mut bindings::hrtimer> = const {Cell::new(ptr::null_mut())};
    static JIFFY: Cell<*mut bindings::timer_list> = const {Cell::new(ptr::null_mut())};
    static STOP_LOCKED: Cell<bool> = const {Cell::new(false)};
    static IRQ_LOCKED: Cell<bool> = const {Cell::new(false)};
}

mod scheduling_native {
    pub fn nv_rs_os_context() -> u32 {
        super::CONTEXT.get()
    }
}
mod ffi {
    pub use core::ffi::c_ulong;
}

mod alloc {
    use super::*;
    pub mod flags {
        pub const GFP_KERNEL: u32 = 1;
        pub const __GFP_ZERO: u32 = 2;
    }
    pub enum NumaNode {
        NO_NODE,
    }
    pub mod allocator {
        pub struct Kmalloc;
        pub type KVmalloc = Kmalloc;
    }
    pub trait Allocator {
        fn alloc(layout: Layout, flags: u32, node: NumaNode) -> Result<ptr::NonNull<[u8]>, ()>;
    }
    impl Allocator for allocator::Kmalloc {
        fn alloc(layout: Layout, flags: u32, _: NumaNode) -> Result<ptr::NonNull<[u8]>, ()> {
            assert_eq!(flags, flags::GFP_KERNEL | flags::__GFP_ZERO);
            assert_ne!(layout.size(), 0);
            ALLOCS.set(ALLOCS.get() + 1);
            if OOM.get() {
                return Err(());
            }
            // SAFETY: nonempty layout, released once by the mock kfree below.
            let p = ptr::NonNull::new(unsafe { std::alloc::alloc_zeroed(layout) }).ok_or(())?;
            LIVE.with_borrow_mut(|live| assert!(live.insert(p.as_ptr().cast(), layout).is_none()));
            Ok(ptr::NonNull::slice_from_raw_parts(p, layout.size()))
        }
    }
    pub struct KBox<T>(Box<T>);
    impl<T> KBox<T> {
        pub fn new(value: T, flags: u32) -> Result<Self, ()> {
            assert_eq!(flags, flags::GFP_KERNEL);
            if OOM.get() {
                return Err(());
            }
            Ok(Self(Box::new(value)))
        }
        pub fn into_raw(value: Self) -> *mut T {
            BOXES.set(BOXES.get() + 1);
            Box::into_raw(value.0)
        }
        pub unsafe fn from_raw(value: *mut T) -> Self {
            BOXES.set(BOXES.get() - 1);
            // SAFETY: the adapter transfers the pointer produced by into_raw.
            Self(unsafe { Box::from_raw(value) })
        }
    }
    impl<T> std::ops::Deref for KBox<T> {
        type Target = T;
        fn deref(&self) -> &T {
            &self.0
        }
    }
}
mod types {
    use std::{cell::UnsafeCell, mem::MaybeUninit};
    #[repr(transparent)]
    pub struct Opaque<T>(UnsafeCell<MaybeUninit<T>>);
    impl<T> Opaque<T> {
        pub fn uninit() -> Self {
            Self(UnsafeCell::new(MaybeUninit::uninit()))
        }
        pub fn get(&self) -> *mut T {
            self.0.get().cast()
        }
    }
}
#[macro_export]
macro_rules! static_lock_class {
    () => {
        &[0u8]
    };
}
#[macro_export]
macro_rules! container_of {
    ($ptr:expr, $ty:ty, $member:ident) => {
        ($ptr)
            .wrapping_byte_sub(core::mem::offset_of!($ty, $member))
            .cast::<$ty>()
    };
}

mod task {
    use super::*;
    pub struct Task;
    impl Task {
        pub fn current_raw() -> *mut bindings::task_struct {
            bindings::CURRENT.get()
        }
    }
}

mod bindings {
    use super::*;
    pub const EINVAL: i32 = 22;
    pub const ENOMEM: i32 = 12;
    pub const EWOULDBLOCK: i32 = 11;
    pub const EBUSY: i32 = 16;
    pub const PF_KTHREAD: u32 = 0x20_0000;
    pub const PF_EXITING: u32 = 4;

    pub struct task_struct {
        pub flags: u32,
        pub refs: u32,
    }
    thread_local! {pub static CURRENT: Cell<*mut task_struct> = const { Cell::new(ptr::null_mut()) }; }
    pub unsafe fn get_task_struct(task: *mut task_struct) {
        // SAFETY: the current fixture task lives through the paired put.
        unsafe { (*task).refs += 1 };
    }
    pub unsafe fn put_task_struct(task: *mut task_struct) {
        // SAFETY: each retained task carries a reference.
        unsafe { (*task).refs -= 1 };
    }
    pub unsafe fn kfree(p: *const c_void) {
        if !p.is_null() {
            let layout = LIVE.with_borrow_mut(|live| live.remove(&p).unwrap());
            // SAFETY: this pointer and layout came from the mock allocator.
            unsafe { std::alloc::dealloc(p.cast_mut().cast(), layout) };
        }
    }
    pub use kfree as kvfree;
    pub struct spinlock_t(pub bool);
    pub struct mutex;
    pub unsafe fn __spin_lock_init(lock: *mut spinlock_t, _: *const i8, _: *const u8) {
        // SAFETY: the adapter supplies aligned storage it owns exclusively.
        unsafe { lock.write(spinlock_t(true)) };
    }
    pub fn __mutex_init(_: *mut mutex, _: *const i8, _: *const u8) {}
    pub fn mutex_lock(_: *mut mutex) {
        assert!(!STOP_LOCKED.replace(true));
    }
    pub fn mutex_unlock(_: *mut mutex) {
        assert!(STOP_LOCKED.replace(false));
    }
    pub unsafe fn spin_lock(lock: *mut spinlock_t) {
        // SAFETY: the initialized spinlock is retained through unlock.
        assert!(unsafe { (*lock).0 });
        assert!(!IRQ_LOCKED.replace(true));
    }
    pub fn spin_unlock(_: *mut spinlock_t) {
        assert!(IRQ_LOCKED.replace(false));
    }
    pub unsafe fn _raw_spin_lock_irqsave(lock: *mut spinlock_t) -> u64 {
        // SAFETY: same preconditions as the RT spin lock.
        unsafe { spin_lock(lock) };
        0xfeed
    }
    pub fn _raw_spin_unlock_irqrestore(lock: *mut spinlock_t, flags: u64) {
        assert_eq!(flags, 0xfeed);
        spin_unlock(lock);
    }
    pub const CLOCK_MONOTONIC: i32 = 1;
    pub const hrtimer_mode_HRTIMER_MODE_REL: i32 = 1;
    pub static jiffies: u64 = 4000;
    #[repr(i32)]
    pub enum hrtimer_restart {
        HRTIMER_NORESTART,
    }
    pub struct hrtimer(pub unsafe extern "C" fn(*mut Self) -> hrtimer_restart);
    pub struct timer_list(pub unsafe extern "C" fn(*mut Self));
    pub unsafe fn hrtimer_setup(
        t: *mut hrtimer,
        fire: Option<unsafe extern "C" fn(*mut hrtimer) -> hrtimer_restart>,
        clock: i32,
        mode: i32,
    ) {
        assert_eq!(
            (clock, mode),
            (CLOCK_MONOTONIC, hrtimer_mode_HRTIMER_MODE_REL)
        );
        // SAFETY: the adapter embeds this timer in its stable heap owner.
        unsafe { t.write(hrtimer(fire.unwrap())) };
        HIGHRES.set(t);
    }
    pub unsafe fn timer_init_key(
        t: *mut timer_list,
        fire: Option<unsafe extern "C" fn(*mut timer_list)>,
        flags: u32,
        _: *const i8,
        _: *const u8,
    ) {
        assert_eq!(flags, 0);
        // SAFETY: the adapter embeds this timer in its stable heap owner.
        unsafe { t.write(timer_list(fire.unwrap())) };
        JIFFY.set(t);
    }
    pub fn __usecs_to_jiffies(usecs: u32) -> u64 {
        assert_eq!(usecs, 5000);
        u64::from(usecs) / 1000 + 1
    }
    pub fn mod_timer(t: *mut timer_list, expires: u64) {
        assert!(IRQ_LOCKED.get());
        assert_eq!(JIFFY.get(), t);
        EXPIRES.set(expires);
        ACTIVE.set(true);
    }
    pub fn hrtimer_start_range_ns(t: *mut hrtimer, ns: i64, slack: u64, mode: i32) {
        assert!(IRQ_LOCKED.get());
        assert_eq!(HIGHRES.get(), t);
        assert_eq!((slack, mode), (0, hrtimer_mode_HRTIMER_MODE_REL));
        EXPIRES.set(ns as u64);
        ACTIVE.set(true);
    }
    fn cancel() -> i32 {
        assert!(STOP_LOCKED.get() && !IRQ_LOCKED.get());
        CANCELS.set(CANCELS.get() + 1);
        // SAFETY: the synchronous cancellation has not yet freed the owner.
        assert_eq!(
            unsafe { nano_timer_native::nv_rs_nano_start(OWNER.get(), 1) },
            -EBUSY
        );
        i32::from(ACTIVE.replace(false))
    }
    pub fn hrtimer_cancel(t: *mut hrtimer) -> i32 {
        assert_eq!(HIGHRES.get(), t);
        cancel()
    }
    pub fn timer_delete_sync(t: *mut timer_list) -> i32 {
        assert_eq!(JIFFY.get(), t);
        cancel()
    }
}

#[test]
fn thread_state() {
    use thread_state_native::*;
    let mut task = bindings::task_struct { flags: 0, refs: 1 };
    let mut other = bindings::task_struct { flags: 0, refs: 1 };
    bindings::CURRENT.set(&raw mut task);
    // SAFETY: all outputs remain writable, and acquired tasks and allocations
    // are released exactly once before their storage leaves scope.
    unsafe {
        assert!(nv_rs_thread_storage_alloc(0).is_null());
        assert!(nv_rs_thread_storage_alloc(usize::MAX).is_null());
        assert!(nv_rs_thread_task_get(ptr::null_mut()).is_null());
        for mask in 1..16 {
            CONTEXT.set(mask);
            assert!(!nv_rs_thread_process_context());
            assert!(nv_rs_thread_storage_alloc(64).is_null());
            assert!(nv_rs_thread_lock_create().is_null());
            let mut flags = 0xdeadbeef;
            assert!(nv_rs_thread_task_get(&mut flags).is_null());
            assert_eq!(flags, 0xdeadbeef);
            assert_eq!(task.refs, 1);
        }
        assert_eq!(ALLOCS.get(), 0);
        CONTEXT.set(0);
        assert!(nv_rs_thread_process_context());
        OOM.set(true);
        assert!(nv_rs_thread_storage_alloc(64).is_null());
        assert!(nv_rs_thread_lock_create().is_null());
        assert_eq!(ALLOCS.get(), 2);
        OOM.set(false);
        let p = nv_rs_thread_storage_alloc(128);
        assert!(!p.is_null());
        assert_eq!(std::slice::from_raw_parts(p.cast::<u8>(), 128), &[0; 128]);
        nv_rs_thread_storage_free(ptr::null_mut());
        assert_eq!(LIVE.with_borrow(HashMap::len), 1);
        nv_rs_thread_storage_free(p);
        let lock = nv_rs_thread_lock_create();
        assert!(!lock.is_null());
        let saved = nv_rs_thread_lock(lock);
        assert_eq!(saved, if cfg!(CONFIG_PREEMPT_RT) { 0 } else { 0xfeed });
        assert!(IRQ_LOCKED.get());
        nv_rs_thread_unlock(lock, saved);
        assert!(!IRQ_LOCKED.get());
        nv_rs_thread_lock_destroy(lock);
        assert_eq!(LIVE.with_borrow(HashMap::len), 0);
        let k = bindings::PF_KTHREAD;
        let e = bindings::PF_EXITING;
        for (flags, expected) in [(0, 0), (0x1000_0001, 0), (k, 1), (e, 2), (k | e | 0x100, 3)] {
            task.flags = flags;
            let mut out = u32::MAX;
            let p = nv_rs_thread_task_get(&mut out);
            assert_eq!(p, (&raw mut task).cast());
            assert_eq!(out, expected);
            assert!(nv_rs_thread_task_current(p));
            assert!(!nv_rs_thread_task_current((&raw mut other).cast()));
            assert!(!nv_rs_thread_task_current(ptr::null_mut()));
            nv_rs_thread_task_put(ptr::null_mut());
            assert_eq!(task.refs, 2);
            nv_rs_thread_task_put(p);
            assert_eq!(task.refs, 1);
        }
        bindings::CURRENT.set(ptr::null_mut());
    }
}

unsafe extern "C" fn fire(payload: *mut c_void) {
    FIRED.set(payload);
}

#[test]
fn nano_timer() {
    use nano_timer_native::*;
    let nil = ptr::null_mut();
    let mut payload = 5u32;
    let arg = (&raw mut payload).cast::<c_void>();
    // SAFETY: payload and outputs outlive both timers. The mocked Linux
    // callbacks fire synchronously before cancel and deletion.
    unsafe {
        assert!(nv_rs_nano_payload_alloc(0).is_null());
        CONTEXT.set(2);
        assert!(nv_rs_nano_payload_alloc(16).is_null());
        CONTEXT.set(0);
        let p = nv_rs_nano_payload_alloc(32);
        assert!(!p.is_null());
        assert_eq!(std::slice::from_raw_parts(p.cast::<u8>(), 32), &[0; 32]);
        nv_rs_nano_payload_free(p);
        nv_rs_nano_payload_free(nil);
        assert_eq!(LIVE.with_borrow(HashMap::len), 0);
        assert_eq!(nv_rs_nano_create(Some(fire), arg, ptr::null_mut()), -22);
        let mut out = arg;
        assert_eq!(nv_rs_nano_create(None, arg, &mut out), -22);
        assert!(out.is_null());
        out = arg;
        assert_eq!(nv_rs_nano_create(Some(fire), nil, &mut out), -22);
        assert!(out.is_null());
        CONTEXT.set(4);
        out = arg;
        assert_eq!(nv_rs_nano_create(Some(fire), arg, &mut out), -11);
        assert!(out.is_null());
        CONTEXT.set(0);
        OOM.set(true);
        out = arg;
        assert_eq!(nv_rs_nano_create(Some(fire), arg, &mut out), -12);
        assert!(out.is_null());
        OOM.set(false);
        let mut queued = 99;
        assert_eq!(nv_rs_nano_start(nil, 100), -22);
        assert_eq!(nv_rs_nano_cancel(nil, &mut queued), -22);
        assert_eq!(nv_rs_nano_destroy(nil), -22);

        for jiffy in [false, true] {
            CANCELS.set(0);
            let create = if jiffy {
                nv_rs_nano_create_jiffy
            } else {
                nv_rs_nano_create
            };
            assert_eq!(create(Some(fire), arg, &mut out), 0);
            assert_eq!(BOXES.get(), 1);
            assert!(!out.is_null());
            OWNER.set(out);
            assert_eq!(nv_rs_nano_cancel(out, ptr::null_mut()), -22);
            if jiffy {
                assert_eq!(nv_rs_nano_start(out, ((1u64 << 32) + 5000) * 1000 + 999), 0);
                assert_eq!(EXPIRES.get(), 4006);
                let t = JIFFY.get();
                ((*t).0)(t);
            } else {
                for ns in [500000, u64::MAX, 1 << 63] {
                    assert_eq!(nv_rs_nano_start(out, ns), 0);
                    assert_eq!(EXPIRES.get(), ns.min(i64::MAX as u64));
                }
                let t = HIGHRES.get();
                assert!(matches!(
                    ((*t).0)(t),
                    bindings::hrtimer_restart::HRTIMER_NORESTART
                ));
            }
            assert_eq!(FIRED.take(), arg);
            CONTEXT.set(8);
            queued = 99;
            assert_eq!(nv_rs_nano_cancel(out, &mut queued), -11);
            assert_eq!(nv_rs_nano_destroy(out), -11);
            assert_eq!((queued, CANCELS.get(), BOXES.get()), (99, 0, 1));
            CONTEXT.set(0);
            for active in [1, 0] {
                assert_eq!(nv_rs_nano_cancel(out, &mut queued), 0);
                assert_eq!(queued, active);
            }
            assert_eq!(nv_rs_nano_start(out, 5000000), 0);
            assert!(ACTIVE.get());
            assert_eq!(nv_rs_nano_destroy(out), 0);
            assert_eq!((CANCELS.get(), BOXES.get()), (3, 0));
            assert!(!ACTIVE.get() && !STOP_LOCKED.get() && !IRQ_LOCKED.get());
        }
    }
}

#[path = "../../kernel-open/nvidia/rom_native.rs"]
mod rom_native;

#[test]
fn rom_buffer() {
    use rom_native::*;
    assert!(nv_rs_rom_buffer_alloc(0).is_null());
    assert!(nv_rs_rom_buffer_alloc(u32::MAX as usize + 1).is_null());
    assert_eq!(ALLOCS.get(), 0);
    OOM.set(true);
    assert!(nv_rs_rom_buffer_alloc(u32::MAX as usize).is_null());
    assert_eq!(ALLOCS.get(), 1);
    OOM.set(false);
    let buf = nv_rs_rom_buffer_alloc(256);
    assert!(!buf.is_null());
    // SAFETY: the allocation is live and owned by this test.
    unsafe {
        assert_eq!(std::slice::from_raw_parts(buf.cast::<u8>(), 256), &[0; 256]);
        nv_rs_rom_buffer_free(buf);
        nv_rs_rom_buffer_free(ptr::null_mut());
    }
    LIVE.with_borrow(|live| assert!(live.is_empty()));
}

#[test]
fn clock_store() {
    use clock_store_native::*;
    for mask in [1, 2, 4, 8] {
        CONTEXT.set(mask);
        assert!(!nv_rs_clock_store_process_context());
        assert!(nv_rs_clock_store_alloc(32).is_null());
    }
    CONTEXT.set(0);
    assert!(nv_rs_clock_store_process_context());
    assert!(nv_rs_clock_store_alloc(0).is_null());
    assert!(nv_rs_clock_store_alloc(usize::MAX).is_null());
    assert_eq!(ALLOCS.get(), 0);
    OOM.set(true);
    assert!(nv_rs_clock_store_alloc(16).is_null());
    OOM.set(false);
    let buf = nv_rs_clock_store_alloc(128);
    assert!(!buf.is_null());
    // SAFETY: this test owns the buffer until the process-context release.
    unsafe {
        assert_eq!(std::slice::from_raw_parts(buf.cast::<u8>(), 128), &[0; 128]);
        CONTEXT.set(2);
        assert_eq!(nv_rs_clock_store_free(buf), -11);
        CONTEXT.set(0);
        assert_eq!(nv_rs_clock_store_free(buf), 0);
        assert_eq!(nv_rs_clock_store_free(ptr::null_mut()), 0);
    }
    LIVE.with_borrow(|live| assert!(live.is_empty()));
}
