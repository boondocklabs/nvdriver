// SPDX-License-Identifier: MIT

//! Faultable zeroed CPU storage shared by the host DMA suites.

use std::{
    alloc::{alloc_zeroed, dealloc, Layout},
    collections::HashMap,
    ffi::c_void,
    ptr,
    sync::{
        atomic::{AtomicBool, Ordering},
        LazyLock, Mutex,
    },
};

#[derive(Default)]
struct State {
    live: HashMap<usize, Layout>,
    fail_alloc: bool,
    fail_free: u32,
}

static STORAGE: LazyLock<Mutex<State>> = LazyLock::new(|| Mutex::new(State::default()));
static PROCESS: AtomicBool = AtomicBool::new(true);

#[unsafe(no_mangle)]
extern "C" fn fixture_fault_cpu_fail_alloc(fail: bool) {
    STORAGE.lock().unwrap().fail_alloc = fail;
}

#[unsafe(no_mangle)]
extern "C" fn fixture_fault_cpu_fail_free(count: u32) {
    STORAGE.lock().unwrap().fail_free = count;
}

#[unsafe(no_mangle)]
extern "C" fn fixture_fault_cpu_live() -> u32 {
    STORAGE.lock().unwrap().live.len() as u32
}

#[cfg_attr(
    nv_rs_mock_cpu_override,
    unsafe(export_name = "fixture_base_cpu_alloc")
)]
#[cfg_attr(not(nv_rs_mock_cpu_override), unsafe(no_mangle))]
extern "C" fn nv_rs_clock_store_alloc(bytes: usize) -> *mut c_void {
    let mut state = STORAGE.lock().unwrap();
    if state.fail_alloc {
        return ptr::null_mut();
    }
    let Ok(layout) = Layout::from_size_align(bytes.max(1), 16) else {
        return ptr::null_mut();
    };
    let allocation = unsafe { alloc_zeroed(layout) };
    if !allocation.is_null() {
        assert!(state.live.insert(allocation.addr(), layout).is_none());
    }
    allocation.cast()
}

#[cfg_attr(nv_rs_mock_cpu_override, unsafe(export_name = "fixture_base_cpu_free"))]
#[cfg_attr(not(nv_rs_mock_cpu_override), unsafe(no_mangle))]
unsafe extern "C" fn nv_rs_clock_store_free(pointer: *mut c_void) -> i32 {
    let mut state = STORAGE.lock().unwrap();
    if state.fail_free != 0 {
        state.fail_free -= 1;
        return -11;
    }
    if !pointer.is_null() {
        let layout = state.live.remove(&pointer.addr()).unwrap();
        unsafe { dealloc(pointer.cast(), layout) };
    }
    0
}

#[unsafe(no_mangle)]
extern "C" fn fixture_event_process(allowed: bool) {
    PROCESS.store(allowed, Ordering::Relaxed);
}

#[cfg_attr(
    nv_rs_mock_cpu_override,
    unsafe(export_name = "fixture_base_cpu_process")
)]
#[cfg_attr(not(nv_rs_mock_cpu_override), unsafe(no_mangle))]
extern "C" fn nv_rs_clock_store_process_context() -> bool {
    PROCESS.load(Ordering::Relaxed)
}
