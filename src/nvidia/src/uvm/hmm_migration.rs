//! HMM mapping lifetime and physical copies. A leaf clear is not a completion:
//! the GPU can use a cached translation until the system-scope invalidate ends.
#![forbid(unsafe_code)]

use core::sync::atomic::{AtomicU64, Ordering};

pub const PAGE: u64 = 4096;
pub const ROOT: u64 = 2 << 20;
pub const PAGES: usize = (ROOT / PAGE) as usize;

/// The VMA policy is a placement hint. Linux still has to isolate the
/// exact page before we can move it. A child can retain ancestor chains
/// even after its parent has exited.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnonSharing {
    Unlinked,
    Linked { singular: bool, children: u64 },
}

impl AnonSharing {
    pub fn allows_migration(self) -> bool {
        matches!(
            self,
            Self::Unlinked
                | Self::Linked {
                    singular: true,
                    children: 0..=1
                }
        )
    }
}

/// CPU physical addresses reserved for ZONE_DEVICE descriptors. Linux may
/// round the reservation up to a memory section. Padding is never VRAM.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceRange {
    start: u64,
    bytes: u64,
}

impl DeviceRange {
    pub fn new(start: u64, inclusive_end: u64, bytes: u64) -> Option<Self> {
        if bytes == 0
            || !bytes.is_multiple_of(PAGE)
            || !start.is_multiple_of(PAGE)
            || start.checked_add(bytes - 1)? > inclusive_end
        {
            return None;
        }
        Some(Self { start, bytes })
    }

    pub fn pfn(self, offset: u64) -> Option<u64> {
        (offset < self.bytes && offset.is_multiple_of(PAGE)).then(|| (self.start + offset) / PAGE)
    }

    pub fn offset(self, pfn: u64) -> Option<u64> {
        let offset = pfn.checked_mul(PAGE)?.checked_sub(self.start)?;
        (offset < self.bytes).then_some(offset)
    }
}

/// A prior unconfirmed DMA may hold a device page indefinitely. In that
/// case an isolation failure must not spin the CPU on the same fault.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    Resolved,
    Retry,
    BusError,
}

pub fn cpu_fault(
    retire: impl FnOnce() -> bool,
    isolate_and_copy: impl FnOnce() -> Outcome,
    held: impl FnOnce() -> bool,
) -> Fault {
    if !retire() {
        return Fault::Retry;
    }
    match isolate_and_copy() {
        Outcome::Moved => Fault::Resolved,
        Outcome::Retry if !held() => Fault::Retry,
        Outcome::Retry | Outcome::Held | Outcome::Rejected(_) => Fault::BusError,
    }
}

/// One 2 MiB RM allocation. Only its owner can reserve slots or retire
/// the handle. Linux can return a slot from folio_free without taking RM.
pub struct Root {
    base: u64,
    handle: u32,
    used: [AtomicU64; PAGES / 64],
    // A slot is reserved before mmap_lock. Only a successful Linux
    // migration publishes its PFN to the eviction walker.
    resident: [AtomicU64; PAGES / 64],
}

impl Root {
    pub fn new(base: u64, handle: u32, bytes: u64) -> Option<Self> {
        if !base.is_multiple_of(ROOT) || base.checked_add(ROOT)? > bytes {
            return None;
        }
        Some(Self {
            base,
            handle,
            used: [const { AtomicU64::new(0) }; PAGES / 64],
            resident: [const { AtomicU64::new(0) }; PAGES / 64],
        })
    }

    pub fn reserve(&self) -> Option<u64> {
        for (i, word) in self.used.iter().enumerate() {
            // Pair reuse with the previous owner's final release. Another
            // page in the same word can be returned during this operation.
            if let Ok(old) = word.try_update(Ordering::Acquire, Ordering::Relaxed, |old| {
                (old != u64::MAX).then(|| old | (old + 1))
            }) {
                let page = 64 * i as u64 + u64::from(old.trailing_ones());
                return Some(self.base + page * PAGE);
            }
        }
        None
    }

    fn bit(&self, offset: u64) -> Option<(usize, u64)> {
        let delta = offset.checked_sub(self.base)?;
        if delta >= ROOT || !delta.is_multiple_of(PAGE) {
            return None;
        }
        let i = (delta / PAGE) as usize;
        Some((i / 64, 1 << (i % 64)))
    }

    /// The migration holds the locked, initialized device page until
    /// finalize. No return or reuse can race this publication.
    pub fn publish(&self, offset: u64) -> bool {
        let Some((word, bit)) = self.bit(offset) else {
            return false;
        };
        self.used[word].load(Ordering::Acquire) & bit != 0
            && self.resident[word].fetch_or(bit, Ordering::Release) & bit == 0
    }

    pub fn release(&self, offset: u64) -> bool {
        let Some((word, bit)) = self.bit(offset) else {
            return false;
        };
        self.resident[word].fetch_and(!bit, Ordering::Release);
        self.used[word].fetch_and(!bit, Ordering::Release) & bit != 0
    }

    /// A held copy owns its destination until a DMA stop, but Linux was
    /// never given that PFN. Neither it nor a reserved slot can be evicted.
    pub fn resident(&self) -> impl Iterator<Item = u64> + '_ {
        self.occupied().filter(|&offset| {
            self.bit(offset)
                .is_some_and(|(word, bit)| self.resident[word].load(Ordering::Acquire) & bit != 0)
        })
    }

    /// During teardown no new reservations are allowed. A concurrent
    /// folio release can make a yielded offset stale, so the caller must
    /// still isolate the page and recheck the bitmap after this pass.
    pub fn occupied(&self) -> impl Iterator<Item = u64> + '_ {
        (0..PAGES).filter_map(|index| {
            let bits = self.used[index / 64].load(Ordering::Acquire);
            (bits & (1 << (index % 64)) != 0).then_some(self.base + index as u64 * PAGE)
        })
    }

    /// The allocator owner excludes new reservations throughout this
    /// check and removal. Concurrent returns only clear bits.
    pub fn free_handle(&self) -> Option<u32> {
        self.used
            .iter()
            .all(|w| w.load(Ordering::Acquire) == 0)
            .then_some(self.handle)
    }
}

/// The caller owns the actual page reference and DMA mapping in B. Keep them
/// together even after the PTE is gone. Never replay a clear on a reused slot.
pub struct Mapping<S, B> {
    slot: Slot<S>,
    backing: B,
}

enum Slot<S> {
    Mapped(S),
    Cleared,
    // Cleared before this GPU's end-of-life invalidate was issued. An
    // independent callback may clear other slots during or after that wait.
    Batched,
}

impl<S, B> Mapping<S, B> {
    pub fn new(slot: S, backing: B) -> Self {
        Self {
            slot: Slot::Mapped(slot),
            backing,
        }
    }
    pub fn backing(&self) -> &B {
        &self.backing
    }
}

pub trait Invalidate<S> {
    fn clear(&self, slot: &S) -> bool;
    fn flush(&self) -> bool;
}

/// Protected by the interval lock. Starting removal bars new mappings,
/// but CPU notifiers must still invalidate while the GPU can issue DMA.
#[derive(Default)]
pub struct Drain {
    closing: bool,
    offline: bool,
}

impl Drain {
    pub fn accepting(&self) -> bool {
        !self.closing
    }

    /// A replacement GPU can reuse an ID, never this block's MMIO lease.
    pub fn offline(&self) -> bool {
        self.offline
    }

    /// Serialize with the last possible register or BAR1 access. Linux
    /// cannot recycle a mapped page until DMA stop has been confirmed.
    pub fn window_lost(&mut self) {
        self.closing = true;
        self.offline = true;
    }

    pub fn invalidate<S, B>(
        &self,
        io: &impl Invalidate<S>,
        pages: &mut [Option<Mapping<S, B>>],
    ) -> bool {
        if self.offline {
            return pages.iter().all(Option::is_none);
        }
        retire(io, pages)
    }

    /// A device PFN can have aliases at different virtual addresses. Visit
    /// every matching leaf even if an earlier invalidate was unconfirmed.
    pub fn invalidate_matching<S, B>(
        &self,
        io: &impl Invalidate<S>,
        pages: &mut [Option<Mapping<S, B>>],
        matches: impl Fn(&B) -> bool,
    ) -> bool {
        let mut complete = true;
        for page in pages {
            if page.as_ref().is_some_and(|p| matches(p.backing())) {
                complete &= self.invalidate(io, core::slice::from_mut(page));
            }
        }
        complete
    }

    /// Make one attempt while the GPU and its page tables are still live.
    /// Failure keeps the interval closed and the unconfirmed pages pinned.
    pub fn begin<S, B>(
        &mut self,
        io: &impl Invalidate<S>,
        pages: &mut [Option<Mapping<S, B>>],
    ) -> bool {
        self.closing = true;
        self.invalidate(io, pages)
    }

    /// Only after the caller has confirmed that hardware DMA stopped.
    pub fn quiesced<S, B>(&mut self, pages: &mut [Option<Mapping<S, B>>]) {
        self.window_lost();
        pages.fill_with(|| None);
    }
}

/// Clip an exclusive MMU notifier interval to the pages of one aligned root.
/// Unaligned endpoints touch both boundary pages.
pub fn overlap(base: u64, start: u64, end: u64) -> Option<core::ops::Range<usize>> {
    let start = start.max(base);
    let end = end.min(base.checked_add(ROOT)?);
    if start >= end {
        return None;
    }
    Some(((start - base) / PAGE) as usize..(end - base).div_ceil(PAGE) as usize)
}

/// A live GPU must confirm invalidation before a CPU mapping can change
/// (in particular, fork can write-protect it). During removal the MMIO
/// lease lasts only until window_lost. Include each attempt's poll time,
/// starting with the first attempt that observes the end.
#[derive(Default)]
pub struct EndRetry {
    since_ns: Option<u64>,
}

impl EndRetry {
    pub fn again(&mut self, start_ns: u64, now_ns: u64, published: bool) -> bool {
        if !published {
            self.since_ns.get_or_insert(start_ns);
        }
        self.since_ns
            .is_none_or(|since| now_ns.wrapping_sub(since) <= 1_000_000_000)
    }
}

/// Under a single interval lock. Already cleared slots still require a
/// flush. A callback may finish a batched page, but must not remove its
/// batch mark if the callback's own flush fails.
fn clear<S, B>(
    io: &impl Invalidate<S>,
    pages: &mut [Option<Mapping<S, B>>],
    batch: bool,
) -> (bool, bool) {
    let mut flush = false;
    let mut pending = false;
    for page in pages.iter_mut().flatten() {
        if let Slot::Mapped(slot) = &page.slot {
            if !io.clear(slot) {
                pending = true;
                continue;
            }
            page.slot = Slot::Cleared;
        }
        if batch {
            page.slot = Slot::Batched;
        }
        flush = true;
    }
    (flush, pending)
}

/// Under the block lock. On failure retain the backing for every unconfirmed
/// slot, including slots already cleared by an earlier attempt. No allocation,
/// no waiting for the RM or UVM lock, one invalidate per affected GPU block.
pub fn retire<S, B>(io: &impl Invalidate<S>, pages: &mut [Option<Mapping<S, B>>]) -> bool {
    let (flush, pending) = clear(io, pages, false);
    if flush {
        if !io.flush() {
            return false;
        }
        for page in pages {
            if page
                .as_ref()
                .is_some_and(|p| !matches!(p.slot, Slot::Mapped(_)))
            {
                *page = None;
            }
        }
    }
    !pending
}

/// One GPU, all its trees and closed files included. The UVM lock pins
/// the subscriptions across both walks. CPU notifiers can run between
/// the walks and need only the individual interval lock.
#[derive(Default)]
pub struct EndBatch {
    flush: bool,
    pending: bool,
}

impl EndBatch {
    /// Close this block and stage its clears. True if this block can
    /// supply the shared MMIO endpoint for the all-PDB invalidate.
    pub fn collect<S, B>(
        &mut self,
        drain: &mut Drain,
        io: &impl Invalidate<S>,
        pages: &mut [Option<Mapping<S, B>>],
    ) -> bool {
        if drain.offline {
            return false;
        }
        drain.closing = true;
        let (flush, pending) = clear(io, pages, true);
        self.flush |= flush;
        self.pending |= pending;
        flush
    }

    pub fn confirm(self, flush: impl FnOnce() -> bool) -> Option<EndFlush> {
        (!self.flush || flush()).then_some(EndFlush {
            pending: self.pending,
        })
    }
}

/// Only a confirmed pass can release backing. A failed PTE store needs
/// another pass even if every other slot was retired.
pub struct EndFlush {
    pending: bool,
}

impl EndFlush {
    pub fn complete(&self) -> bool {
        !self.pending
    }

    pub fn release<S, B>(&self, drain: &Drain, pages: &mut [Option<Mapping<S, B>>]) {
        if drain.offline {
            return;
        }
        for page in pages {
            if page
                .as_ref()
                .is_some_and(|p| matches!(p.slot, Slot::Batched))
            {
                *page = None;
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transfer {
    ToDevice { dma: u64, vram: u64 },
    ToRam { vram: u64, dma: u64 },
    Zero { vram: u64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyError {
    Rejected(i32),
    Unconfirmed,
}

/// Resources for one migrate_vma transaction. Both pages and the DMA
/// mapping must be reserved before the copy. On a timeout quarantine them
/// together before Linux can unlock or recycle either page.
pub trait Migration {
    fn transfer(&self) -> Transfer;
    fn commit(self) -> bool;
    fn rollback(self);
    fn quarantine(self);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Moved,
    Retry,
    Rejected(i32),
    Held,
}

/// The caller holds the page isolated. Retire all aliases before a CPU
/// fault copies back, including aliases of a tree retained at teardown.
pub fn migrate<M: Migration>(
    transaction: M,
    retire_aliases: impl FnOnce() -> bool,
    copy: impl FnOnce(Transfer) -> Result<(), CopyError>,
) -> Outcome {
    if !retire_aliases() {
        transaction.rollback();
        return Outcome::Retry;
    }
    match copy(transaction.transfer()) {
        Ok(()) => {
            if transaction.commit() {
                Outcome::Moved
            } else {
                Outcome::Retry
            }
        }
        Err(CopyError::Rejected(errno)) => {
            transaction.rollback();
            Outcome::Rejected(errno)
        }
        Err(CopyError::Unconfirmed) => {
            transaction.quarantine();
            Outcome::Held
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::cell::Cell;

    #[test]
    fn fork_sharing_keeps_parent_and_child_in_ram() {
        assert!(AnonSharing::Unlinked.allows_migration());
        for children in [0, 1, 2, u64::MAX] {
            assert!(
                !AnonSharing::Linked {
                    singular: false,
                    children
                }
                .allows_migration()
            );
            assert_eq!(
                AnonSharing::Linked {
                    singular: true,
                    children
                }
                .allows_migration(),
                children <= 1
            );
        }
    }

    #[test]
    fn device_range_excludes_section_padding_and_foreign_pfns() {
        let r = DeviceRange::new(ROOT, ROOT * 3 - 1, ROOT).unwrap();
        for i in 0..PAGES as u64 {
            let p = r.pfn(i * PAGE).unwrap();
            assert_eq!(p, ROOT / PAGE + i);
            assert_eq!(r.offset(p), Some(i * PAGE));
        }
        assert_eq!(r.pfn(ROOT), None);
        assert_eq!(r.pfn(1), None);
        assert_eq!(r.offset(ROOT / PAGE - 1), None);
        assert_eq!(r.offset(ROOT * 2 / PAGE), None);
        assert_eq!(r.offset(u64::MAX), None);
        assert!(DeviceRange::new(ROOT, ROOT + PAGE - 2, PAGE).is_none());
        assert!(DeviceRange::new(u64::MAX - PAGE + 1, u64::MAX, ROOT).is_none());
        assert!(DeviceRange::new(0, ROOT, 0).is_none());
        assert!(DeviceRange::new(1, ROOT, PAGE).is_none());
    }

    #[test]
    fn cpu_fault_drops_mapping_before_isolation_and_handles_quarantine() {
        assert_eq!(cpu_fault(|| false, || panic!(), || panic!()), Fault::Retry);
        let retired = Cell::new(false);
        assert_eq!(
            cpu_fault(
                || {
                    retired.set(true);
                    true
                },
                || {
                    assert!(retired.get());
                    Outcome::Moved
                },
                || panic!()
            ),
            Fault::Resolved
        );
        for (outcome, kept, expected) in [
            (Outcome::Retry, false, Fault::Retry),
            (Outcome::Retry, true, Fault::BusError),
            (Outcome::Rejected(-5), false, Fault::BusError),
            (Outcome::Held, false, Fault::BusError),
        ] {
            assert_eq!(cpu_fault(|| true, || outcome, || kept), expected);
        }
    }

    #[test]
    fn drain_visits_sparse_slots_across_bitmap_words() {
        let root = Root::new(ROOT, 7, ROOT * 2).unwrap();
        let keep = [0, 63, 64, 129, PAGES - 1];
        for _ in 0..PAGES {
            root.reserve().unwrap();
        }
        for index in 0..PAGES {
            if !keep.contains(&index) {
                assert!(root.release(ROOT + index as u64 * PAGE));
            }
        }
        assert!(root.occupied().eq(keep.map(|i| ROOT + i as u64 * PAGE)));
        for offset in root.occupied() {
            assert!(root.release(offset));
        }
        assert_eq!(root.free_handle(), Some(7));
    }

    #[test]
    fn root_rejects_unaligned_or_busy_releases() {
        assert!(Root::new(1, 7, 2 * ROOT).is_none());
        assert!(Root::new(ROOT, 7, 2 * ROOT - 1).is_none());
        let root = Root::new(ROOT, 7, 2 * ROOT).unwrap();
        for i in 0..PAGES {
            assert_eq!(root.reserve(), Some(ROOT + i as u64 * PAGE));
        }
        assert_eq!(root.reserve(), None);
        assert!(!root.release(0));
        assert!(!root.release(ROOT + 1));
        assert!(!root.release(2 * ROOT));
        assert!(root.release(ROOT + 65 * PAGE));
        assert!(!root.release(ROOT + 65 * PAGE));
        assert_eq!(root.reserve(), Some(ROOT + 65 * PAGE));
        assert_eq!(root.free_handle(), None);
        for i in 0..PAGES {
            assert!(root.release(ROOT + i as u64 * PAGE))
        }
        assert_eq!(root.free_handle(), Some(7));
    }

    #[test]
    fn eviction_skips_reserved_and_quarantined_destinations() {
        let root = Root::new(ROOT, 7, 2 * ROOT).unwrap();
        let queued = root.reserve().unwrap();
        let moved = root.reserve().unwrap();
        let held = root.reserve().unwrap();
        assert!(root.publish(moved));
        assert!(!root.publish(moved));
        assert!(!root.publish(ROOT + 3 * PAGE));
        assert!(root.resident().eq([moved]));
        assert!(root.release(moved));
        assert!(root.resident().next().is_none());
        assert_eq!(root.reserve(), Some(moved));
        assert!(root.resident().next().is_none());
        assert!(root.release(moved));
        assert!(root.release(queued));
        assert_eq!(root.free_handle(), None);
        assert!(root.release(held));
        assert_eq!(root.free_handle(), Some(7));
    }

    #[test]
    fn concurrent_folio_returns_do_not_lose_slots() {
        extern crate std;
        let root = Root::new(0, 42, ROOT).unwrap();
        for _ in 0..PAGES {
            root.reserve().unwrap();
        }
        std::thread::scope(|scope| {
            for lane in 0..4 {
                let root = &root;
                scope.spawn(move || {
                    for i in (lane..PAGES).step_by(4) {
                        assert!(root.release(i as u64 * PAGE));
                    }
                });
            }
        });
        assert_eq!(root.free_handle(), Some(42));
        for i in 0..PAGES {
            assert_eq!(root.reserve(), Some(i as u64 * PAGE));
        }
        assert_eq!(root.reserve(), None);
    }

    #[test]
    fn invalidation_clips_exclusive_endpoints() {
        assert_eq!(overlap(ROOT, 0, ROOT), None);
        assert_eq!(overlap(ROOT, ROOT, ROOT), None);
        assert_eq!(overlap(ROOT, 0, ROOT + PAGE), Some(0..1));
        assert_eq!(overlap(ROOT, ROOT + PAGE - 1, ROOT + PAGE + 1), Some(0..2));
        assert_eq!(overlap(ROOT, 2 * ROOT - 1, u64::MAX), Some(511..512));
        assert_eq!(overlap(ROOT, 2 * ROOT, u64::MAX), None);
    }

    struct Device {
        clear: Cell<u8>,
        denied: Cell<u8>,
        flushes: Cell<u8>,
        timeout: Cell<bool>,
    }
    impl Invalidate<u8> for Device {
        fn clear(&self, slot: &u8) -> bool {
            self.clear.set(self.clear.get() | *slot);
            self.denied.get() & *slot == 0
        }
        fn flush(&self) -> bool {
            self.flushes.set(self.flushes.get() + 1);
            !self.timeout.get()
        }
    }

    #[test]
    fn live_gpu_retries_without_limit_then_counts_first_ending_wait() {
        let mut retry = EndRetry::default();
        assert!(retry.again(0, 9_000_000_000, true));
        assert!(retry.again(10_000_000_000, 10_900_000_000, false));
        assert!(retry.again(10_910_000_000, 11_000_000_000, false));
        assert!(!retry.again(11_000_000_000, 11_000_000_001, false));
        // A new GPU at this ID cannot extend the old block's deadline.
        assert!(!retry.again(11_000_000_002, 11_000_000_003, true));
        assert!(!EndRetry::default().again(1, 1_000_000_002, false));
    }

    #[test]
    fn gpu_end_batches_trees_and_retains_unconfirmed_pages_across_id_reuse() {
        let dev = Device {
            clear: Cell::new(0),
            denied: Cell::new(0),
            flushes: Cell::new(0),
            timeout: Cell::new(true),
        };
        let mut active = Drain::default();
        let mut kept = Drain::default();
        let mut first = [Some(Mapping::new(1, 1))];
        let mut second = [Some(Mapping::new(2, 2))];
        let mut batch = EndBatch::default();
        assert!(batch.collect(&mut active, &dev, &mut first));
        assert!(batch.collect(&mut kept, &dev, &mut second));
        assert!(!active.accepting() && !kept.accepting());
        assert_eq!(dev.clear.replace(0), 3);
        assert!(batch.confirm(|| dev.flush()).is_none());
        assert_eq!(dev.flushes.get(), 1);
        assert!(first[0].is_some() && second[0].is_some());

        // An offline block from an earlier lease cannot join the flush or
        // consume its success even when its clear previously succeeded.
        kept.window_lost();
        assert!(kept.offline());
        dev.timeout.set(false);
        let mut retry = EndBatch::default();
        assert!(retry.collect(&mut active, &dev, &mut first));
        assert!(!retry.collect(&mut kept, &dev, &mut second));
        let confirmed = retry.confirm(|| dev.flush()).unwrap();
        assert!(confirmed.complete());
        confirmed.release(&active, &mut first);
        confirmed.release(&kept, &mut second);
        assert!(first[0].is_none() && second[0].is_some());
        assert_eq!((dev.clear.get(), dev.flushes.get()), (0, 2));
        kept.quiesced(&mut second);
        assert!(second[0].is_none());
    }

    #[test]
    fn gpu_end_does_not_release_a_callback_clear_after_the_flush() {
        let dev = Device {
            clear: Cell::new(0),
            denied: Cell::new(2),
            flushes: Cell::new(0),
            timeout: Cell::new(false),
        };
        let mut drain = Drain::default();
        let mut pages = [1, 2].map(|n| Some(Mapping::new(n, n)));
        let mut batch = EndBatch::default();
        assert!(batch.collect(&mut drain, &dev, &mut pages));
        let flush = batch.confirm(|| dev.flush()).unwrap();
        assert!(!flush.complete());

        // The notifier has its own lock. It clears the other slot after
        // the batch flush, but its own invalidate is not confirmed.
        dev.denied.set(0);
        dev.timeout.set(true);
        assert!(!drain.invalidate(&dev, &mut pages));
        flush.release(&drain, &mut pages);
        assert!(pages[0].is_none() && pages[1].is_some());
        let mut retry = EndBatch::default();
        assert!(retry.collect(&mut drain, &dev, &mut pages));
        dev.timeout.set(false);
        let flush = retry.confirm(|| dev.flush()).unwrap();
        assert!(flush.complete());
        flush.release(&drain, &mut pages);
        assert!(pages.iter().all(Option::is_none));
        let mut empty = EndBatch::default();
        assert!(!empty.collect(&mut drain, &dev, &mut pages));
        assert!(
            empty
                .confirm(|| panic!("empty GPU flush"))
                .unwrap()
                .complete()
        );
    }

    #[test]
    fn alias_retirement_visits_later_aliases_and_preserves_unrelated_pages() {
        let dev = Device {
            clear: Cell::new(0),
            denied: Cell::new(1),
            flushes: Cell::new(0),
            timeout: Cell::new(false),
        };
        let mut drain = Drain::default();
        let mut pages =
            [(1, 42), (2, 7), (4, 42)].map(|(slot, frame)| Some(Mapping::new(slot, frame)));
        assert!(!drain.invalidate_matching(&dev, &mut pages, |p| *p == 42));
        assert_eq!(dev.clear.replace(0), 5);
        assert_eq!(pages.each_ref().map(Option::is_some), [true, true, false]);
        drain.window_lost();
        assert!(!drain.invalidate_matching(&dev, &mut pages, |p| *p == 42));
        assert!(drain.invalidate_matching(&dev, &mut pages, |p| *p == 99));
        assert_eq!(dev.clear.get(), 0);
    }

    #[test]
    fn only_confirmed_pages_drop_and_cleared_slots_are_not_rewritten() {
        let dev = Device {
            clear: Cell::new(0),
            denied: Cell::new(2),
            flushes: Cell::new(0),
            timeout: Cell::new(true),
        };
        let mut pages = [1, 2, 4, 8].map(|n| Some(Mapping::new(n, n)));
        assert!(!retire(&dev, &mut pages[..3]));
        assert_eq!(dev.clear.replace(0), 7);
        assert!(pages.iter().all(Option::is_some));
        dev.timeout.set(false);
        assert!(!retire(&dev, &mut pages[..3]));
        assert_eq!(dev.clear.replace(0), 2);
        assert_eq!(
            pages.each_ref().map(Option::is_some),
            [false, true, false, true]
        );
        dev.denied.set(0);
        assert!(retire(&dev, &mut pages[..3]));
        assert_eq!(dev.clear.get(), 2);
        assert_eq!(*pages[3].as_ref().unwrap().backing(), 8);
        assert!(retire(&dev, &mut pages[..3]));
        assert_eq!(dev.flushes.get(), 3);
    }

    #[test]
    fn shutdown_does_not_acknowledge_a_failed_invalidate() {
        let dev = Device {
            clear: Cell::new(0),
            denied: Cell::new(0),
            flushes: Cell::new(0),
            timeout: Cell::new(true),
        };
        let mut drain = Drain::default();
        let mut pages = [1, 2].map(|n| Some(Mapping::new(n, n)));
        assert!(drain.accepting());
        assert!(!drain.begin(&dev, &mut pages));
        assert!(!drain.accepting());
        assert!(!retire(&dev, &mut pages[..1]));
        assert!(pages.iter().all(Option::is_some));
        dev.timeout.set(false);
        assert!(retire(&dev, &mut pages[..1]));
        assert!(pages[0].is_none() && pages[1].is_some());
        assert!(drain.begin(&dev, &mut pages));
        assert!(pages.iter().all(Option::is_none));
        assert_eq!(dev.flushes.get(), 4);
    }

    #[test]
    fn lost_window_blocks_mmio_without_releasing_a_page_early() {
        let dev = Device {
            clear: Cell::new(0),
            denied: Cell::new(0),
            flushes: Cell::new(0),
            timeout: Cell::new(false),
        };
        let mut drain = Drain::default();
        let mut pages = [Some(Mapping::new(1, 1)), None];
        drain.window_lost();
        assert!(!drain.accepting());
        assert!(!drain.invalidate(&dev, &mut pages[..1]));
        assert!(drain.invalidate(&dev, &mut pages[1..]));
        assert!(!drain.begin(&dev, &mut pages));
        assert!(pages[0].is_some());
        drain.quiesced(&mut pages);
        assert!(drain.begin(&dev, &mut pages));
        assert_eq!((dev.clear.get(), dev.flushes.get()), (0, 0));
    }

    #[test]
    fn confirmed_dma_stop_drains_without_touching_an_offline_gpu() {
        let dev = Device {
            clear: Cell::new(0),
            denied: Cell::new(1),
            flushes: Cell::new(0),
            timeout: Cell::new(true),
        };
        let mut drain = Drain::default();
        let mut pages = [Some(Mapping::new(1, 1))];
        drain.quiesced(&mut pages);
        assert!(!drain.accepting());
        assert!(retire(&dev, &mut pages));
        assert!(drain.begin(&dev, &mut pages));
        assert!(pages[0].is_none());
        assert_eq!((dev.clear.get(), dev.flushes.get()), (0, 0));
    }

    struct Move<'a>(&'a Cell<&'static str>, bool);
    impl Migration for Move<'_> {
        fn transfer(&self) -> Transfer {
            Transfer::ToRam {
                vram: PAGE,
                dma: 2 * PAGE,
            }
        }
        fn commit(self) -> bool {
            self.0.set("commit");
            self.1
        }
        fn rollback(self) {
            self.0.set("rollback")
        }
        fn quarantine(self) {
            self.0.set("held")
        }
    }
    #[test]
    fn device_fault_never_reads_before_retire_or_commits_an_uncertain_copy() {
        let state = Cell::new("");
        assert_eq!(
            migrate(Move(&state, true), || false, |_| panic!()),
            Outcome::Retry
        );
        assert_eq!(state.get(), "rollback");
        for (copy, accepted, expected, resource) in [
            (Ok(()), true, Outcome::Moved, "commit"),
            (Ok(()), false, Outcome::Retry, "commit"),
            (
                Err(CopyError::Rejected(-5)),
                true,
                Outcome::Rejected(-5),
                "rollback",
            ),
            (Err(CopyError::Unconfirmed), true, Outcome::Held, "held"),
        ] {
            let actual = migrate(
                Move(&state, accepted),
                || {
                    state.set("retired");
                    true
                },
                |direction| {
                    assert_eq!(state.get(), "retired");
                    assert_eq!(
                        direction,
                        Transfer::ToRam {
                            vram: PAGE,
                            dma: 2 * PAGE
                        }
                    );
                    state.set("submitted");
                    copy
                },
            );
            assert_eq!((actual, state.get()), (expected, resource));
        }
    }
}
