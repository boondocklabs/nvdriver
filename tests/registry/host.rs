// SPDX-License-Identifier: MIT

//! Host allocation and context controls for the production registry adapter.

use std::{
    alloc::{alloc as allocate, dealloc, Layout},
    collections::HashMap,
    ffi::{c_char, CStr},
    ptr::{self, NonNull},
    sync::{
        atomic::{AtomicPtr, AtomicU8, Ordering},
        LazyLock, Mutex,
    },
};

pub(super) const EINVAL: i32 = -22;
pub(super) const ENOMEM: i32 = -12;
pub(super) const EWOULDBLOCK: i32 = -11;

#[derive(Default)]
struct Allocations {
    live: HashMap<usize, Layout>,
    attempts: u32,
    fail_at: u32,
}

static ALLOCATIONS: LazyLock<Mutex<Allocations>> =
    LazyLock::new(|| Mutex::new(Allocations::default()));
static OPTIONS: AtomicPtr<c_char> = AtomicPtr::new(ptr::null_mut());
static PROCESS_OVERRIDE: AtomicU8 = AtomicU8::new(0);

unsafe extern "C" {
    fn nv_rs_clock_store_process_context() -> bool;
}

pub(crate) fn set_options(options: Option<&'static CStr>) {
    let ptr = options.map_or(ptr::null_mut(), |text| text.as_ptr().cast_mut());
    OPTIONS.store(ptr, Ordering::Relaxed);
}

pub(super) fn options() -> *const c_char {
    OPTIONS.load(Ordering::Relaxed)
}

pub(crate) fn override_process(process: bool) {
    PROCESS_OVERRIDE.store(if process { 2 } else { 1 }, Ordering::Relaxed);
}

pub(super) fn process_context() -> bool {
    match PROCESS_OVERRIDE.load(Ordering::Relaxed) {
        1 => false,
        2 => true,
        _ => unsafe { nv_rs_clock_store_process_context() },
    }
}

pub(crate) fn fail_at(attempt: u32) {
    let mut allocations = ALLOCATIONS.lock().unwrap();
    allocations.attempts = 0;
    allocations.fail_at = attempt;
}

pub(crate) fn live() -> u32 {
    u32::try_from(ALLOCATIONS.lock().unwrap().live.len()).unwrap()
}

pub(super) fn alloc(layout: Layout) -> Option<NonNull<u8>> {
    let mut allocations = ALLOCATIONS.lock().unwrap();
    allocations.attempts = allocations.attempts.wrapping_add(1);
    if allocations.fail_at != 0 && allocations.attempts == allocations.fail_at {
        return None;
    }
    // The registry requests nonzero sizes and writes each allocation before reading it.
    let storage = NonNull::new(unsafe { allocate(layout) })?;
    assert!(allocations
        .live
        .insert(storage.as_ptr().addr(), layout)
        .is_none());
    Some(storage)
}

pub(super) unsafe fn free(storage: *mut u8) {
    if !storage.is_null() {
        let layout = ALLOCATIONS
            .lock()
            .unwrap()
            .live
            .remove(&storage.addr())
            .unwrap();
        unsafe { dealloc(storage, layout) };
    }
}

pub(super) unsafe fn duplicate(key: *const c_char) -> *mut u8 {
    let bytes = unsafe { CStr::from_ptr(key) }.to_bytes_with_nul();
    let Some(dst) = alloc(Layout::array::<u8>(bytes.len()).unwrap()) else {
        return ptr::null_mut();
    };
    unsafe { ptr::copy_nonoverlapping(bytes.as_ptr(), dst.as_ptr(), bytes.len()) };
    dst.as_ptr()
}

pub(super) unsafe fn key_matches(left: *const c_char, right: *const c_char) -> bool {
    let left = unsafe { CStr::from_ptr(left) }.to_bytes();
    let right = unsafe { CStr::from_ptr(right) }.to_bytes();
    left.eq_ignore_ascii_case(right)
}
