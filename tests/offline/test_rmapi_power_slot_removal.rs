// SPDX-License-Identifier: MIT
//! Single-minor fixture for the native interrupt/NUMA escapes and publication guard.

use std::{
    cell::Cell,
    ffi::c_void,
    sync::atomic::{AtomicBool, AtomicU32, Ordering},
};

const EINVAL: i32 = -22;
const EPERM: i32 = -1;
const MAX_GPUS: usize = 1;
static LOCKED: AtomicBool = AtomicBool::new(false);
static RESERVED: AtomicU32 = AtomicU32::new(1);
static RELEASED: AtomicU32 = AtomicU32::new(0);
static READS: AtomicU32 = AtomicU32::new(0);
static NUMA: AtomicU32 = AtomicU32::new(u32::MAX);

struct NodeLock;
impl NodeLock {
    fn uninterruptible() -> Self {
        assert!(!LOCKED.swap(true, Ordering::SeqCst));
        Self
    }
}
impl Drop for NodeLock {
    fn drop(&mut self) {
        assert!(LOCKED.swap(false, Ordering::SeqCst));
    }
}
struct Buffer<'a> {
    len: usize,
    words: &'a [Cell<u32>],
}
impl Buffer<'_> {
    fn word(&self, at: usize) -> u32 {
        self.words[at / 4].get()
    }
    fn set_word(&self, at: usize, value: u32) {
        self.words[at / 4].set(value);
    }
}
mod b {
    pub const CAP_SYS_ADMIN: u32 = 21;
    pub unsafe fn capable(cap: i32) -> bool {
        cap == CAP_SYS_ADMIN as i32
    }
}
mod rmapi_node {
    use super::*;
    pub fn release_gpu_telemetry(gpu_id: u32) {
        assert!(LOCKED.load(Ordering::SeqCst));
        assert_eq!(gpu_id, 7);
        RELEASED.fetch_add(1, Ordering::SeqCst);
    }
    pub mod memory_os {
        use super::*;
        pub unsafe fn slot_live(minor: u32, generation: u32) -> bool {
            assert!(LOCKED.load(Ordering::SeqCst));
            minor == 0 && generation == 2
        }
        pub unsafe fn slot_set_numa(minor: u32, status: i32) -> bool {
            assert!(LOCKED.load(Ordering::SeqCst));
            assert_eq!(minor, 0);
            NUMA.store(status as u32, Ordering::SeqCst);
            true
        }
    }
}
struct GpuNode {
    gpu_id: u32,
    live: bool,
    generation: u32,
    cookie: *mut c_void,
    read32: Option<unsafe fn(*mut c_void, u64, *mut u32) -> i32>,
}
unsafe fn read32(_: *mut c_void, off: u64, out: *mut u32) -> i32 {
    assert!(LOCKED.load(Ordering::SeqCst));
    assert_eq!(off, 0x100);
    READS.fetch_add(1, Ordering::SeqCst);
    unsafe { out.write(0x55) };
    0
}
static mut NODE: GpuNode = GpuNode {
    gpu_id: 7,
    live: true,
    generation: 2,
    cookie: std::ptr::null_mut(),
    read32: Some(read32),
};
unsafe fn gpu_node(minor: usize) -> *mut GpuNode {
    assert!(LOCKED.load(Ordering::SeqCst));
    assert_eq!(minor, 0);
    &raw mut NODE
}

// PRODUCTION

fn main() {
    let intr = Buffer {
        len: 8,
        words: &[Cell::new(u32::MAX), Cell::new(u32::MAX)],
    };
    let numa = Buffer {
        len: 4,
        words: &[Cell::new(3)],
    };
    assert_eq!(query_interrupt(0, 1, &intr), 0);
    assert_eq!((intr.word(0), intr.word(4)), (0, 0));
    assert_eq!(set_numa(0, 1, &numa), 0);
    assert_eq!(NUMA.load(Ordering::SeqCst), u32::MAX);
    assert_eq!(READS.load(Ordering::SeqCst), 0);
    assert_eq!(query_interrupt(0, 2, &intr), 0);
    assert_eq!(intr.word(0), 0x55);
    assert_eq!(set_numa(0, 2, &numa), 0);
    assert_eq!(NUMA.load(Ordering::SeqCst), 3);
    assert_eq!(READS.load(Ordering::SeqCst), 1);

    // No live file, but the retiring worker still owns the telemetry slot.
    unsafe { NODE.live = false };
    release_unpublished_telemetry(7);
    assert_eq!(RELEASED.load(Ordering::SeqCst), 0);
    RESERVED.store(0, Ordering::SeqCst);
    release_unpublished_telemetry(7);
    assert_eq!(RELEASED.load(Ordering::SeqCst), 1);
    assert!(!LOCKED.load(Ordering::SeqCst));
}
