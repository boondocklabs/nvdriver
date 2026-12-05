// SPDX-License-Identifier: MIT

//! Host boot registers, operation locks, and storage failures for device software.

use std::{
    cell::RefCell,
    ffi::c_void,
    ptr,
    sync::{Mutex, MutexGuard},
};

unsafe extern "C" {
    fn fixture_base_pci_read32(pci: *mut c_void, offset: u64, value: *mut u32) -> i32;
    fn fixture_pci_is_removed(pci: *const c_void) -> bool;
    fn fixture_base_cpu_alloc(bytes: usize) -> *mut c_void;
    fn fixture_base_cpu_free(pointer: *mut c_void) -> i32;
}

#[derive(Default)]
struct Calls {
    calls: u32,
    fail_at: u32,
}

impl Calls {
    const fn new(fail_at: u32) -> Self {
        Self { calls: 0, fail_at }
    }

    fn fails(&mut self) -> bool {
        self.calls = self.calls.wrapping_add(1);
        self.fail_at != 0 && self.calls == self.fail_at
    }
}

static ALLOC: Mutex<Calls> = Mutex::new(Calls::new(0));
static FREE: Mutex<Calls> = Mutex::new(Calls::new(0));

#[unsafe(no_mangle)]
extern "C" fn fixture_cpu_alloc_at(at: u32) {
    *ALLOC.lock().unwrap() = Calls::new(at);
}

#[unsafe(no_mangle)]
extern "C" fn fixture_cpu_free_at(at: u32) {
    *FREE.lock().unwrap() = Calls::new(at);
}

#[unsafe(no_mangle)]
extern "C" fn fixture_cpu_alloc_calls() -> u32 {
    ALLOC.lock().unwrap().calls
}

#[unsafe(no_mangle)]
extern "C" fn nv_rs_clock_store_process_context() -> bool {
    true
}

#[unsafe(no_mangle)]
extern "C" fn nv_rs_clock_store_alloc(bytes: usize) -> *mut c_void {
    if ALLOC.lock().unwrap().fails() {
        return ptr::null_mut();
    }
    unsafe { fixture_base_cpu_alloc(bytes) }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn nv_rs_clock_store_free(pointer: *mut c_void) -> i32 {
    if FREE.lock().unwrap().fails() {
        return -11;
    }
    unsafe { fixture_base_cpu_free(pointer) }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn nv_rs_pci_bar0_info(
    pci: *mut c_void,
    mapped: *mut u64,
    physical: *mut u64,
    bytes: *mut u64,
) -> i32 {
    if pci.is_null() || unsafe { fixture_pci_is_removed(pci) } {
        return -19;
    }
    unsafe {
        mapped.write(pci.addr() as u64);
        physical.write(0x80000000);
        bytes.write(0x1000000);
    }
    0
}

type Held = (usize, MutexGuard<'static, ()>);

thread_local! {
    static OPERATIONS: RefCell<Vec<Held>> = const { RefCell::new(Vec::new()) };
}

#[unsafe(no_mangle)]
extern "C" fn fixture_operation_create() -> *mut c_void {
    Box::into_raw(Box::new(Mutex::new(()))).cast()
}

#[unsafe(no_mangle)]
unsafe extern "C" fn fixture_operation_lock(pointer: *mut c_void) -> i32 {
    let address = pointer.addr();
    if OPERATIONS.with(|held| held.borrow().iter().any(|(id, _)| *id == address)) {
        return -35;
    }
    // The fixture retains its separately allocated operation lock through
    // every call and releases all guards before destroying it.
    let lock = unsafe { &*pointer.cast::<Mutex<()>>() };
    let guard = lock.lock().unwrap();
    OPERATIONS.with(|held| held.borrow_mut().push((address, guard)));
    0
}

#[unsafe(no_mangle)]
extern "C" fn fixture_operation_unlock(pointer: *mut c_void) {
    OPERATIONS.with(|held| {
        let mut held = held.borrow_mut();
        let index = held
            .iter()
            .position(|(id, _)| *id == pointer.addr())
            .unwrap();
        drop(held.swap_remove(index));
    });
}

#[unsafe(no_mangle)]
unsafe extern "C" fn fixture_operation_destroy(pointer: *mut c_void) {
    unsafe { drop(Box::from_raw(pointer.cast::<Mutex<()>>())) };
}

struct Boot {
    straps: u32,
    fail_at: u32,
    reads: u32,
    trace: [u64; 8],
}

static BOOT: Mutex<Boot> = Mutex::new(Boot {
    straps: 0,
    fail_at: 0,
    reads: 0,
    trace: [0; 8],
});

#[unsafe(no_mangle)]
extern "C" fn fixture_boot_config(value: u32, fail_at: u32) {
    let mut boot = BOOT.lock().unwrap();
    boot.straps = value;
    boot.fail_at = fail_at;
    boot.reads = 0;
}

#[unsafe(no_mangle)]
extern "C" fn fixture_boot_reads() -> u32 {
    BOOT.lock().unwrap().reads
}

#[unsafe(no_mangle)]
extern "C" fn fixture_boot_offset(index: u32) -> u64 {
    let boot = BOOT.lock().unwrap();
    assert!(index < boot.reads);
    boot.trace[index as usize]
}

#[unsafe(no_mangle)]
unsafe extern "C" fn nv_rs_pci_read32(pci: *mut c_void, offset: u64, value: *mut u32) -> i32 {
    if unsafe { fixture_pci_is_removed(pci) } {
        return -19;
    }
    if !matches!(offset, 0 | 4 | 0xa00 | 0x8f020) {
        return unsafe { fixture_base_pci_read32(pci, offset, value) };
    }
    let mut boot = BOOT.lock().unwrap();
    let index = boot.reads as usize % boot.trace.len();
    boot.trace[index] = offset;
    boot.reads = boot.reads.wrapping_add(1);
    if boot.reads == boot.fail_at {
        return -5;
    }
    let word = match offset {
        0 => 0x140000a1,
        4 => boot.straps,
        0xa00 => 0x14000000,
        _ => 0x1000,
    };
    unsafe { value.write(word) };
    0
}
