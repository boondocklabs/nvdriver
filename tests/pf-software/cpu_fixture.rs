// SPDX-License-Identifier: MIT

//! Host allocations and fault injection for the kernel-owned clock-state tests.

use std::{
    alloc::{Layout, alloc_zeroed, dealloc},
    collections::HashMap,
    ffi::c_void,
    ptr,
    sync::{LazyLock, Mutex},
};

struct State {
    process: bool,
    fail_at: u32,
    calls: u32,
    allocations: HashMap<usize, Layout>,
    #[cfg(nv_rs_timeout_fixture)]
    gpu_image: usize,
}

static STATE: LazyLock<Mutex<State>> = LazyLock::new(|| {
    Mutex::new(State {
        process: true,
        fail_at: 0,
        calls: 0,
        allocations: HashMap::new(),
        #[cfg(nv_rs_timeout_fixture)]
        gpu_image: 0,
    })
});

#[unsafe(no_mangle)]
extern "C" fn nv_rs_clock_store_process_context() -> bool {
    STATE.lock().unwrap().process
}

#[unsafe(no_mangle)]
extern "C" fn nv_rs_clock_store_alloc(bytes: usize) -> *mut c_void {
    let mut state = STATE.lock().unwrap();
    assert!(state.process);
    state.calls = state.calls.wrapping_add(1);
    let pointer = if state.calls == state.fail_at {
        ptr::null_mut()
    } else if let Ok(layout) = Layout::from_size_align(bytes.max(1), 16) {
        let pointer = unsafe { alloc_zeroed(layout) };
        if !pointer.is_null() {
            state
                .allocations
                .insert(pointer.expose_provenance(), layout);
        }
        pointer
    } else {
        ptr::null_mut()
    };
    #[cfg(nv_rs_timeout_fixture)]
    if bytes == 0x6e70 {
        state.gpu_image = pointer.expose_provenance();
    }
    pointer.cast()
}

#[unsafe(no_mangle)]
unsafe extern "C" fn nv_rs_clock_store_free(pointer: *mut c_void) -> i32 {
    let mut state = STATE.lock().unwrap();
    if !state.process {
        return -11;
    }
    if !pointer.is_null() {
        let layout = state.allocations.remove(&pointer.addr()).unwrap();
        unsafe { dealloc(pointer.cast(), layout) };
    }
    0
}

#[unsafe(no_mangle)]
extern "C" fn fixture_process(value: bool) {
    STATE.lock().unwrap().process = value;
}

#[unsafe(no_mangle)]
extern "C" fn fixture_failure(value: u32) {
    let mut state = STATE.lock().unwrap();
    state.fail_at = value;
    state.calls = 0;
}

#[unsafe(no_mangle)]
extern "C" fn fixture_live() -> u32 {
    u32::try_from(STATE.lock().unwrap().allocations.len()).unwrap()
}

#[cfg(nv_rs_timeout_fixture)]
#[unsafe(no_mangle)]
extern "C" fn fixture_timeout_word(offset: usize, bytes: usize) -> u64 {
    let state = STATE.lock().unwrap();
    assert!(state.allocations.contains_key(&state.gpu_image));
    assert!(bytes <= 8 && offset.checked_add(bytes).is_some_and(|end| end <= 0x6e70));
    let source = ptr::with_exposed_provenance::<u8>(state.gpu_image);
    let mut sample = [0; 8];
    unsafe { ptr::copy_nonoverlapping(source.add(offset), sample.as_mut_ptr(), bytes) };
    u64::from_ne_bytes(sample)
}
