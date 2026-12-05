// SPDX-License-Identifier: MIT

//! Fault injection for CPU-backed FIFO objects and simulated FIFO registers.

use core::{alloc::Layout, cell::RefCell, ffi::c_void, ptr};
use std::{alloc, collections::HashMap};

struct State {
    process: bool,
    calls: u32,
    fail: u32,
    storage: HashMap<usize, Layout>,
    fifo_capacity: Option<u32>,
    fifo_calls: u32,
    fifo_fail: u32,
    irq_locked: bool,
    acpi_can_sleep: bool,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State {
        process: true,
        calls: 0,
        fail: 0,
        storage: HashMap::new(),
        fifo_capacity: None,
        fifo_calls: 0,
        fifo_fail: 0,
        irq_locked: false,
        acpi_can_sleep: true,
    });
}

pub(super) fn acpi_can_sleep(allowed: bool) {
    STATE.with_borrow_mut(|s| s.acpi_can_sleep = allowed);
}

#[unsafe(no_mangle)]
extern "C" fn nv_rs_clock_store_process_context() -> bool {
    STATE.with_borrow(|s| s.process && s.acpi_can_sleep)
}

#[unsafe(no_mangle)]
extern "C" fn nv_rs_clock_store_alloc(bytes: usize) -> *mut c_void {
    STATE.with_borrow_mut(|s| {
        assert!(s.process);
        s.calls += 1;
        if s.calls == s.fail {
            return ptr::null_mut();
        }
        let layout = Layout::from_size_align(bytes.max(1), 64).unwrap();
        let p = unsafe { alloc::alloc_zeroed(layout) };
        assert!(!p.is_null());
        assert!(s.storage.insert(p.addr(), layout).is_none());
        p.cast()
    })
}

#[unsafe(no_mangle)]
unsafe extern "C" fn nv_rs_clock_store_free(p: *mut c_void) -> i32 {
    STATE.with_borrow_mut(|s| {
        if !s.process {
            return -11;
        }
        if !p.is_null() {
            let layout = s.storage.remove(&p.addr()).unwrap();
            unsafe { alloc::dealloc(p.cast(), layout) };
        }
        0
    })
}

#[unsafe(no_mangle)]
extern "C" fn fixture_process(value: bool) {
    STATE.with_borrow_mut(|s| s.process = value);
}

#[unsafe(no_mangle)]
extern "C" fn fixture_failure(value: u32) {
    STATE.with_borrow_mut(|s| {
        s.fail = value;
        s.calls = 0;
    });
}

#[unsafe(no_mangle)]
extern "C" fn fixture_live() -> u32 {
    STATE.with_borrow(|s| s.storage.len() as u32)
}

unsafe extern "C" {
    fn fixture_base_pci_write32(pci: *mut c_void, offset: u64, value: u32) -> i32;
    fn nv_rs_pci_is_removed(pci: *mut c_void) -> bool;
}

#[unsafe(no_mangle)]
extern "C" fn fixture_fifo_init(capacity: u32, fail: u32) {
    STATE.with_borrow_mut(|s| {
        s.fifo_capacity = Some(capacity);
        s.fifo_calls = 0;
        s.fifo_fail = fail;
    });
}

#[unsafe(no_mangle)]
extern "C" fn fixture_fifo_init_disable() {
    STATE.with_borrow_mut(|s| s.fifo_capacity = None);
}

#[unsafe(no_mangle)]
extern "C" fn fixture_fifo_init_calls() -> u32 {
    STATE.with_borrow(|s| s.fifo_calls)
}

fn fifo_step(pci: *mut c_void) -> Option<Result<u32, i32>> {
    STATE.with_borrow_mut(|s| {
        let value = s.fifo_capacity?;
        if unsafe { nv_rs_pci_is_removed(pci) } {
            return Some(Err(-19));
        }
        s.fifo_calls += 1;
        Some(if s.fifo_calls == s.fifo_fail {
            Err(-5)
        } else {
            Ok(value)
        })
    })
}

#[unsafe(no_mangle)]
unsafe extern "C" fn fixture_fifo_read(pci: *mut c_void, offset: u64, out: *mut u32) -> i32 {
    match fifo_step(pci) {
        None => -38,
        Some(Err(error)) => error,
        Some(Ok(capacity)) => {
            let value = match offset {
                0x2008 => capacity,
                0x88014 => 0xabcdef01,
                0x88018 => 0x12345678,
                _ => 0xa5a5a5a5,
            };
            unsafe { out.write(value) };
            0
        }
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn nv_rs_pci_write32(pci: *mut c_void, offset: u64, value: u32) -> i32 {
    fifo_step(pci).map_or_else(
        || unsafe { fixture_base_pci_write32(pci, offset, value) },
        |step| step.err().unwrap_or(0),
    )
}

#[unsafe(no_mangle)]
extern "C" fn nv_rs_pci_fifo_irq_lock(pci: *mut c_void) -> usize {
    assert!(!pci.is_null());
    STATE.with_borrow_mut(|s| {
        assert!(!s.irq_locked);
        s.irq_locked = true;
    });
    0x51a7
}

#[unsafe(no_mangle)]
extern "C" fn nv_rs_pci_fifo_irq_unlock(pci: *mut c_void, flags: usize) {
    assert!(!pci.is_null());
    assert_eq!(flags, 0x51a7);
    STATE.with_borrow_mut(|s| {
        assert!(s.irq_locked);
        s.irq_locked = false;
    });
}
