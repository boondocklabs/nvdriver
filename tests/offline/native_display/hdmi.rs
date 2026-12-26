// SPDX-License-Identifier: MIT
extern crate self as kernel;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

static POLLS: AtomicU32 = AtomicU32::new(0);
static SLEEPS: AtomicU32 = AtomicU32::new(0);
static PACKETS: AtomicU32 = AtomicU32::new(0);
static IDLE: AtomicU32 = AtomicU32::new(0);

mod session {
    pub const NVDISPLAY: u32 = 0x80004;
}

mod bindings {
    pub const TASK_UNINTERRUPTIBLE: u32 = 2;
    pub unsafe fn usleep_range_state(min: u32, max: u32, state: u32) {
        assert_eq!((min, max, state), (1000, 2000, TASK_UNINTERRUPTIBLE));
        super::SLEEPS.fetch_add(1, super::Relaxed);
    }
}

mod pushbuffer {
    use super::*;

    pub fn object_control<T>(client: u32, object: u32, command: u32, p: &mut T) -> u32 {
        assert_eq!((client, object, command), (7, 0x80004, 0xc3700104));
        assert_eq!(size_of::<T>(), 20);
        let words = unsafe { &mut *std::ptr::from_mut(p).cast::<[u32; 5]>() };
        assert_eq!(*words, [0, 0xc57d, 0, 0, 0]);
        assert_eq!(PACKETS.load(Relaxed), 0);
        let n = POLLS.fetch_add(1, Relaxed) + 1;
        words[4] = u32::from(n == IDLE.load(Relaxed));
        u32::from(IDLE.load(Relaxed) == 0)
    }

    pub fn control<T>(client: u32, command: u32, p: &mut T) -> u32 {
        assert_eq!((client, command), (7, 0x730288));
        assert_eq!(size_of::<T>(), 60);
        let bytes = unsafe { &*std::ptr::from_mut(p).cast::<[u8; 60]>() };
        let avi = PACKETS.fetch_add(1, Relaxed) == 0;
        let mut expected = [0u8; 60];
        expected[4..8].copy_from_slice(&0x100u32.to_le_bytes());
        expected[8] = 1;
        expected[12] = if avi { 17 } else { 10 };
        expected[16] = 2;
        expected[21..25].copy_from_slice(if avi {
            &[0x82, 2, 13, 0x6f]
        } else {
            &[3, 0, 0, 16]
        });
        assert_eq!(*bytes, expected);
        // A failed AVI submission must not suppress the clear-AVMUTE packet.
        if avi {
            0x56
        } else {
            0
        }
    }
}

fn main() {
    for (ready, polls, sleeps) in [(1, 1, 0), (4, 4, 3), (0, 1, 0), (251, 250, 250)] {
        IDLE.store(ready, Relaxed);
        assert_eq!(hdmi::send(7, 0xc57d, 0x100, 2), (0x56, 0));
        assert_eq!(POLLS.swap(0, Relaxed), polls);
        assert_eq!(SLEEPS.swap(0, Relaxed), sleeps);
        assert_eq!(PACKETS.swap(0, Relaxed), 2);
    }
}
