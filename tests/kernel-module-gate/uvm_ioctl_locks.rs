// SPDX-License-Identifier: GPL-2.0-only
// The gate appends the native ioctl policy and lock helpers from uvm_device_native.rs.
use std::cell::RefCell;

const INITIALIZE: u32 = 0x30000001;
const MM_INITIALIZE: u32 = 0x4b;

mod routes {
    pub const UVM_MIGRATE: u32 = 0x33;
    pub const UVM_DISCARD: u32 = 0x50;
    pub fn get64(block: &[u8], offset: usize) -> u64 {
        u64::from_le_bytes(block[offset..offset + 8].try_into().unwrap())
    }
}

#[derive(Default)]
struct State {
    rm: bool,
    uvm: bool,
    misses: usize,
    rm_attempts: usize,
    waits: usize,
    interrupt_rm: bool,
    interrupt_wait: Option<usize>,
}

thread_local! { static STATE: RefCell<State> = RefCell::default(); }

fn state<T>(f: impl FnOnce(&mut State) -> T) -> T {
    STATE.with(|s| f(&mut s.borrow_mut()))
}

struct RmapiGuard;
struct UvmGuard;

impl RmapiGuard {
    fn lock() -> Self {
        state(|s| {
            assert!(!s.uvm && !s.rm, "inverted or recursive RM acquisition");
            s.rm = true;
            s.rm_attempts += 1;
        });
        Self
    }

    fn interruptible() -> Result<Self, i32> {
        if state(|s| s.interrupt_rm) {
            return Err(-512);
        }
        Ok(Self::lock())
    }
}

impl Drop for RmapiGuard {
    fn drop(&mut self) {
        state(|s| {
            assert!(s.rm && !s.uvm);
            s.rm = false;
        });
    }
}

impl UvmGuard {
    fn lock() -> Self {
        state(|s| {
            assert!(!s.uvm);
            s.uvm = true;
        });
        Self
    }

    fn interruptible() -> Result<Self, i32> {
        if state(|s| {
            s.waits += 1;
            if s.rm {
                assert_eq!(s.rm_attempts, 9, "premature blocking wait under RM");
            }
            Some(s.waits) == s.interrupt_wait
        }) {
            return Err(-512);
        }
        Ok(Self::lock())
    }

    fn try_lock() -> Option<Self> {
        state(|s| {
            assert!(s.rm && !s.uvm);
            s.rm_attempts > s.misses
        })
        .then(Self::lock)
    }
}

impl Drop for UvmGuard {
    fn drop(&mut self) {
        state(|s| {
            assert!(s.uvm);
            s.uvm = false;
        });
    }
}

fn released() {
    state(|s| assert!(!s.rm && !s.uvm));
}

#[test]
fn metadata_and_two_phase_commands_can_start_without_rm() {
    for cmd in [
        INITIALIZE,
        MM_INITIALIZE,
        0x17,
        0x1f,
        0x22,
        0x42,
        0x48,
        0x49,
        0x51,
    ] {
        assert_eq!(
            with_ioctl_locks(cmd, &mut [], |_, held| {
                state(|s| assert!(s.uvm && !s.rm && !held));
                -5
            }),
            -5
        );
        released();
    }
    for cmd in [0x19, 0x2e, 0x46, u32::MAX] {
        assert!(cmd_needs_rm_lock(cmd, &[]));
    }
    let mut buf = [0u8; 24];
    for (cmd, offset) in [(routes::UVM_MIGRATE, 8), (routes::UVM_DISCARD, 16)] {
        assert!(cmd_needs_rm_lock(cmd, &buf[..offset + 7]));
        for word in [0u64, 1, 2, u64::MAX] {
            buf[offset..offset + 8].copy_from_slice(&word.to_le_bytes());
            let needs = if cmd == routes::UVM_MIGRATE {
                word != 0
            } else {
                word == 1
            };
            assert_eq!(cmd_needs_rm_lock(cmd, &buf), needs);
        }
    }
}

#[test]
fn escalation_reuses_the_copy_after_releasing_uvm() {
    for misses in 0..=8 {
        state(|s| {
            *s = State {
                misses,
                ..State::default()
            }
        });
        let mut block = [3; 32];
        let data = block.as_ptr();
        let mut calls = 0;
        let rc = with_ioctl_locks(0x22, &mut block, |b, held| {
            assert_eq!(data, b.as_ptr());
            assert_eq!(held, calls == 1);
            state(|s| assert!(s.uvm && s.rm == held));
            calls += 1;
            if !held {
                return 1;
            }
            b[0] = 4;
            0
        });
        assert_eq!((rc, calls, block[0]), (0, 2, 4));
        state(|s| assert_eq!(s.rm_attempts, misses + 1));
        released();
    }
}

#[test]
fn interruptions_release_all_guards_and_abort_dispatch() {
    for (cmd, interrupt_rm, interrupt_wait, calls_expected) in [
        (0x48, false, Some(1), 0),
        (0x46, true, None, 0),
        (0x46, false, Some(1), 0),
        (0x46, false, Some(9), 0),
        (0x22, true, None, 1),
        (0x22, false, Some(10), 1),
    ] {
        state(|s| {
            *s = State {
                misses: 8,
                interrupt_rm,
                interrupt_wait,
                ..State::default()
            }
        });
        let mut calls = 0;
        let rc = with_ioctl_locks(cmd, &mut [], |_, _| {
            calls += 1;
            1
        });
        assert_eq!((rc, calls), (-512, calls_expected));
        released();
    }
}
