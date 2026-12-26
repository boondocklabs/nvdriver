// SPDX-License-Identifier: MIT
//! Interval tracking for one GPU VA block. Callback order is interval -> PCI
//! invalidate. Neither RM nor UVM may be acquired inside an invalidation.
use super::{bindings as b, KBox, MmWithUser, Opaque, RmapiGuard, GFP_KERNEL_ACCOUNT};
use crate::nv_rs_core::uvm::hmm_migration::{self as hm, Mapping, PAGE, ROOT};
use crate::{
    ga10x_mem::HostMmu,
    uvm_node::{HmmLeaf, HmmPublication},
};
use core::{cell::UnsafeCell, ffi::c_void, ptr, sync::atomic::Ordering};
use kernel::{alloc::KVVec, static_lock_class};

struct State<B> {
    pages: KVVec<Option<Mapping<(HmmLeaf, HmmPublication), B>>>,
    invalidating: usize,
    drain: hm::Drain,
}

// First field is Linux's stable callback address. Opaque permits Linux to
// update the notifier while we have shared access to the rest of the block.
#[repr(C)]
struct Block<B> {
    notifier: Opaque<b::mmu_interval_notifier>,
    lock: Opaque<b::mutex>,
    state: UnsafeCell<State<B>>,
    start: u64,
    end: u64,
    owner: *mut c_void,
    mmu: HostMmu,
}

impl<B: Send> Block<B> {
    fn locked<T>(&self, f: impl FnOnce(&mut State<B>) -> T) -> T {
        struct Unlock(*mut b::mutex);
        impl Drop for Unlock {
            fn drop(&mut self) {
                // SAFETY: Paired with the acquisition below.
                unsafe { b::mutex_unlock(self.0) }
            }
        }
        // SAFETY: Initialized before publication. This is the only access to state.
        unsafe { b::mutex_lock(self.lock.get()) };
        let _unlock = Unlock(self.lock.get());
        f(unsafe { &mut *self.state.get() })
    }

    const OPS: b::mmu_interval_notifier_ops = b::mmu_interval_notifier_ops {
        invalidate: Some(Self::invalidate),
        // The optional split callback fields differ between Linux versions.
        ..unsafe { core::mem::zeroed() }
    };

    // Only the Linux callback boundary uses the kernel calling convention.
    unsafe extern "C" fn invalidate(
        notifier: *mut b::mmu_interval_notifier,
        range: *const b::mmu_notifier_range,
        seq: kernel::ffi::c_ulong,
    ) -> bool {
        // SAFETY: Linux pins the subscription through callback return. The
        // notifier is the first field and range is live for this call.
        let block = unsafe { &*notifier.cast::<Self>() };
        let range = unsafe { &*range };
        if matches!(
            range.event,
            b::mmu_notifier_event_MMU_NOTIFY_SOFT_DIRTY | b::mmu_notifier_event_MMU_NOTIFY_RELEASE
        ) {
            return true;
        }
        let own = !block.owner.is_null()
            && range.owner == block.owner
            && matches!(
                range.event,
                b::mmu_notifier_event_MMU_NOTIFY_MIGRATE
                    | b::mmu_notifier_event_MMU_NOTIFY_EXCLUSIVE
            );
        if !own && range.flags & b::MMU_NOTIFIER_RANGE_BLOCKABLE == 0 {
            return false;
        }
        let base = block.start;
        let affected = hm::overlap(
            base,
            block.start.max(range.start as u64),
            block.end.min(range.end as u64),
        );
        block.locked(|state| {
            // SAFETY: mmu_interval_set_seq under the same lock as publish.
            unsafe { ptr::write_volatile(&raw mut (*notifier).invalidate_seq, seq) };
            if !own && affected.is_some() {
                state.invalidating += 1;
            }
        });
        // Our own migration already retires all aliases. Still advance the
        // sequence so a concurrent resolver cannot publish the old PFN.
        if own {
            return true;
        }
        let Some(indices) = affected else { return true };
        loop {
            let done = block.locked(|state| {
                if state
                    .drain
                    .invalidate(&block.mmu, &mut state.pages[indices.clone()])
                {
                    state.invalidating -= 1;
                    true
                } else {
                    false
                }
            });
            if done {
                return true;
            }
            // SAFETY: Blockable notification. Never sleep holding the block mutex.
            unsafe { b::msleep(1) };
        }
    }
}

/// Holds a pinned subscription and its page references. B owns a page and
/// any DMA mapping. Its destructor may not acquire RM or UVM.
pub(super) struct Interval<B: Send> {
    block: KBox<Block<B>>,
}

impl<B: Send> Interval<B> {
    /// # Safety
    /// Register outside RM/UVM. Keep the PCI lease and every published leaf live
    /// until callbacks drain. Owner is null or the pagemap's stable owner token.
    pub(super) unsafe fn insert(
        mm: &MmWithUser,
        start: u64,
        end: u64,
        owner: *mut c_void,
        mmu: HostMmu,
    ) -> Result<Self, i32> {
        if start >= end
            || (start | end) & (PAGE - 1) != 0
            || start / ROOT != (end - 1) / ROOT
            || kernel::page::PAGE_SIZE != PAGE as usize
        {
            return Err(-(b::EINVAL as i32));
        }
        let count = ((end - start) / PAGE) as usize;
        let mut pages =
            KVVec::with_capacity(count, GFP_KERNEL_ACCOUNT).map_err(|_| -(b::ENOMEM as i32))?;
        for _ in 0..count {
            pages
                .push_within_capacity(None)
                .map_err(|_| -(b::ENOMEM as i32))?;
        }
        let block = KBox::new(
            Block {
                notifier: Opaque::uninit(),
                lock: Opaque::uninit(),
                state: UnsafeCell::new(State {
                    pages,
                    invalidating: 0,
                    drain: hm::Drain::default(),
                }),
                start,
                end,
                owner,
                mmu,
            },
            GFP_KERNEL_ACCOUNT,
        )
        .map_err(|_| -(b::ENOMEM as i32))?;
        // SAFETY: KBox provides a stable address. The mutex and empty block
        // are initialized before Linux can publish this subscription.
        unsafe {
            b::__mutex_init(
                block.lock.get(),
                c"nv_rs_hmm_interval".as_ptr().cast(),
                static_lock_class!().as_ptr(),
            );
            let rc = b::mmu_interval_notifier_insert(
                block.notifier.get(),
                mm.as_raw(),
                start as _,
                (end - start) as _,
                &Block::<B>::OPS,
            );
            if rc != 0 {
                b::mutex_destroy(block.lock.get());
                return Err(rc);
            }
        }
        Ok(Self { block })
    }

    pub(super) fn begin(&self) -> kernel::ffi::c_ulong {
        // SAFETY: Self pins the registered notifier. No driver locks here.
        unsafe { b::mmu_interval_read_begin(self.block.notifier.get()) }
    }

    /// Recheck the PFN's sequence before the first PTE store. Record the
    /// backing even if installation fails partway through publishing it.
    ///
    /// # Safety
    /// The caller holds RM and UVM, owns the resolving fault and only supplies
    /// a target backed by B in this GPU's address space. The tree and its leaf
    /// remain live through removal of this interval.
    pub(super) unsafe fn publish(
        &self,
        seq: kernel::ffi::c_ulong,
        request: crate::nv_rs_core::uvm::hmm_faults::Resolution,
        token: u64,
        file: &crate::uvm_node::UvmFile,
        target: crate::uvm_node::HmmTarget,
        writable: bool,
        backing: B,
    ) -> Result<bool, B> {
        let key = request.key();
        if request.write() && !writable {
            return Err(backing);
        }
        // SAFETY: RM and UVM are held. Reject an old attempt before even
        // preparing a table in a replacement address space.
        let Some(publication) = (unsafe { crate::uvm_node::hmm_publication(request) }) else {
            return Err(backing);
        };
        let address = key.page;
        let block = &self.block;
        let Some(leaf) = (unsafe { crate::uvm_node::prepare_hmm_leaf(token, key, file) }) else {
            return Err(backing);
        };
        block.locked(|state| {
            if address < block.start
                || address >= block.end
                || address & (PAGE - 1) != 0
                || state.invalidating != 0
                || !state.drain.accepting()
                || unsafe { ptr::read_volatile(&raw const (*block.notifier.get()).invalidate_seq) }
                    != seq
            {
                return Err(backing);
            }
            let entry = &mut state.pages[((address - block.start) / PAGE) as usize];
            if entry.is_some() || !unsafe { crate::uvm_node::hmm_leaf_empty(token, address) } {
                return Err(backing);
            }
            *entry = Some(Mapping::new((leaf, publication), backing));
            // Publish ownership first: even an uncertain store needs retirement.
            let written =
                unsafe { crate::uvm_node::publish_hmm_leaf(token, address, target, writable) };
            Ok(written && block.mmu.retire_hmm())
        })
    }

    /// One pass for a device-private CPU fault. Retry before copying when
    /// a different invalidation is active or GPU completion is uncertain.
    pub(super) fn retire_page(&self, address: u64) -> bool {
        let block = &self.block;
        if address < block.start || address >= block.end {
            return true;
        }
        let i = ((address - block.start) / PAGE) as usize;
        block.locked(|s| s.invalidating == 0 && s.drain.invalidate(&block.mmu, &mut s.pages[i..=i]))
    }

    /// Call before withdrawing the GPU's invalidate path. On failure
    /// retain the interval and retry without holding RM or UVM.
    #[must_use]
    pub(super) fn try_end(&self) -> bool {
        self.block
            .locked(|s| s.drain.begin(&self.block.mmu, &mut s.pages))
    }

    /// # Safety
    /// Only after hardware confirms the GPU can no longer issue DMA.
    pub(super) unsafe fn quiesced(&self) {
        self.block.locked(|s| s.drain.quiesced(&mut s.pages));
    }
}

impl<B: Send> Drop for Interval<B> {
    fn drop(&mut self) {
        let block = &self.block;
        // Stop publication and drain GPU translations before removing the
        // notifier. Never recycle a page of a GPU without a confirmed stop.
        while !self.try_end() {
            // SAFETY: Subscription removal is a sleepable operation with no driver locks.
            unsafe { b::msleep(1) };
        }
        // SAFETY: Removal waits for in-flight callbacks. No driver lock held.
        unsafe { b::mmu_interval_notifier_remove(block.notifier.get()) };
        // SAFETY: the subscription has drained, and try_end released every page.
        unsafe { b::mutex_destroy(block.lock.get()) };
    }
}

#[cfg(all(CONFIG_DEVICE_PRIVATE, CONFIG_MIGRATION, nv_rs_migrate_device_range))]
pub(super) mod device {
    use super::*;
    use crate::rmapi_node;
    use kernel::ffi::c_ulong;

    #[allow(non_camel_case_types)]
    mod linux {
        use kernel::bindings::{mmu_interval_notifier, page, vm_area_struct};
        include!(env!("NV_RS_HMM_BINDINGS"));
    }

    use crate::nv_rs_core::uvm::hmm_faults::Resolution;
    use crate::uvm_page_native::{PinnedSystemRoot, SystemPageRef};

    /// The page, coherent DMA mapping, device and module references travel
    /// together until the interval confirms GPU retirement.
    pub(crate) struct SystemPage(PinnedSystemRoot);

    // SAFETY: only the owned DMA mapping moves. Its release is valid in any
    // process context, including a blockable MMU notifier callback.
    unsafe impl Send for SystemPage {}

    // Each tree owns its subscriptions, independently of the 64 reusable
    // fault tickets. The UVM lock serializes the lists. Linux callbacks
    // only see the separately pinned Block, never a list link or tree.
    struct Record {
        interval: Interval<SystemPage>,
        next: *mut Record,
    }

    pub(crate) struct Subscriptions(*mut Record);
    static mut RETIRED: Subscriptions = Subscriptions::EMPTY;

    impl Subscriptions {
        pub(crate) const EMPTY: Self = Self(ptr::null_mut());

        fn push(&mut self, mut record: KBox<Record>) {
            record.next = self.0;
            self.0 = KBox::into_raw(record);
        }

        // SAFETY: callers hold UVM. Removal transfers the unique allocation.
        fn pop(&mut self) -> Option<KBox<Record>> {
            if self.0.is_null() {
                return None;
            }
            let mut record = unsafe { KBox::from_raw(self.0) };
            self.0 = record.next;
            record.next = ptr::null_mut();
            Some(record)
        }

        /// A write upgrade, or a replay after a lost answer, must retire
        /// the old leaf before installing a new translation at this VA.
        fn replace(&mut self, address: u64) -> bool {
            let mut link = &mut self.0;
            while !link.is_null() {
                // SAFETY: UVM pins every record, callbacks use only Block.
                let record = unsafe { &mut **link };
                if record.interval.block.start != address {
                    link = &mut record.next;
                    continue;
                }
                if !record.interval.try_end() {
                    return false;
                }
                let old = core::mem::replace(link, record.next);
                // SAFETY: unlinked under UVM. Drop the notifier outside it.
                unsafe { (*ptr::addr_of_mut!(RETIRED)).push(KBox::from_raw(old)) };
                super::super::workers::schedule_deferred_drain();
                break;
            }
            true
        }

        /// The window is going away. Serialize with the last BAR1 access.
        /// Keep unconfirmed DMA pinned until the tree itself can retire.
        pub(crate) fn window_lost(&mut self) {
            let mut link = self.0;
            while !link.is_null() {
                // SAFETY: caller holds UVM until window loss is recorded.
                let record = unsafe { &*link };
                let block = &record.interval.block;
                block.locked(|s| {
                    // This is the final opportunity to flush before the BAR
                    // disappears. Failed mappings stay pinned until detach.
                    let _ = s.drain.begin(&block.mmu, &mut s.pages);
                    s.drain.window_lost();
                });
                link = record.next;
            }
        }

        /// # Safety
        /// UVM held. The tree's root has been retired and invalidated or
        /// GPU DMA has stopped. No callback may use a leaf after this point.
        pub(crate) unsafe fn detach(&mut self) {
            if self.0.is_null() {
                return;
            }
            while let Some(record) = self.pop() {
                // SAFETY: quiescence is established by tree destruction.
                unsafe {
                    record.interval.quiesced();
                    (*ptr::addr_of_mut!(RETIRED)).push(record);
                }
            }
            super::super::workers::schedule_deferred_drain();
        }
    }

    pub(crate) fn drain_retired() {
        let mut list = {
            let _uvm = super::super::UvmGuard::lock();
            // SAFETY: UVM serializes detach and the deferred worker.
            unsafe { ptr::replace(ptr::addr_of_mut!(RETIRED), Subscriptions::EMPTY) }
        };
        // Notifier removal waits for callbacks. Hold no driver lock.
        while let Some(record) = list.pop() {
            drop(record);
        }
    }

    /// Only the mm reference, opaque request and immutable register descriptor survive the unlocked
    /// phase. Never retain a UVM file or tree pointer across Linux faults.
    pub(crate) struct FaultWork {
        request: Resolution,
        mmu: HostMmu,
        mm: kernel::sync::aref::ARef<MmWithUser>,
        pub(crate) migrations: bool,
    }

    impl FaultWork {
        pub(crate) fn take(_rm: &RmapiGuard, _uvm: &super::super::UvmGuard) -> Option<Self> {
            // SAFETY: RM then UVM are locked. Only active trees with a live
            // FileState can yield a request.
            while let Some((request, owner, migrations)) =
                unsafe { crate::uvm_node::take_hmm_fault() }
            {
                let Some(gpu) = crate::ga10x::get(request.key().gpu) else {
                    // SAFETY: a missing GPU cannot service this ticket.
                    unsafe { crate::uvm_node::finish_hmm_fault(request, Some(false)) };
                    continue;
                };
                // SAFETY: the UVM guard keeps the file alive until the mm is pinned.
                if let Some(mm) = unsafe { super::super::FileState::user(owner) } {
                    return Some(Self {
                        request,
                        mmu: gpu.mem.host_mmu(),
                        mm,
                        migrations,
                    });
                }
                // SAFETY: an exiting mm cannot satisfy this request.
                unsafe { crate::uvm_node::finish_hmm_fault(request, Some(false)) };
            }
            None
        }

        fn subscribe(&self) -> Result<KBox<Record>, i32> {
            let start = self.request.key().page;
            let end = start.checked_add(PAGE).ok_or(-(b::EINVAL as i32))?;
            // SAFETY: the empty subscription never touches registers. Only
            // the revalidated, locked tree may install a leaf below.
            let interval =
                unsafe { Interval::insert(&self.mm, start, end, ptr::null_mut(), self.mmu) }?;
            KBox::new(
                Record {
                    interval,
                    next: ptr::null_mut(),
                },
                GFP_KERNEL_ACCOUNT,
            )
            .map_err(|_| -(b::ENOMEM as i32))
        }

        /// Teardown may join the worker with RM held. Leave a contended
        /// ticket resolving for the next pass and drop empty subscriptions
        /// only after releasing both locks.
        #[inline(never)]
        pub(crate) fn run(self) {
            let result = self.subscribe().and_then(|record| {
                let page = record.interval.resolve(&self.mm, self.request)?;
                Ok((record, page))
            });
            let Some(_rm) = RmapiGuard::try_lock() else {
                return;
            };
            let Some(_uvm) = super::super::UvmGuard::try_lock() else {
                return;
            };
            let answer = match result {
                Ok((record, page)) => {
                    // SAFETY: RM and UVM stay locked through publication and handoff.
                    let Some((token, owner)) =
                        (unsafe { crate::uvm_node::resolving_hmm_owner(self.request) })
                    else {
                        unsafe { crate::uvm_node::finish_hmm_fault(self.request, Some(false)) };
                        drop(_uvm);
                        drop(_rm);
                        return;
                    };
                    // Never drop an unused notifier under RM or UVM.
                    let mut unused = Some(record);
                    let answer =
                        unsafe { crate::uvm_node::hmm_subscriptions(token) }.and_then(|list| {
                            // SAFETY: UVM serializes the list. Transfer the pinned
                            // record to the tree before the first possible PTE write.
                            let interval = unsafe {
                                if !(*list).replace(self.request.key().page) {
                                    return None;
                                }
                                (*list).push(unused.take()?);
                                &(*(*list).0).interval
                            };
                            // The interval lives in a separate allocation. No
                            // reference to the tree spans the page table walk.
                            unsafe { page.publish(interval, token, &*owner) }.ok()
                        });
                    if let Some(unused) = unused {
                        // SAFETY: UVM serializes the deferred list.
                        unsafe { (*ptr::addr_of_mut!(RETIRED)).push(unused) };
                        super::super::workers::schedule_deferred_drain();
                    }
                    answer
                }
                Err(rc) if rc == -(b::EBUSY as i32) || rc == -(b::EAGAIN as i32) => None,
                Err(_) => Some(false),
            };
            // SAFETY: UVM serializes the queue with all tree removals.
            unsafe { crate::uvm_node::finish_hmm_fault(self.request, answer) };
        }
    }

    struct Pending {
        request: Resolution,
        seq: c_ulong,
        writable: bool,
        page: SystemPage,
    }

    impl Pending {
        /// # Safety
        /// RM and UVM must be held and the file and GPU pinned through the
        /// call. The worker must retain the interval even on uncertain writes.
        unsafe fn publish(
            self,
            interval: &Interval<SystemPage>,
            token: u64,
            file: &crate::uvm_node::UvmFile,
        ) -> Result<bool, SystemPage> {
            let target = crate::uvm_node::HmmTarget::SystemDma(self.page.0.dma_address());
            // SAFETY: the borrowed interval is exactly the one whose sequence
            // was sampled before the fault. Revalidation runs under its lock.
            unsafe {
                interval.publish(
                    self.seq,
                    self.request,
                    token,
                    file,
                    target,
                    self.writable,
                    self.page,
                )
            }
        }
    }

    impl Interval<SystemPage> {
        /// Resolve one system page outside RM and UVM. Never hold the
        /// interval mutex across a Linux fault or DMA allocation.
        fn resolve(&self, mm: &MmWithUser, request: Resolution) -> Result<Pending, i32> {
            use linux::{
                hmm_pfn_flags_HMM_PFN_ERROR as ERROR, hmm_pfn_flags_HMM_PFN_FLAGS as FLAGS,
                hmm_pfn_flags_HMM_PFN_REQ_FAULT as FAULT,
                hmm_pfn_flags_HMM_PFN_REQ_WRITE as WANT_WRITE,
                hmm_pfn_flags_HMM_PFN_VALID as VALID, hmm_pfn_flags_HMM_PFN_WRITE as WRITE,
            };
            let block = &self.block;
            let start = request.key().page;
            let end = start.checked_add(PAGE).ok_or(-(b::EINVAL as i32))?;
            let notifier = block.notifier.get();
            // SAFETY: notifier remains registered for the borrowed interval.
            if start < block.start
                || end > block.end
                || start & (PAGE - 1) != 0
                || unsafe { (*notifier).mm } != mm.as_raw()
            {
                return Err(-(b::EINVAL as i32));
            }
            let guard = mm.mmap_read_lock();
            let vma = guard
                .vma_lookup(start as usize)
                .ok_or(-(b::EFAULT as i32))?;
            let flags = vma.flags();
            // SAFETY: mmap_read_lock stabilizes vm_file and the VMA flags.
            let file = unsafe { (*vma.as_ptr()).vm_file };
            if flags & b::VM_READ == 0
                || (request.write() && flags & b::VM_WRITE == 0)
                || (!file.is_null() && unsafe { (*file).f_op == &raw const super::super::FOPS })
            {
                return Err(-(b::EFAULT as i32));
            }
            #[cfg(CONFIG_USERFAULTFD)]
            // SAFETY: userfaultfd context changes require mmap_write_lock.
            if !unsafe { (*vma.as_ptr()).vm_userfaultfd_ctx.ctx }.is_null() {
                return Err(-(b::EFAULT as i32));
            }
            let write = request.write() || flags & b::VM_WRITE != 0;
            let mut value: c_ulong = 0;
            let seq = self.begin();
            let mut range = linux::hmm_range {
                notifier,
                notifier_seq: seq,
                start: start as _,
                end: end as _,
                hmm_pfns: &raw mut value,
                default_flags: FAULT | if write { WANT_WRITE } else { 0 },
                pfn_flags_mask: 0,
                // A system fault asks Linux to bring a private page back.
                dev_private_owner: ptr::null_mut(),
            };
            // SAFETY: one aligned page, one output, mmap_read_lock and a
            // registered notifier of this mm until the call returns.
            let rc = unsafe { linux::hmm_range_fault(&mut range) };
            if rc != 0 {
                return Err(rc);
            }
            if value & (VALID | ERROR) != VALID || (write && value & WRITE == 0) {
                return Err(-(b::EFAULT as i32));
            }
            let frame = (value & !FLAGS) as usize;
            let physical = (frame as u64)
                .checked_mul(PAGE)
                .ok_or(-(b::EFAULT as i32))?;
            let pin = block.locked(|state| {
                // SAFETY: compare under the same mutex as invalidate. Until
                // it completes the PFN cannot be detached and reused.
                if state.invalidating != 0
                    || !state.drain.accepting()
                    || unsafe { ptr::read_volatile(&raw const (*notifier).invalidate_seq) } != seq
                {
                    return Err(-(b::EBUSY as i32));
                }
                // The notifier protects this PFN through the reference
                // increment. Release the interval before mapping it for DMA.
                SystemPageRef::acquire(physical).map_err(|_| -(b::EFAULT as i32))
            })?;
            drop(guard);
            let mapped = PinnedSystemRoot::map(request.key().gpu, pin);
            let page = SystemPage(mapped.map_err(|_| -(b::EIO as i32))?);
            Ok(Pending {
                request,
                seq,
                writable: write,
                page,
            })
        }
    }

    pub(crate) struct Allocation {
        gpu: rmapi_node::HmmGpu,
        pages: kernel::sync::Arc<hm::Root>,
    }

    /// The sole right to use one PFN. On failure this stays local. On
    /// success it travels with the Linux page until folio_free.
    pub(crate) struct Slot {
        gpu: rmapi_node::HmmGpu,
        offset: u64,
        root: kernel::sync::Arc<hm::Root>,
    }

    impl Slot {
        pub(crate) fn offset(&self) -> u64 {
            self.offset
        }
    }

    impl Drop for Slot {
        fn drop(&mut self) {
            let _ = self.root.release(self.offset);
        }
    }
    impl Allocation {
        pub(crate) fn new(gpu: u32, _lock: &RmapiGuard) -> Result<Self, i32> {
            // SAFETY: Guard protects the RM allocator and live GPU record.
            let bytes = unsafe { rmapi_node::hmm_vram_bytes(gpu) };
            let (offset, gpu, handle) = unsafe { rmapi_node::hmm_vram_root_alloc(gpu) }?;
            let Some(pages) = hm::Root::new(offset, handle, bytes) else {
                unsafe { rmapi_node::hmm_vram_root_free(gpu, handle) };
                return Err(-(b::EINVAL as i32));
            };
            let Ok(pages) = kernel::sync::Arc::new(pages, GFP_KERNEL_ACCOUNT) else {
                // SAFETY: no slot was issued and RM remains locked.
                unsafe { rmapi_node::hmm_vram_root_free(gpu, handle) };
                return Err(-(b::ENOMEM as i32));
            };
            Ok(Self { gpu, pages })
        }

        pub(crate) fn instance(&self) -> rmapi_node::HmmGpu {
            self.gpu
        }

        pub(crate) fn reserve(&mut self) -> Option<Slot> {
            Some(Slot {
                gpu: self.gpu,
                offset: self.pages.reserve()?,
                root: self.pages.clone(),
            })
        }

        pub(crate) fn try_free(self, _lock: &RmapiGuard) -> Result<(), Self> {
            let gpu = self.gpu;
            let Some(handle) = self.pages.free_handle() else {
                return Err(self);
            };
            // SAFETY: No page in the root remains in use and RM is locked.
            unsafe { rmapi_node::hmm_vram_root_free(gpu, handle) };
            Ok(())
        }
    }

    struct Setup(linux::migrate_vma);
    impl Drop for Setup {
        fn drop(&mut self) {
            // SAFETY: Only built after successful setup. Both PFN words and the
            // locked VMA live in the enclosing call through this finalization.
            unsafe { linux::migrate_vma_finalize(&mut self.0) }
        }
    }

    const BIDIRECTIONAL: b::dma_data_direction = b::dma_data_direction::DMA_BIDIRECTIONAL;

    /// Prepared only after migrate_vma_setup has isolated the source. The
    /// destination owns one locked Linux page, including its pagemap pin
    /// for a device page. The owner checks that the source belongs to it.
    pub(crate) struct Endpoints {
        pub(crate) pci: *mut c_void,
        pub(crate) dev: *mut b::device,
        pub(crate) source: *mut b::page,
        pub(crate) destination: *mut b::page,
        pub(crate) vram: u64,
    }

    fn pfn(page: *mut b::page) -> c_ulong {
        (crate::uvm_page_native::page_layout::physical(page) >> b::PAGE_SHIFT) as c_ulong
    }

    fn put(mut page: *mut b::page) {
        // SAFETY: Each caller transfers a live reference. Linux handles
        // ZONE_DEVICE and compound pages through the page's own release path.
        unsafe {
            b::release_pages(
                b::release_pages_arg {
                    pages: &raw mut page,
                },
                1,
            )
        }
    }

    impl Endpoints {
        fn cancel(self) {
            // SAFETY: The locked destination has not been handed to Linux.
            unsafe { b::unlock_page(self.destination) };
            put(self.destination);
        }
    }

    struct Reservation {
        gpu: u32,
        pages: Endpoints,
        transfer: hm::Transfer,
        next: *mut Reservation,
    }

    // Under RM. Reserve the list node before submitting any CE command.
    static mut HELD: *mut Reservation = ptr::null_mut();

    impl Reservation {
        fn prepare(gpu: u32, pages: Endpoints, to_ram: bool) -> Result<KBox<Self>, i32> {
            let storage = match KBox::<Self>::new_uninit(GFP_KERNEL_ACCOUNT) {
                Ok(storage) => storage,
                Err(_) => {
                    pages.cancel();
                    return Err(-(b::ENOMEM as i32));
                }
            };
            let vram = pages.vram;
            let system = if to_ram {
                pages.destination
            } else {
                pages.source
            };
            let transfer = if system.is_null() {
                hm::Transfer::Zero { vram }
            } else {
                // SAFETY: Source and destination stay locked through the copy.
                let dma = unsafe {
                    b::dma_map_page_attrs(pages.dev, system, 0, PAGE as usize, BIDIRECTIONAL, 0)
                };
                #[cfg(CONFIG_DMA_API_DEBUG)]
                unsafe {
                    b::debug_dma_mapping_error(pages.dev, dma)
                };
                if dma == b::dma_addr_t::MAX {
                    pages.cancel();
                    return Err(-(b::EIO as i32));
                }
                if to_ram {
                    hm::Transfer::ToRam { vram, dma }
                } else {
                    hm::Transfer::ToDevice { dma, vram }
                }
            };
            Ok(storage.write(Self {
                gpu,
                pages,
                transfer,
                next: ptr::null_mut(),
            }))
        }

        fn unmap(&self) {
            let dma = match self.transfer {
                hm::Transfer::ToDevice { dma, .. } | hm::Transfer::ToRam { dma, .. } => dma,
                hm::Transfer::Zero { .. } => return,
            };
            // SAFETY: Exactly one unmap per successful map, after the
            // semaphore wait or DMA stop, before releasing either page.
            unsafe {
                b::dma_unmap_page_attrs(self.pages.dev, dma, PAGE as usize, BIDIRECTIONAL, 0)
            };
        }
    }

    /// # Safety
    /// Called under RM only after DMA stop is confirmed, before PCI removal.
    pub(crate) unsafe fn quiesced(gpu: u32) {
        let mut link = &raw mut HELD;
        // SAFETY: RM serializes all accesses. Detach before dropping the box.
        unsafe {
            while !(*link).is_null() {
                let item = *link;
                if (*item).gpu != gpu {
                    link = &raw mut (*item).next;
                    continue;
                }
                *link = (*item).next;
                let held = KBox::from_raw(item);
                held.unmap();
                b::put_device(held.pages.dev);
                if !held.pages.source.is_null() {
                    put(held.pages.source)
                }
                put(held.pages.destination);
            }
        }
    }

    struct Move<'a> {
        setup: &'a mut Setup,
        reserved: KBox<Reservation>,
        dst: c_ulong,
    }

    impl hm::Migration for Move<'_> {
        fn transfer(&self) -> hm::Transfer {
            self.reserved.transfer
        }
        fn commit(self) -> bool {
            self.reserved.unmap();
            // SAFETY: Only now hand the locked destination to Linux.
            // Finalize releases the destination if Linux declines the move.
            unsafe {
                self.setup.0.dst.write(self.dst);
                linux::migrate_vma_pages(&mut self.setup.0);
                self.setup.0.src.read() & linux::MIGRATE_PFN_MIGRATE as c_ulong != 0
            }
        }
        fn rollback(self) {
            self.reserved.unmap();
            let reservation = KBox::into_inner(self.reserved);
            reservation.pages.cancel();
        }
        fn quarantine(mut self) {
            let held = &mut self.reserved;
            // SAFETY: Still under RM. Keep the destination's original reference
            // and take an extra source reference before Linux finalizes it.
            unsafe {
                if !held.pages.source.is_null() {
                    crate::uvm_page_native::get_page_reference(held.pages.source);
                }
                b::get_device(held.pages.dev);
                b::unlock_page(held.pages.destination);
                held.next = HELD;
                HELD = KBox::into_raw(self.reserved);
            }
        }
    }

    /// One locked VMA page. The fault path passes the device source in
    /// fault_page. A demand-zero anonymous source has no PFN.
    ///
    /// # Safety
    /// Hold mmap_read_lock and no driver locks. owner must be the live pgmap
    /// owner. prepare must reject foreign pages, pin both endpoints, reserve
    /// timeout storage and provide a locked destination. retire must retire
    /// the mappings of this page on every GPU before copying.
    pub(crate) unsafe fn migrate_one(
        vma: &kernel::mm::virt::VmaRef,
        address: usize,
        gpu: u32,
        owner: *mut c_void,
        fault_page: *mut b::page,
        prepare: impl FnOnce(Option<c_ulong>) -> Option<Endpoints>,
        retire: impl FnOnce() -> bool,
    ) -> Result<hm::Outcome, i32> {
        if kernel::page::PAGE_SIZE != PAGE as usize
            || address & (PAGE as usize - 1) != 0
            || address < vma.start()
            || address >= vma.end()
            || owner.is_null()
        {
            return Err(-(b::EINVAL as i32));
        }
        let mut src = 0;
        let mut dst = 0;
        // SAFETY: Kernel requires zeroed counters and optional fields.
        let mut args: linux::migrate_vma = unsafe { core::mem::zeroed() };
        args.vma = vma.as_ptr();
        args.start = address as _;
        args.end = (address + PAGE as usize) as _;
        args.src = &raw mut src;
        args.dst = &raw mut dst;
        args.pgmap_owner = owner;
        args.fault_page = fault_page;
        // migrate_to_ram selects only device-private pages. The GPU path
        // also accepts system memory and checks for pre-existing device pages.
        args.flags = if fault_page.is_null() { 1 | 2 | 4 } else { 2 };
        // SAFETY: The range is one aligned page within the locked VMA.
        let rc = unsafe { linux::migrate_vma_setup(&mut args) };
        if rc < 0 {
            return Err(rc);
        }
        let mut setup = Setup(args);
        if src & linux::MIGRATE_PFN_MIGRATE as c_ulong == 0 {
            return Ok(hm::Outcome::Retry);
        }
        let source = (src & linux::MIGRATE_PFN_VALID as c_ulong != 0)
            .then_some(src >> linux::MIGRATE_PFN_SHIFT);
        let Some(pages) = prepare(source) else {
            return Ok(hm::Outcome::Retry);
        };
        let destination = pfn(pages.destination);
        let to_ram = !fault_page.is_null();
        if destination > c_ulong::MAX >> linux::MIGRATE_PFN_SHIFT
            || source != (!pages.source.is_null()).then(|| pfn(pages.source))
            || (to_ram && pages.source != fault_page)
            || pages.source == pages.destination
            || pages.vram & (PAGE - 1) != 0
        {
            pages.cancel();
            return Err(-(b::EINVAL as i32));
        }
        let pci = pages.pci;
        let reserved = Reservation::prepare(gpu, pages, to_ram)?;
        let transaction = Move {
            setup: &mut setup,
            reserved,
            dst: (destination << linux::MIGRATE_PFN_SHIFT) | linux::MIGRATE_PFN_VALID as c_ulong,
        };
        // No blocking driver locks under mmap_lock. RM must cover both
        // submission and timeout quarantine, including the GPU identity check.
        use hm::Migration;
        let Some(_rm) = RmapiGuard::try_lock() else {
            transaction.rollback();
            return Ok(hm::Outcome::Retry);
        };
        let Some(_uvm) = super::super::UvmGuard::try_lock() else {
            transaction.rollback();
            return Ok(hm::Outcome::Retry);
        };
        if !crate::ga10x::get_hmm(gpu).is_some_and(|g| g.pci == pci) {
            transaction.rollback();
            return Ok(hm::Outcome::Retry);
        }
        Ok(hm::migrate(transaction, retire, |transfer| {
            // SAFETY: Both driver locks and the isolated endpoints stay live
            // through the wait, commit or quarantine.
            unsafe { crate::uvm_kchan::migrate_page(gpu, transfer) }
        }))
    }

    #[cfg(nv_rs_folio_pgmap)]
    pub(crate) mod pagemap {
        use super::*;
        // Linux passes this token through mmu_notifier_range.owner. All GPUs in
        // the driver share it, but a PFN still has to belong to the right map.
        static OWNER: u8 = 0;
        pub(crate) fn owner() -> *mut c_void {
            (&raw const OWNER).cast_mut().cast()
        }

        struct Region {
            start: u64,
            length: u64,
        }
        impl Drop for Region {
            fn drop(&mut self) {
                // SAFETY: This reservation belongs to us until after memunmap_pages.
                unsafe { b::__release_region(&raw mut b::iomem_resource, self.start, self.length) }
            }
        }

        /// A binding holds the PCI lease and all alias-tracking
        /// state. Drop must be safe in folio_free context.
        ///
        /// # Safety
        /// The PCI identity and DMA device must remain valid for the binding's
        /// lifetime. retire must cover every GPU alias without waiting on RM.
        pub(crate) unsafe trait Binding: Send + Sync + 'static {
            fn pci(&self) -> *mut c_void;
            fn device(&self) -> *mut b::device;
            fn retire(&self, address: u64) -> bool;
        }

        struct Ticket<T> {
            gpu: u32,
            binding: T,
            slot: Slot,
        }

        /// Process context only. Drop waits for page references, so first drain
        /// every CPU and GPU mapping and drop the RM and UVM guards.
        pub(crate) struct PageMap<T: Binding> {
            raw: KBox<Opaque<b::dev_pagemap>>,
            _region: Region,
            range: hm::DeviceRange,
            gpu: rmapi_node::HmmGpu,
            _binding: core::marker::PhantomData<T>,
        }

        impl<T: Binding> Drop for PageMap<T> {
            fn drop(&mut self) {
                // SAFETY: Successful registration, stable heap address and the
                // reservation remains owned until after Linux drains the pgmap.
                unsafe { b::memunmap_pages(self.raw.get()) };
            }
        }

        impl<T: Binding> PageMap<T> {
            const OPS: b::dev_pagemap_ops = b::dev_pagemap_ops {
                folio_free: Some(Self::free),
                migrate_to_ram: Some(Self::fault),
                // SAFETY: Optional callback slots are nullable function pointers.
                ..unsafe { core::mem::zeroed() }
            };

            pub(crate) fn register(gpu: rmapi_node::HmmGpu, bytes: u64) -> Result<Self, i32> {
                if bytes == 0
                    || !bytes.is_multiple_of(PAGE)
                    || kernel::page::PAGE_SIZE != PAGE as usize
                {
                    return Err(-(b::EINVAL as i32));
                }
                let raw = KBox::new(Opaque::<b::dev_pagemap>::zeroed(), GFP_KERNEL_ACCOUNT)
                    .map_err(|_| -(b::ENOMEM as i32))?;
                // SAFETY: Linux serializes resource tree updates. The resource name is static.
                let res = kernel::error::from_err_ptr(unsafe {
                    b::request_free_mem_region(
                        &raw mut b::iomem_resource,
                        bytes as _,
                        c"nvidia-rs-hmm".as_ptr().cast(),
                    )
                })
                .map_err(|e| e.to_errno())?;
                // SAFETY: Success returns our live, exclusively reserved range.
                let (start, end) = unsafe { ((*res).start, (*res).end) };
                let region = Region {
                    start,
                    length: end - start + 1,
                };
                let range = hm::DeviceRange::new(start, end, bytes).ok_or(-(b::EINVAL as i32))?;
                // SAFETY: Initialize the single range union arm before publication.
                // The map and ops keep stable addresses through memunmap_pages.
                let mapped = unsafe {
                    let map = &mut *raw.get();
                    map.type_ = b::memory_type_MEMORY_DEVICE_PRIVATE;
                    map.nr_range = 1;
                    *map.__bindgen_anon_1.range.as_mut() = b::range { start, end };
                    map.owner = owner();
                    map.ops = &Self::OPS;
                    b::memremap_pages(raw.get(), -1)
                };
                kernel::error::from_err_ptr(mapped).map_err(|e| e.to_errno())?;
                Ok(Self {
                    raw,
                    _region: region,
                    range,
                    gpu,
                    _binding: core::marker::PhantomData,
                })
            }

            /// # Safety
            /// The binding pins the same live GPU generation as the slot. Hand the
            /// returned locked reference to migrate_vma or cancel it once.
            pub(crate) unsafe fn destination(
                &self,
                slot: Slot,
                binding: T,
            ) -> Result<*mut b::page, i32> {
                if slot.gpu != self.gpu {
                    return Err(-(b::EINVAL as i32));
                }
                let frame = self.range.pfn(slot.offset()).ok_or(-(b::EINVAL as i32))?;
                let page = crate::uvm_page_native::page_layout::descriptor(frame as usize)
                    .ok_or(-(b::EINVAL as i32))?;
                if pfn(page) as u64 != frame
                    || binding.device().is_null()
                    || binding.pci().is_null()
                {
                    return Err(-(b::EINVAL as i32));
                }
                let ticket = KBox::new(
                    Ticket {
                        gpu: self.gpu.id,
                        binding,
                        slot,
                    },
                    GFP_KERNEL_ACCOUNT,
                )
                .map_err(|_| -(b::ENOMEM as i32))?;
                // SAFETY: This order-zero PFN is reserved exclusively. Publish its
                // ticket and module pin before the page can reach a CPU PTE.
                unsafe {
                    b::__module_get(&raw mut b::__this_module);
                    b::zone_device_page_init(page, self.raw.get(), 0);
                    (*page).__bindgen_anon_1.__bindgen_anon_4.zone_device_data =
                        KBox::into_raw(ticket).cast();
                }
                Ok(page)
            }

            unsafe extern "C" fn free(folio: *mut b::folio) {
                let page = folio.cast::<b::page>();
                // SAFETY: Linux releases the last reference to an order-zero
                // device page. Its ticket belongs to this exact ops instantiation.
                unsafe {
                    let data = &mut (*page).__bindgen_anon_1.__bindgen_anon_4.zone_device_data;
                    let ticket = core::mem::replace(data, ptr::null_mut()).cast::<Ticket<T>>();
                    if !ticket.is_null() {
                        drop(KBox::from_raw(ticket));
                        b::module_put(&raw mut b::__this_module);
                    }
                }
            }

            unsafe extern "C" fn fault(vmf: *mut b::vm_fault) -> b::vm_fault_t {
                // SAFETY: Linux holds the VMA under mmap_lock and a reference to
                // this device-private page throughout migrate_to_ram.
                let (vma, address, page, ticket) = unsafe {
                    let page = (*vmf).page;
                    let data = (*page).__bindgen_anon_1.__bindgen_anon_4.zone_device_data;
                    (
                        kernel::mm::virt::VmaRef::from_raw((*vmf).__bindgen_anon_1.vma),
                        (*vmf).__bindgen_anon_1.address as usize & !(PAGE as usize - 1),
                        page,
                        data.cast::<Ticket<T>>().as_ref(),
                    )
                };
                let Some(ticket) = ticket else {
                    return b::vm_fault_reason_VM_FAULT_SIGBUS;
                };
                let retire = || ticket.binding.retire(address as u64);
                let mut oom = false;
                let result = hm::cpu_fault(
                    retire,
                    || {
                        let prepare = |source| {
                            if source != Some(pfn(page)) {
                                return None;
                            }
                            let Ok(ram) = kernel::page::Page::alloc_page(GFP_KERNEL_ACCOUNT) else {
                                oom = true;
                                return None;
                            };
                            let destination = ram.as_ptr();
                            // SAFETY: New private order-zero page, no contenders or
                            // waiters. Take PG_locked before transferring ownership.
                            unsafe {
                                let flags = &raw mut (*destination).flags.f;
                                core::sync::atomic::AtomicUsize::from_ptr(flags)
                                    .fetch_or(1 << b::pageflags_PG_locked, Ordering::Acquire);
                            }
                            core::mem::forget(ram);
                            Some(Endpoints {
                                pci: ticket.binding.pci(),
                                dev: ticket.binding.device(),
                                source: page,
                                destination,
                                vram: ticket.slot.offset(),
                            })
                        };
                        // SAFETY: Linux keeps this fault page pinned. prepare checks
                        // isolation selected it, and the binding retains the PCI lease.
                        match unsafe {
                            migrate_one(vma, address, ticket.gpu, owner(), page, prepare, retire)
                        } {
                            Ok(out) => out,
                            Err(e) => {
                                oom = e == -(b::ENOMEM as i32);
                                hm::Outcome::Rejected(e)
                            }
                        }
                    },
                    || {
                        let Some(_rm) = RmapiGuard::try_lock() else {
                            return false;
                        };
                        // SAFETY: RM guards HELD. Compare identities without taking
                        // any further locks under the mmap read guard.
                        unsafe {
                            let mut item = HELD;
                            while !item.is_null() {
                                if (*item).pages.source == page || (*item).pages.destination == page
                                {
                                    return true;
                                }
                                item = (*item).next;
                            }
                        }
                        false
                    },
                );
                if oom {
                    return b::vm_fault_reason_VM_FAULT_OOM;
                }
                match result {
                    hm::Fault::Resolved => 0,
                    hm::Fault::Retry => b::vm_fault_reason_VM_FAULT_NOPAGE,
                    hm::Fault::BusError => b::vm_fault_reason_VM_FAULT_SIGBUS,
                }
            }
        }
    }
}
