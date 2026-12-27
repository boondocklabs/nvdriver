// SPDX-License-Identifier: MIT
//! System sleep excludes outermost RM and UVM operations. The admission bit
//! and user count share a word so a closer cannot miss an arriving user.
use core::sync::atomic::{AtomicUsize, Ordering};

const CLOSED: usize = 1 << (usize::BITS - 1);
const MAX_GPUS: usize = 32;

struct Gate(AtomicUsize);

impl Gate {
    const fn new() -> Self {
        Self(AtomicUsize::new(0))
    }

    fn enter(&self) -> bool {
        self.0
            .try_update(Ordering::Acquire, Ordering::Relaxed, |value| {
                (value < CLOSED - 1).then(|| value + 1)
            })
            .is_ok()
    }

    // The last user wakes a draining closer. Release publishes all its work.
    fn leave(&self) -> bool {
        self.0.fetch_sub(1, Ordering::Release) == CLOSED + 1
    }

    fn open(&self) -> bool {
        self.0.load(Ordering::Acquire) & CLOSED == 0
    }

    fn drained(&self) -> bool {
        self.0.load(Ordering::Acquire) == CLOSED
    }

    fn reopen(&self) {
        // An expired drain may still have live users. Preserve their count.
        self.0.fetch_and(!CLOSED, Ordering::Release);
    }
}

#[derive(Debug, Eq, PartialEq)]
enum Refusal {
    Invalid,
    Full,
    Expired,
    PeerExpired,
}

// Serialized by the sleep mutex, which readers never acquire.
struct Holders {
    slots: [usize; MAX_GPUS],
    timeouts: u32,
    prepared: u32,
}

impl Holders {
    const fn new() -> Self {
        Self {
            slots: [0; MAX_GPUS],
            timeouts: 0,
            prepared: 0,
        }
    }

    fn prepare(&mut self) {
        self.prepared = self.timeouts;
    }

    fn close(&mut self, gate: &Gate, key: usize, wait: impl FnOnce()) -> Result<(), Refusal> {
        if key == 0 {
            return Err(Refusal::Invalid);
        }
        if self.slots.contains(&key) {
            return Ok(());
        }
        if self.prepared != self.timeouts {
            return Err(Refusal::PeerExpired);
        }
        let slot = self
            .slots
            .iter()
            .position(|&s| s == 0)
            .ok_or(Refusal::Full)?;
        if gate.open() {
            if gate.0.fetch_or(CLOSED, Ordering::AcqRel) != 0 {
                wait();
                if !gate.drained() {
                    gate.reopen();
                    self.timeouts = self.timeouts.wrapping_add(1);
                    return Err(Refusal::Expired);
                }
            }
        }
        self.slots[slot] = key;
        Ok(())
    }

    fn release(&mut self, gate: &Gate, key: usize) -> bool {
        if key == 0 {
            return false;
        }
        let Some(slot) = self.slots.iter_mut().find(|s| **s == key) else {
            return false;
        };
        *slot = 0;
        if self.slots.iter().any(|&s| s != 0) {
            return false;
        }
        gate.reopen();
        true
    }
}

#[cfg(any(nv_rs_unified, nv_rs_edu_gate))]
pub(crate) use linux::*;

#[cfg(any(nv_rs_unified, nv_rs_edu_gate))]
mod linux {
    use super::{Gate, Holders, Refusal};
    use crate::gpu_owner_native::WaitQueue;
    use core::pin::Pin;
    use kernel::{
        bindings as b,
        ffi::c_long,
        static_lock_class,
        time::{Instant, Monotonic},
    };

    const DRAIN_MS: u32 = 12_000;
    static GATE: Gate = Gate::new();
    static OPEN: WaitQueue = WaitQueue::new();
    static EMPTY: WaitQueue = WaitQueue::new();
    kernel::sync::global_lock! {
        unsafe(uninit) static SLEEP: Mutex<Holders> = Holders::new();
    }

    /// # Safety
    /// Called exactly once before registering PCI or file operations.
    pub(crate) unsafe fn init() {
        // SAFETY: no gate caller is published until initialization finishes.
        unsafe { SLEEP.init() };
        #[cfg(nv_rs_unified)]
        // SAFETY: No deferred registration can be published before PCI probe.
        unsafe { crate::irq_native::init_deferred_lock() };
        OPEN.init(
            c"nv_rs_gate_open".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
        EMPTY.init(
            c"nv_rs_gate_empty".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
    }

    pub(crate) struct Entry(());
    impl Drop for Entry {
        fn drop(&mut self) {
            if GATE.leave() {
                EMPTY.wake(0);
            }
        }
    }

    pub(crate) fn enter() -> Result<Entry, i32> {
        while !GATE.enter() {
            if !OPEN.wait(c_long::MAX, b::TASK_INTERRUPTIBLE, || GATE.open()) {
                return Err(-(b::ERESTARTSYS as i32));
            }
        }
        Ok(Entry(()))
    }

    // misc_open holds misc_mtx, so a per-GPU misc open cannot sleep here.
    pub(crate) fn try_enter() -> Result<Entry, i32> {
        if GATE.enter() {
            Ok(Entry(()))
        } else {
            Err(-(b::EAGAIN as i32))
        }
    }

    pub(crate) fn enter_release() -> Entry {
        while !GATE.enter() {
            OPEN.wait(c_long::MAX, b::TASK_UNINTERRUPTIBLE, || GATE.open());
        }
        Entry(())
    }

    /// Includes the drain interval while existing holders are still active.
    pub(crate) fn closing() -> bool {
        !GATE.open()
    }

    pub(crate) fn prepare() {
        SLEEP.lock().prepare();
    }

    pub(crate) fn close(dev: *mut b::device) -> Result<(), i32> {
        let start = Instant::<Monotonic>::now();
        let mut state = SLEEP.lock();
        let result = state.close(&GATE, dev.addr(), || {
            let ms = DRAIN_MS.saturating_sub(start.elapsed().as_millis_ceil() as u32);
            EMPTY.wait(
                kernel::time::msecs_to_jiffies(ms) as c_long,
                b::TASK_UNINTERRUPTIBLE,
                || GATE.drained(),
            );
        });
        match result {
            Ok(()) => Ok(()),
            Err(Refusal::Invalid) => Err(-(b::EINVAL as i32)),
            Err(Refusal::Full) => Err(-(b::ENOSPC as i32)),
            Err(Refusal::PeerExpired) => Err(-(b::EBUSY as i32)),
            Err(Refusal::Expired) => {
                OPEN.wake(0);
                // At most one warning per 12 s drain, regardless of GPU count.
                kernel::pr_warn!(
                    "entry gate close timed out after {} ms (timeouts={})\n",
                    DRAIN_MS,
                    state.timeouts
                );
                Err(-(b::EBUSY as i32))
            }
        }
    }

    pub(crate) fn open(dev: *mut b::device) {
        if SLEEP.lock().release(&GATE, dev.addr()) {
            OPEN.wake(0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_last_distinct_gpu_reopens() {
        let gate = Gate::new();
        let mut owners = Holders::new();
        assert_eq!(
            owners.close(&gate, 0, || unreachable!()),
            Err(Refusal::Invalid)
        );
        for key in 1..=MAX_GPUS {
            owners.close(&gate, key, || unreachable!()).unwrap();
            owners.close(&gate, key, || unreachable!()).unwrap();
            assert!(!gate.enter());
        }
        assert_eq!(
            owners.close(&gate, MAX_GPUS + 1, || unreachable!()),
            Err(Refusal::Full)
        );
        assert!(!owners.release(&gate, 0));
        for key in 1..=MAX_GPUS {
            assert_eq!(owners.release(&gate, key), key == MAX_GPUS);
            assert!(!owners.release(&gate, key));
        }
        assert!(gate.enter());
        assert!(!gate.leave());
    }

    #[test]
    fn timeout_reopens_without_losing_users_and_aborts_peer_suspend() {
        let gate = Gate::new();
        let mut owners = Holders::new();
        assert!(gate.enter());
        assert_eq!(
            owners.close(&gate, 3, || assert!(!gate.enter())),
            Err(Refusal::Expired)
        );
        assert!(gate.enter());
        assert_eq!(
            owners.close(&gate, 4, || unreachable!()),
            Err(Refusal::PeerExpired)
        );
        owners.prepare();
        owners
            .close(&gate, 4, || {
                assert!(!gate.leave());
                assert!(!gate.drained());
                assert!(gate.leave());
            })
            .unwrap();
        assert!(gate.drained());
        assert!(owners.release(&gate, 4));
    }

    #[test]
    fn concurrent_close_waits_for_reader_and_rejects_late_arrivals() {
        let gate = Gate::new();
        let mut owners = Holders::new();
        assert!(gate.enter());
        std::thread::scope(|scope| {
            let reader = scope.spawn(|| {
                while gate.open() {
                    std::thread::yield_now();
                }
                assert!(!gate.enter());
                assert!(gate.leave());
            });
            owners.close(&gate, 1, || reader.join().unwrap()).unwrap();
        });
        assert!(gate.drained());
        assert!(owners.release(&gate, 1));
    }

    #[test]
    fn repeated_drains_wake_once_and_block_new_entries_until_the_last_gpu_resumes() {
        use std::sync::{atomic::AtomicUsize, Barrier};
        use std::time::{Duration, Instant};

        const READERS: usize = 4;
        const ROUNDS: usize = 128;
        let gate = Gate::new();
        let mut owners = Holders::new();
        let ready = Barrier::new(READERS + 1);
        let wakeups = AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for _ in 0..READERS {
                scope.spawn(|| {
                    for _ in 0..ROUNDS {
                        assert!(gate.enter());
                        ready.wait();
                        ready.wait();
                        assert!(!gate.enter());
                        if gate.leave() {
                            wakeups.fetch_add(1, Ordering::Release);
                        }
                        ready.wait();
                    }
                });
            }
            for _ in 0..ROUNDS {
                ready.wait();
                owners.prepare();
                owners
                    .close(&gate, 1, || {
                        ready.wait();
                        let deadline = Instant::now() + Duration::from_secs(5);
                        while !gate.drained() {
                            assert!(Instant::now() < deadline);
                            std::thread::yield_now();
                        }
                    })
                    .unwrap();
                owners.close(&gate, 2, || unreachable!()).unwrap();
                assert!(!owners.release(&gate, 1));
                assert!(!gate.enter());
                assert!(owners.release(&gate, 2));
                ready.wait();
            }
        });
        assert_eq!(wakeups.load(Ordering::Acquire), ROUNDS);
    }
}
