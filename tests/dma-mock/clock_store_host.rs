// SPDX-License-Identifier: MIT

//! Host BAR strap and CPU allocation fixture for clock ownership tests.

use std::{
    alloc::{Layout, alloc_zeroed, dealloc},
    collections::HashMap,
    ffi::c_void,
    ptr,
    sync::{LazyLock, Mutex},
};

struct State {
    reads: u32,
    strap: u32,
    process: bool,
    allocations: HashMap<usize, Layout>,
    fail_after: u32,
}

static STATE: LazyLock<Mutex<State>> = LazyLock::new(|| {
    Mutex::new(State {
        reads: 0,
        strap: 0,
        process: true,
        allocations: HashMap::new(),
        fail_after: 0,
    })
});

unsafe extern "C" {
    fn fixture_pci_is_removed(pci: *mut c_void) -> bool;
    fn fixture_module_pins() -> u32;
}

#[unsafe(no_mangle)]
unsafe extern "C" fn nv_rs_pci_read32(pci: *mut c_void, offset: u64, value: *mut u32) -> i32 {
    if unsafe { fixture_pci_is_removed(pci) } {
        return -19;
    }
    assert_eq!(offset, 0x101000);
    let mut state = STATE.lock().unwrap();
    state.reads += 1;
    unsafe { value.write(state.strap) };
    0
}

#[unsafe(no_mangle)]
extern "C" fn nv_rs_pci_write32(_: *mut c_void, _: u64, _: u32) -> i32 {
    panic!("clock store must never write MMIO");
}

#[unsafe(no_mangle)]
extern "C" fn nv_rs_clock_store_process_context() -> bool {
    STATE.lock().unwrap().process
}

#[unsafe(no_mangle)]
extern "C" fn nv_rs_clock_store_alloc(bytes: usize) -> *mut c_void {
    let mut state = STATE.lock().unwrap();
    if !state.process || bytes == 0 {
        return ptr::null_mut();
    }
    if state.fail_after != 0 {
        state.fail_after -= 1;
        if state.fail_after == 0 {
            return ptr::null_mut();
        }
    }
    assert!(unsafe { fixture_module_pins() } > 0);
    let Ok(layout) = Layout::from_size_align(bytes, 16) else {
        return ptr::null_mut();
    };
    let buffer = unsafe { alloc_zeroed(layout) };
    if !buffer.is_null() {
        assert!(state.allocations.insert(buffer.addr(), layout).is_none());
    }
    buffer.cast()
}

#[unsafe(no_mangle)]
unsafe extern "C" fn nv_rs_clock_store_free(buffer: *mut c_void) -> i32 {
    let mut state = STATE.lock().unwrap();
    if !state.process {
        return -11;
    }
    if !buffer.is_null() {
        assert!(unsafe { fixture_module_pins() } > 0);
        let layout = state.allocations.remove(&buffer.addr()).unwrap();
        unsafe { dealloc(buffer.cast(), layout) };
    }
    0
}

pub(crate) fn reads() -> u32 {
    STATE.lock().unwrap().reads
}

pub(crate) fn allocations() -> usize {
    STATE.lock().unwrap().allocations.len()
}

pub(crate) fn set_process(allowed: bool) {
    STATE.lock().unwrap().process = allowed;
}

pub(crate) fn fail_after(count: u32) {
    STATE.lock().unwrap().fail_after = count;
}

pub(crate) fn reset(strap: u32) {
    let mut state = STATE.lock().unwrap();
    state.reads = 0;
    state.strap = strap;
}
