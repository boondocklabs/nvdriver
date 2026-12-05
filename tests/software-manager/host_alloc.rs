// SPDX-License-Identifier: MIT

//! Failure injection for software-manager parent allocations and cleanup.

use std::{
    alloc::{alloc_zeroed, dealloc, Layout},
    cell::Cell,
    collections::HashMap,
    ffi::c_void,
    ptr,
    sync::{LazyLock, Mutex},
};

#[derive(Default)]
struct State {
    allocations: HashMap<usize, Layout>,
    alloc_calls: u32,
    free_calls: u32,
    fail_alloc: u32,
    fail_free: u32,
}

static STATE: LazyLock<Mutex<State>> = LazyLock::new(|| Mutex::new(State::default()));
thread_local! {
    static PROCESS: Cell<bool> = const { Cell::new(true) };
}

#[unsafe(no_mangle)]
extern "C" fn nv_rs_clock_store_process_context() -> bool {
    PROCESS.get()
}

#[unsafe(no_mangle)]
extern "C" fn nv_rs_clock_store_alloc(bytes: usize) -> *mut c_void {
    assert!(PROCESS.get() && super::host_lock::held());
    let mut state = STATE.lock().unwrap();
    state.alloc_calls = state.alloc_calls.wrapping_add(1);
    if state.fail_alloc != 0 && state.alloc_calls == state.fail_alloc {
        return ptr::null_mut();
    }
    let Ok(layout) = Layout::from_size_align(bytes.max(1), 16) else {
        return ptr::null_mut();
    };
    // The recorded layout is used unchanged if the allocation succeeds.
    let buffer = unsafe { alloc_zeroed(layout) };
    if !buffer.is_null() {
        assert!(state.allocations.insert(buffer.addr(), layout).is_none());
    }
    buffer.cast()
}

#[unsafe(no_mangle)]
unsafe extern "C" fn nv_rs_clock_store_free(buffer: *mut c_void) -> i32 {
    assert!(PROCESS.get() && super::host_lock::held());
    let mut state = STATE.lock().unwrap();
    state.free_calls = state.free_calls.wrapping_add(1);
    if state.fail_free != 0 && state.free_calls == state.fail_free {
        return -11;
    }
    if !buffer.is_null() {
        let layout = state.allocations.remove(&buffer.addr()).unwrap();
        unsafe { dealloc(buffer.cast(), layout) };
    }
    0
}

pub(crate) fn set_alloc_fail(attempt: u32) {
    let mut state = STATE.lock().unwrap();
    state.alloc_calls = 0;
    state.fail_alloc = attempt;
}

pub(crate) fn set_free_fail(attempt: u32) {
    let mut state = STATE.lock().unwrap();
    state.free_calls = 0;
    state.fail_free = attempt;
}

pub(crate) fn set_process(allowed: bool) {
    PROCESS.set(allowed);
}

pub(crate) fn live() -> u32 {
    u32::try_from(STATE.lock().unwrap().allocations.len()).unwrap()
}
