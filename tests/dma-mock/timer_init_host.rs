// SPDX-License-Identifier: MIT

//! Record the timer bootstrap MMIO sequence against a host PCI handle.

use std::{ffi::c_void, sync::Mutex};

struct State {
    control: u32,
    reads: u32,
    writes: usize,
    fail_at: usize,
    log: [(u32, u32); 2],
}

impl State {
    const fn new(fail_at: u32, control: u32) -> Self {
        Self {
            control,
            reads: 0,
            writes: 0,
            fail_at: fail_at as usize,
            log: [(0, 0); 2],
        }
    }
}

static STATE: Mutex<State> = Mutex::new(State::new(0, 0));

unsafe extern "C" {
    fn fixture_pci_is_removed(pci: *mut c_void) -> bool;
}

pub(crate) fn reset(fail_at: u32, control: u32) {
    *STATE.lock().unwrap() = State::new(fail_at, control);
}

pub(crate) fn accesses() -> u32 {
    let state = STATE.lock().unwrap();
    state.reads + state.writes as u32
}

pub(crate) fn offset(index: u32) -> u32 {
    STATE.lock().unwrap().log[index as usize].0
}

pub(crate) fn value(index: u32) -> u32 {
    STATE.lock().unwrap().log[index as usize].1
}

#[unsafe(no_mangle)]
unsafe extern "C" fn nv_rs_clock_system_time(seconds: *mut u32, microseconds: *mut u32) {
    unsafe {
        seconds.write(7);
        microseconds.write(8);
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn nv_rs_pci_read32(pci: *mut c_void, offset: u64, value: *mut u32) -> i32 {
    let mut state = STATE.lock().unwrap();
    state.reads += 1;
    if unsafe { fixture_pci_is_removed(pci) } {
        return -19;
    }
    assert!(matches!(offset, 0x9430 | 0x9100 | 0x9140));
    unsafe { value.write(state.control) };
    0
}

#[unsafe(no_mangle)]
unsafe extern "C" fn nv_rs_pci_write32(pci: *mut c_void, offset: u64, value: u32) -> i32 {
    if unsafe { fixture_pci_is_removed(pci) } {
        return -19;
    }
    let mut state = STATE.lock().unwrap();
    let index = state.writes;
    state.log[index] = (offset as u32, value);
    state.writes += 1;
    if state.writes == state.fail_at {
        return -5;
    }
    if offset == 0x9140 {
        state.control = value;
    }
    0
}
