//! HMM H3b: the replayable faults on pageable addresses that the R620 fault servicer deferred
//! ([`super::r620_service::Serviced::Deferred`]) and the driver resolves outside the pass, as pure code. The kernel side
//! keeps one [`DeferredPages`] for all GPUs under the UVM lock, answers [`DeferredPages::on_fault`] from
//! `ServiceIo::service_fault`, takes the queued pages after the pass ([`DeferredPages::next_queued`]) and records each
//! one's outcome ([`DeferredPages::resolved`]).
//!
//! Stock has no such table: it services a pageable fault inside the pass, under the mm's `mmap_lock`
//! (`service_fault_batch_dispatch` -> `uvm_hmm_va_block_find_create`, uvm_gpu_replayable_faults.c:1970-1974 [OGKM
//! 615]). nvidia_rs's pass runs under locks that must not be held across `mmap_lock` or `hmm_range_fault`, so a fault
//! there is replayed unserviced, the page resolved after the pass, and the GPU's next fault on it answered from here.
#![forbid(unsafe_code)]

use super::r620_service::Serviced;

/// Pages deferred at once, over all GPUs and VA spaces. A fault on a further page is deferred without an entry: the
/// GPU faults on it again after the replay, and it is queued once an entry is free.
pub const DEFERRED_PAGES: usize = 64;

/// One page of one GPU VA space: the GPU, the VA space's name in the instance table (`va_space_key` of its tree's
/// root) and the page's address (4 KiB aligned).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageKey {
    pub gpu: u32,
    pub va_space: u64,
    pub page: u64,
}

/// What became of a deferred page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Waiting for the driver.
    Queued,
    /// Taken by the driver ([`DeferredPages::next_queued`]) and not answered yet.
    Resolving,
    /// The page is mapped in the VA space's tree: the GPU's next fault on it is replayed.
    Mapped,
    /// The page could not be resolved (no valid VMA, `hmm_range_fault` failed): the GPU's next fault on it is handled
    /// as one outside any VA range (stock's `NV_ERR_INVALID_ADDRESS` from `uvm_hmm_va_block_find_create`).
    Failed,
    /// A failed page already answered [`Serviced::NotManaged`] in the current fault-service pass: stays
    /// [`Serviced::NotManaged`] for duplicate entries and `cancel_precise` re-fetches within the same pass until
    /// [`DeferredPages::clear_cancelling`] runs at pass end, preventing `cancel_precise` from re-deferring it forever.
    Cancelling,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Entry {
    key: PageKey,
    write: bool,
    state: State,
    generation: u64,
}

/// Identity of one attempt, including when the same GPU root and page
/// are queued again while a worker has dropped the UVM lock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Resolution {
    key: PageKey,
    write: bool,
    slot: usize,
    generation: u64,
}

impl Resolution {
    pub fn key(self) -> PageKey {
        self.key
    }
    pub fn write(self) -> bool {
        self.write
    }

    pub fn slot(self) -> usize {
        self.slot
    }

    pub fn generation(self) -> u64 {
        self.generation
    }
}

/// The deferred pages. Valid all-`None`.
#[derive(Clone, Copy, Debug)]
pub struct DeferredPages {
    entries: [Option<Entry>; DEFERRED_PAGES],
    cursor: usize,
    generation: u64,
}

impl Default for DeferredPages {
    fn default() -> Self {
        Self::EMPTY
    }
}

impl DeferredPages {
    pub const EMPTY: Self = Self {
        entries: [None; DEFERRED_PAGES],
        cursor: 0,
        generation: 0,
    };

    fn find(&self, key: &PageKey) -> Option<usize> {
        self.entries
            .iter()
            .position(|e| e.is_some_and(|e| e.key == *key))
    }

    /// The answer to a replayable fault on pageable page `key` (`write`: a write or atomic access):
    /// - a page the driver mapped: [`Serviced::Mapped`], and the entry goes (a further fault there, after an
    ///   invalidation, is deferred again);
    /// - a page the driver failed on: [`Serviced::NotManaged`], and the entry becomes [`State::Cancelling`]: every
    ///   later fault there in the same pass is also [`Serviced::NotManaged`], until [`DeferredPages::clear_cancelling`]
    ///   drops it at pass end;
    /// - otherwise [`Serviced::Deferred`], the page queued (once; a write fault on a page queued for a read makes it a
    ///   write). With every entry taken, an answered one (mapped or failed, which no later fault may come for) makes
    ///   room; a cancelling entry is not reused, it is only dropped by `clear_cancelling`. With every entry still
    ///   queued, resolving or cancelling, the page is not queued now and its next fault, after the replay, tries again.
    pub fn on_fault(&mut self, key: PageKey, write: bool) -> Serviced {
        if let Some(i) = self.find(&key) {
            if let Some(e) = self.entries[i].as_mut() {
                return match e.state {
                    State::Mapped if write && !e.write => {
                        // mapped read-only: resolved again for the write
                        e.write = true;
                        e.state = State::Queued;
                        Serviced::Deferred
                    }
                    State::Mapped => {
                        self.entries[i] = None;
                        Serviced::Mapped
                    }
                    State::Failed => {
                        e.state = State::Cancelling;
                        Serviced::NotManaged
                    }
                    State::Cancelling => Serviced::NotManaged,
                    State::Queued | State::Resolving => {
                        e.write |= write;
                        Serviced::Deferred
                    }
                };
            }
        }
        let free = self.entries.iter().position(|e| e.is_none()).or_else(|| {
            self.entries
                .iter()
                .position(|e| e.is_some_and(|e| matches!(e.state, State::Mapped | State::Failed)))
        });
        if let Some(slot) = free.map(|i| &mut self.entries[i]) {
            *slot = Some(Entry {
                key,
                write,
                state: State::Queued,
                generation: 0,
            });
        }
        Serviced::Deferred
    }

    /// The next queued page for the driver, now [`State::Resolving`], with whether it is resolved for a write.
    pub fn next_queued(&mut self) -> Option<(PageKey, bool)> {
        self.take().map(|r| (r.key, r.write))
    }

    /// Take a page for resolution outside the lock. Never recycle an
    /// attempt number, even when the page is retried in the same slot.
    pub fn take(&mut self) -> Option<Resolution> {
        // A contended page is requeued every pass. Give the next fault
        // a turn even when the worker can service only one page per tick.
        for offset in 0..DEFERRED_PAGES {
            let slot = (self.cursor + offset) % DEFERRED_PAGES;
            let entry = &mut self.entries[slot];
            let Some(e) = entry.as_mut().filter(|e| e.state == State::Queued) else {
                continue;
            };
            let Some(generation) = self.generation.checked_add(1) else {
                e.state = State::Failed;
                continue;
            };
            self.cursor = (slot + 1) % DEFERRED_PAGES;
            self.generation = generation;
            e.generation = generation;
            e.state = State::Resolving;
            return Some(Resolution {
                key: e.key,
                write: e.write,
                slot,
                generation,
            });
        }
        None
    }

    pub fn resolving(&self, r: Resolution) -> bool {
        self.entries[r.slot].is_some_and(|e| {
            e.key == r.key && e.state == State::Resolving && e.generation == r.generation
        })
    }

    /// The interval can be invalidated without the UVM lock. The caller
    /// checks this exact publication against the interval's live leaf.
    pub fn mapped(&self, key: PageKey) -> Option<Resolution> {
        let slot = self.find(&key)?;
        let e = self.entries[slot]?;
        (e.state == State::Mapped).then_some(Resolution {
            key,
            write: e.write,
            slot,
            generation: e.generation,
        })
    }

    pub fn finish(&mut self, r: Resolution, mapped: bool) -> bool {
        if !self.resolving(r) {
            return false;
        }
        self.resolved(r.key, r.write, mapped);
        true
    }

    /// The driver's outcome for a page it took: mapped (`true`) or failed. A page that went meanwhile
    /// ([`Self::forget_va_space`]) is not recorded again. A write fault that arrived while a read was resolving queues
    /// the page again instead of marking it mapped (`write` is what was resolved).
    pub fn resolved(&mut self, key: PageKey, write: bool, mapped: bool) {
        let Some(i) = self.find(&key) else {
            return;
        };
        let Some(e) = self.entries[i].as_mut() else {
            return;
        };
        if e.state != State::Resolving {
            return;
        }
        e.state = if !mapped {
            State::Failed
        } else if e.write && !write {
            State::Queued
        } else {
            State::Mapped
        };
    }

    /// A page the driver took but could not finish now (its locks were busy, or the page changed while it was
    /// resolved): queued again, for the next pass.
    pub fn requeue(&mut self, key: PageKey) {
        if let Some(e) = self
            .find(&key)
            .and_then(|i| self.entries[i].as_mut())
            .filter(|e| e.state == State::Resolving)
        {
            e.state = State::Queued;
        }
    }

    /// Every page still being resolved goes back to the queue: the driver's pass that took them ended without
    /// answering them (its locks were busy). The driver calls it before it takes pages again.
    pub fn requeue_resolving(&mut self) {
        for e in self.entries.iter_mut().flatten() {
            if e.state == State::Resolving {
                e.state = State::Queued;
            }
        }
    }

    /// The page's mapping went (an invalidation): a later fault there is deferred and resolved again.
    pub fn invalidated(&mut self, key: PageKey) {
        if let Some(i) = self
            .find(&key)
            .filter(|&i| self.entries[i].is_some_and(|e| e.state == State::Mapped))
        {
            self.entries[i] = None;
        }
    }

    /// Clears every [`State::Cancelling`] entry at the end of a fault-service pass so a later pass treats a fresh
    /// fault on that page as a new attempt.
    pub fn clear_cancelling(&mut self) {
        for e in self.entries.iter_mut() {
            if e.is_some_and(|e| e.state == State::Cancelling) {
                *e = None;
            }
        }
    }

    /// A UVM range takes over every 4 KiB page touching the inclusive byte
    /// span `[start, end]`. Discard pending attempts as well as cached answers.
    /// Preserve the generation counter so a late worker cannot publish after
    /// the same page and queue slot are reused.
    pub fn forget_range(&mut self, gpu: u32, va_space: u64, start: u64, end: u64) {
        if start > end {
            return;
        }
        let first = start & !(super::mmu_v2::PAGE_4K - 1);
        for slot in &mut self.entries {
            if slot.is_some_and(|e| {
                e.key.gpu == gpu
                    && e.key.va_space == va_space
                    && (first..=end).contains(&e.key.page)
            }) {
                *slot = None;
            }
        }
    }

    /// Every page of the GPU VA space `va_space` on `gpu` goes: its tree is gone.
    pub fn forget_va_space(&mut self, gpu: u32, va_space: u64) {
        self.forget_range(gpu, va_space, 0, u64::MAX);
    }

    /// Whether any page waits for the driver.
    pub fn has_queued(&self) -> bool {
        self.entries
            .iter()
            .flatten()
            .any(|e| e.state == State::Queued)
    }

    /// The state of `key`, if it has an entry.
    pub fn state(&self, key: &PageKey) -> Option<State> {
        self.find(key)
            .and_then(|i| self.entries[i])
            .map(|e| e.state)
    }
}
