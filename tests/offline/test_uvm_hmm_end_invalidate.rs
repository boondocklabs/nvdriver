// SPDX-License-Identifier: MIT
//! The production interval logic runs single-threaded with an injectable monotonic clock.
#![allow(non_camel_case_types, non_upper_case_globals, dead_code)]
extern crate self as kernel;
pub use std::ffi;
use std::{
    cell::{RefCell, UnsafeCell},
    ptr,
};
#[path = "MIGRATION_SOURCE"]
mod hm;
use hm::Invalidate;

#[derive(Default)]
struct Script {
    published: bool,
    elapsed: u64,
    initial_wait: u64,
    failed_flushes: u32,
    flushes: u32,
    sleeps: u32,
    held: u32,
    clear_attempts: [u32; 3],
    fail_clear: Option<usize>,
}

thread_local! { static SCRIPT: RefCell<Script> = RefCell::new(Script::default()); }
fn script<T>(f: impl FnOnce(&mut Script) -> T) -> T {
    SCRIPT.with_borrow_mut(f)
}
fn reset(failed_flushes: u32) {
    script(|s| {
        *s = Script {
            failed_flushes,
            ..Default::default()
        }
    });
}
fn monotonic_ns() -> u64 {
    script(|s| s.elapsed)
}
fn held_until_dma_stop(_: u32) {
    script(|s| s.held += 1);
}
mod ga10x {
    pub fn published(_: u32) -> bool {
        super::script(|s| s.published)
    }
}
mod b {
    pub const mmu_notifier_event_MMU_NOTIFY_SOFT_DIRTY: u32 = 1;
    pub const mmu_notifier_event_MMU_NOTIFY_RELEASE: u32 = 2;
    pub const mmu_notifier_event_MMU_NOTIFY_MIGRATE: u32 = 3;
    pub const mmu_notifier_event_MMU_NOTIFY_EXCLUSIVE: u32 = 4;
    pub const MMU_NOTIFIER_RANGE_BLOCKABLE: u32 = 1;
    #[derive(Default)]
    pub struct mmu_interval_notifier {
        pub invalidate_seq: u64,
    }
    pub struct mmu_notifier_range {
        pub start: u64,
        pub end: u64,
        pub flags: u32,
        pub event: u32,
        pub owner: *mut (),
    }
    pub unsafe fn msleep(ms: u32) {
        assert_eq!(ms, 1);
        super::script(|s| {
            s.sleeps += 1;
            s.elapsed += 1_000_000;
        });
    }
}

#[derive(Clone, Copy, Default)]
struct Gpu;
impl Gpu {
    fn retire_hmm(self) -> bool {
        self.flush()
    }
}
impl Invalidate<usize> for Gpu {
    fn clear(&self, slot: &usize) -> bool {
        script(|s| {
            s.clear_attempts[*slot] += 1;
            if s.fail_clear == Some(*slot) {
                s.fail_clear = None;
                return false;
            }
            true
        })
    }
    fn flush(&self) -> bool {
        script(|s| {
            s.flushes += 1;
            s.elapsed += 250_000_000;
            s.flushes > s.failed_flushes
        })
    }
}

#[derive(Default)]
struct State {
    pages: [Option<hm::Mapping<usize, ()>>; 3],
    invalidating: usize,
    invalidations: u64,
    drain: hm::Drain,
}
#[repr(C)]
#[derive(Default)]
struct Block {
    notifier: UnsafeCell<b::mmu_interval_notifier>,
    state: RefCell<State>,
    start: u64,
    end: u64,
    gpu: u32,
    mmu: Gpu,
    owner: *mut (),
}

impl Block {
    fn new() -> Self {
        let block = Self {
            start: 0,
            end: hm::ROOT,
            gpu: 7,
            ..Default::default()
        };
        block.locked(|s| s.pages = std::array::from_fn(|i| Some(hm::Mapping::new(i, ()))));
        block
    }
    fn locked<T>(&self, f: impl FnOnce(&mut State) -> T) -> T {
        script(|s| s.elapsed += std::mem::take(&mut s.initial_wait));
        f(&mut self.state.borrow_mut())
    }
    // INVALIDATE
    fn invalidate_range(&self, start: u64, end: u64) {
        let range = b::mmu_notifier_range {
            start,
            end,
            flags: 1,
            event: 0,
            owner: ptr::null_mut(),
        };
        // SAFETY: the fixture owns this live block and its first-field notifier.
        assert!(unsafe { Self::invalidate(self.notifier.get(), &range, 7) });
        self.locked(|s| assert_eq!(s.invalidating, 0));
    }
    fn live(&self) -> [bool; 3] {
        self.locked(|s| std::array::from_fn(|i| s.pages[i].is_some()))
    }
}
struct Interval {
    block: Block,
}
impl Interval {
    fn begin(&self) {
        // Linux may complete an in-progress callback before it returns.
        // Waiting must be outside the interval mutex.
        assert!(self.block.state.try_borrow_mut().is_ok());
    }
    // EPOCH
    // CHECK
}
struct Subscriptions(Block);
impl Subscriptions {
    fn for_each(&self, mut f: impl FnMut(&Block)) {
        f(&self.0)
    }
}
struct Tree {
    active: bool,
    gpu_id: u32,
    subscriptions: Subscriptions,
}
static mut PAGE_TREES: Vec<Tree> = Vec::new();
mod uvm_device_native {
    use super::*;
    pub(crate) use end_gpu as hmm_end_gpu;
    // BATCH
}
// WALK

fn main() {
    reset(0);
    let mut interval = Interval { block: Block::new() };
    interval.block.owner = ptr::dangling_mut();
    let epoch = interval.migration_epoch();
    let own = b::mmu_notifier_range {
        start: 0,
        end: hm::PAGE,
        flags: b::MMU_NOTIFIER_RANGE_BLOCKABLE,
        event: b::mmu_notifier_event_MMU_NOTIFY_MIGRATE,
        owner: interval.block.owner,
    };
    // SAFETY: the live interval owns the notifier for this entire callback.
    assert!(unsafe { Block::invalidate(interval.block.notifier.get(), &own, 6) });
    assert!(!interval.migration_invalidated(epoch));
    interval.block.invalidate_range(0, hm::PAGE);
    assert!(interval.migration_invalidated(epoch));
    assert!(!interval.migration_invalidated(interval.migration_epoch()));

    reset(5);
    script(|s| s.published = true);
    let block = Block::new();
    block.invalidate_range(hm::PAGE, 3 * hm::PAGE);
    assert_eq!(block.live(), [true, false, false]);
    script(|s| assert_eq!((s.flushes, s.sleeps, s.held), (6, 5, 0)));

    reset(3);
    block.invalidate_range(0, hm::PAGE);
    assert_eq!(block.live(), [false; 3]);
    script(|s| assert_eq!((s.flushes, s.sleeps, s.held), (4, 3, 0)));

    reset(u32::MAX);
    let block = Block::new();
    block.invalidate_range(0, hm::PAGE);
    assert_eq!(block.live(), [true; 3]);
    script(|s| {
        assert_eq!(
            (s.flushes, s.sleeps, s.held, s.elapsed),
            (4, 3, 1, 1_003_000_000)
        )
    });
    reset(0);
    block.locked(|s| s.drain.window_lost());
    block.invalidate_range(0, hm::PAGE);
    block.invalidate_range(hm::ROOT, hm::ROOT + 1);
    script(|s| assert_eq!((s.flushes, s.sleeps, s.held), (0, 0, 1)));
    assert_eq!(block.live(), [true; 3]);

    // A successful flush retires only cleared slots. The second clear works,
    // but its failed flush must be retried without repeating that clear.
    reset(0);
    let block = Block::new();
    script(|s| s.fail_clear = Some(1));
    block.locked(|s| {
        assert!(!s.drain.invalidate(&Gpu, &mut s.pages[..2]));
        assert!(s.pages[0].is_none() && s.pages[1].is_some());
        script(|s| s.failed_flushes = 2);
        assert!(!s.drain.invalidate(&Gpu, &mut s.pages[..2]));
        assert!(s.pages[1].is_some());
        assert!(s.drain.invalidate(&Gpu, &mut s.pages[..2]));
        assert!(s.pages[1].is_none());
    });
    script(|s| assert_eq!((s.clear_attempts, s.flushes), ([1, 2, 0], 3)));

    // Both open and kept trees participate, with one flush per round. An
    // old lease, another GPU and a free table slot must remain untouched.
    for (failure, attempts, held) in [(0, 1, 0), (1, 2, 0), (u32::MAX, 4, 1)] {
        let all =
            [(7, true), (7, true), (7, true), (7, false), (9, true)].map(|(gpu_id, active)| Tree {
                gpu_id,
                active,
                subscriptions: Subscriptions(Block::new()),
            });
        all[2].subscriptions.0.locked(|s| s.drain.window_lost());
        reset(failure);
        script(|s| s.initial_wait = 2_000_000_000);
        // SAFETY: this thread alone owns the synthetic UVM table.
        unsafe {
            PAGE_TREES = Vec::from(all);
            unmap_hmm_gpu(7);
            let trees = &*ptr::addr_of!(PAGE_TREES);
            for (i, tree) in trees.iter().enumerate() {
                assert_eq!(tree.subscriptions.0.live(), [i >= 2 || held != 0; 3]);
            }
        }
        script(|s| {
            assert_eq!(
                (s.flushes, s.sleeps, s.held),
                (attempts, attempts - 1, held)
            );
            assert_eq!(s.clear_attempts, [2; 3]);
        });
    }
}
