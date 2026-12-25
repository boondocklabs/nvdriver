// SPDX-License-Identifier: MIT

//! Host coherent allocation, fault injection, and simulated device writes.

use std::{
    alloc::{alloc, dealloc, Layout},
    ffi::c_void,
    ptr::{self, NonNull},
    sync::{
        atomic::{fence, AtomicU32, Ordering},
        Mutex,
    },
};

struct Allocation {
    cpu: NonNull<u8>,
    layout: Layout,
    address: u64,
}

// Access to these owned allocations in the model is serialized by STATE.
// The adapter separately retains each mapping and serializes CPU access.
unsafe impl Send for Allocation {}

impl Drop for Allocation {
    fn drop(&mut self) {
        unsafe { dealloc(self.cpu.as_ptr(), self.layout) };
    }
}

struct State {
    live: Vec<Allocation>,
    last_cpu: usize,
    allocations: u32,
    frees: u32,
    fail_allocation: bool,
    fail_at: u32,
    override_address: u64,
    advance: bool,
    remove_on_allocate: bool,
    require_operation: bool,
    operation_held: bool,
    leak_reports: u32,
    reported_allocations: u32,
}

static STATE: Mutex<State> = Mutex::new(State {
    live: Vec::new(),
    last_cpu: 0,
    allocations: 0,
    frees: 0,
    fail_allocation: false,
    fail_at: 0,
    override_address: 0,
    advance: false,
    remove_on_allocate: false,
    require_operation: false,
    operation_held: false,
    leak_reports: 0,
    reported_allocations: 0,
});
static DEVICE_BARRIERS: AtomicU32 = AtomicU32::new(0);
static CPU_BARRIERS: AtomicU32 = AtomicU32::new(0);
static FULL_BARRIERS: AtomicU32 = AtomicU32::new(0);

unsafe extern "C" {
    fn fixture_dma_remove_current_pci();
}

#[unsafe(no_mangle)]
unsafe extern "C" fn fixture_dma_alloc(_: *mut c_void, bytes: usize, dma: *mut u64) -> *mut c_void {
    let mut state = STATE.lock().unwrap();
    assert!(!state.require_operation || state.operation_held);
    state.allocations = state.allocations.wrapping_add(1);
    if state.fail_allocation || state.allocations == state.fail_at {
        return ptr::null_mut();
    }
    assert!(bytes > 0 && state.live.len() < 512);
    let Ok(layout) = Layout::from_size_align(bytes, 16) else {
        return ptr::null_mut();
    };
    let Some(cpu) = NonNull::new(unsafe { alloc(layout) }) else {
        return ptr::null_mut();
    };
    let address = if state.override_address == 0 {
        0x100000 + (u64::from(state.allocations) << 16)
    } else {
        let start = state.override_address;
        if state.advance {
            state.override_address += bytes as u64;
        }
        start
    };
    unsafe {
        cpu.as_ptr().write_bytes(0xab, bytes);
        dma.write(address);
    }
    state.last_cpu = cpu.as_ptr().addr();
    state.live.push(Allocation {
        cpu,
        layout,
        address,
    });
    if state.remove_on_allocate {
        unsafe { fixture_dma_remove_current_pci() };
    }
    cpu.as_ptr().cast()
}

#[unsafe(no_mangle)]
extern "C" fn fixture_dma_free(_: *mut c_void, bytes: usize, cpu: *mut c_void, dma: u64) {
    let mut state = STATE.lock().unwrap();
    let index = state
        .live
        .iter()
        .position(|item| item.cpu.as_ptr().addr() == cpu.addr())
        .unwrap();
    let allocation = state.live.remove(index);
    assert_eq!((allocation.layout.size(), allocation.address), (bytes, dma));
    if cpu.addr() == state.last_cpu {
        state.last_cpu = 0;
    }
    state.frees = state.frees.wrapping_add(1);
    drop(allocation);
}

#[unsafe(no_mangle)]
extern "C" fn fixture_dma_wmb() {
    fence(Ordering::Release);
    DEVICE_BARRIERS.fetch_add(1, Ordering::Relaxed);
}

#[unsafe(no_mangle)]
extern "C" fn fixture_dma_rmb() {
    fence(Ordering::Acquire);
    CPU_BARRIERS.fetch_add(1, Ordering::Relaxed);
}

#[unsafe(no_mangle)]
extern "C" fn fixture_dma_mb() {
    fence(Ordering::SeqCst);
    FULL_BARRIERS.fetch_add(1, Ordering::Relaxed);
}

#[unsafe(no_mangle)]
extern "C" fn fixture_full_barriers() -> u32 {
    FULL_BARRIERS.load(Ordering::Relaxed)
}

#[unsafe(no_mangle)]
extern "C" fn fixture_dma_acquires() -> u32 {
    CPU_BARRIERS.load(Ordering::Relaxed)
}

#[unsafe(no_mangle)]
extern "C" fn fixture_dma_releases() -> u32 {
    DEVICE_BARRIERS.load(Ordering::Relaxed)
}

#[unsafe(no_mangle)]
extern "C" fn fixture_dma_note_leak(_: *mut c_void, count: u32) {
    let mut state = STATE.lock().unwrap();
    state.leak_reports = state.leak_reports.wrapping_add(1);
    state.reported_allocations = count;
}

#[unsafe(no_mangle)]
extern "C" fn fixture_dma_leak_reports() -> u32 {
    STATE.lock().unwrap().leak_reports
}

#[unsafe(no_mangle)]
extern "C" fn fixture_dma_leak_count() -> u32 {
    STATE.lock().unwrap().reported_allocations
}

#[unsafe(no_mangle)]
extern "C" fn fixture_dma_alloc_calls() -> u32 {
    STATE.lock().unwrap().allocations
}

#[unsafe(no_mangle)]
extern "C" fn fixture_dma_free_calls() -> u32 {
    STATE.lock().unwrap().frees
}

#[unsafe(no_mangle)]
pub(super) extern "C" fn fixture_live_dma() -> u32 {
    STATE.lock().unwrap().live.len() as u32
}

#[unsafe(no_mangle)]
extern "C" fn fixture_dma_fail_allocate(fail: bool) {
    STATE.lock().unwrap().fail_allocation = fail;
}

#[unsafe(no_mangle)]
extern "C" fn fixture_dma_bad_address(address: u64) {
    let mut state = STATE.lock().unwrap();
    state.override_address = address;
    state.advance = false;
}

#[unsafe(no_mangle)]
extern "C" fn fixture_dma_sequence(address: u64) {
    let mut state = STATE.lock().unwrap();
    state.override_address = address;
    state.advance = true;
}

#[unsafe(no_mangle)]
extern "C" fn fixture_dma_remove_during_allocate(remove: bool) {
    STATE.lock().unwrap().remove_on_allocate = remove;
}

#[unsafe(no_mangle)]
extern "C" fn fixture_fail_nth_dma(nth: u32) {
    let mut state = STATE.lock().unwrap();
    state.fail_at = if nth == 0 {
        0
    } else {
        state.allocations.wrapping_add(nth)
    };
}

#[unsafe(no_mangle)]
extern "C" fn fixture_dma_set_allocation_guard(required: bool, held: bool) {
    let mut state = STATE.lock().unwrap();
    state.require_operation = required;
    state.operation_held = held;
}

fn last_allocation(state: &State, end: usize) -> Option<&Allocation> {
    state
        .live
        .iter()
        .find(|item| item.cpu.as_ptr().addr() == state.last_cpu && end <= item.layout.size())
}

#[unsafe(no_mangle)]
unsafe extern "C" fn fixture_fault_produce(index: u32, packet: *const u32) -> i32 {
    let Some(end) = (index as usize)
        .checked_add(1)
        .and_then(|entries| entries.checked_mul(32))
    else {
        return -22;
    };
    let state = STATE.lock().unwrap();
    let Some(item) = last_allocation(&state, end) else {
        return -22;
    };
    unsafe {
        let destination = item.cpu.as_ptr().add(end - 32).cast::<u32>();
        ptr::copy_nonoverlapping(packet, destination, 7);
        fixture_dma_wmb();
        destination.add(7).write_volatile(packet.add(7).read());
    }
    0
}

#[unsafe(no_mangle)]
unsafe extern "C" fn fixture_fault_word(index: u32, word: u32, value: *mut u32) -> i32 {
    if word >= 8 {
        return -22;
    }
    let Some(offset) = (index as usize)
        .checked_mul(32)
        .and_then(|offset| offset.checked_add(word as usize * 4))
    else {
        return -22;
    };
    let Some(end) = offset.checked_add(4) else {
        return -22;
    };
    let state = STATE.lock().unwrap();
    let Some(item) = last_allocation(&state, end) else {
        return -22;
    };
    unsafe { value.write(item.cpu.as_ptr().add(offset).cast::<u32>().read_volatile()) };
    0
}

#[unsafe(no_mangle)]
extern "C" fn fixture_small_vm_produce(address: u64, index: u32, value: u32) -> i32 {
    let Some(end) = (index as usize)
        .checked_add(1)
        .and_then(|entries| entries.checked_mul(4))
    else {
        return -22;
    };
    let state = STATE.lock().unwrap();
    let Some(item) = state
        .live
        .iter()
        .find(|item| item.address == address && end <= item.layout.size())
    else {
        return -22;
    };
    unsafe {
        item.cpu
            .as_ptr()
            .add(end - 4)
            .cast::<u32>()
            .write_volatile(value)
    };
    fixture_dma_wmb();
    0
}
