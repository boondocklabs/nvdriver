// SPDX-License-Identifier: MIT

//! UVM deferred frees and replayable fault polling.

use core::{
    ffi::c_void,
    pin::Pin,
    sync::atomic::{AtomicBool, AtomicU8, Ordering},
};
use kernel::{bindings, static_lock_class, task::Task, types::Opaque};

use super::{RmapiGuard, UvmGuard};
use kernel::sync::Mutex;

unsafe extern "C" {
    fn nv_rs_uvm_node_cleanup();
    fn nv_rs_uvm_drain_cpu_dma_ht();

}

static mut DRAIN_WORK: Opaque<bindings::work_struct> = Opaque::uninit();
static mut FAULT_WORK: Opaque<bindings::delayed_work> = Opaque::uninit();
#[cfg(not(nv_rs_edu_guest))]
static mut BACKING_WORK: Opaque<bindings::delayed_work> = Opaque::uninit();
#[cfg(not(nv_rs_edu_guest))]
static BACKING_LIVE: AtomicBool = AtomicBool::new(false);
// Independent reasons let teardown withdraw only the leaked GPU's R620
// reference without joining a worker that could be waiting on that GPU.
const POLL_LEGACY: u8 = 1;
const POLL_R620: u8 = 2;
const POLL_CANCEL: u8 = 4;
const POLL_BACKFILL: u8 = 8;
static POLLING: AtomicU8 = AtomicU8::new(0);

const CPU_UNBOUND: i32 = bindings::wq_misc_consts_WORK_CPU_UNBOUND as i32;

unsafe extern "C" fn drain_deferred(_: *mut bindings::work_struct) {
    #[cfg(all(nv_rs_unified, CONFIG_HMM_MIRROR, CONFIG_MMU_NOTIFIER, CONFIG_DEVICE_PRIVATE, CONFIG_MIGRATION, nv_rs_migrate_device_range))]
    super::hmm::device::drain_retired();
    #[cfg(all(nv_rs_unified, CONFIG_HMM_MIRROR, CONFIG_MMU_NOTIFIER, CONFIG_DEVICE_PRIVATE, CONFIG_MIGRATION, nv_rs_migrate_device_range, nv_rs_folio_pgmap))]
    super::hmm::device::pagemap::reclaim(false);
    let pending = drain_deferred_frees();
    #[cfg(not(nv_rs_edu_guest))]
    if pending {
        queue_backing_reclaim(true);
    }
    #[cfg(nv_rs_edu_guest)]
    let _ = pending;
}

fn drain_deferred_frees() -> bool {
    let _guards = super::with_node(false).expect("uninterruptible UVM lock");
    unsafe { crate::uvm_node::drain_deferred_frees() }
}

#[cfg(not(nv_rs_edu_guest))]
unsafe extern "C" fn reclaim_backings(_: *mut bindings::work_struct) {
    unsafe { crate::uvm_interface_ffi::reclaim_backings_for_worker() };
    if drain_deferred_frees() {
        queue_backing_reclaim(true);
    }
}

#[cfg(not(nv_rs_edu_guest))]
pub(crate) fn queue_backing_reclaim(retry: bool) {
    if BACKING_LIVE.load(Ordering::Acquire) {
        unsafe {
            bindings::queue_delayed_work_on(
                CPU_UNBOUND,
                bindings::system_percpu_wq,
                Opaque::cast_into(&raw const BACKING_WORK),
                if retry { bindings::__msecs_to_jiffies(100) } else { 0 },
            );
        }
    }
}

struct CancelledFault {
    gpu: u32,
    instance: u64,
    address: u64,
}

use crate::rmapi_node::FaultRecovery as Recovery;

impl CancelledFault {
    fn recover(&self, _: &RmapiGuard) -> Recovery {
        if self.instance == 0 {
            return Recovery::default();
        }
        // SAFETY: the caller retains RMAPI after releasing UVM.
        unsafe { crate::rmapi_node::recover_fault(self.gpu, self.instance, 31, Some(self.address)) }
    }

    fn log(&self, recovery: Recovery) {
        if recovery.stale {
            // SAFETY: Static identifier for the kernel rate limiter.
            if unsafe { bindings::__printk_ratelimit(c"uvm_cancel".as_ptr().cast()) } != 0 {
                kernel::pr_info!(
                    "NVRM: GPU {:#x}: another fault on a channel already stopped by Xid 31, VA {:#x} inst={:#x}\n",
                    self.gpu, self.address, self.instance
                );
            }
            return;
        }
        let current = Task::current_raw();
        // SAFETY: The current worker remains alive throughout printk. The task
        // name is bounded to TASK_COMM_LEN even if it is renamed concurrently.
        unsafe {
            bindings::_printk(
                c"\x013NVRM: Xid (PCI:%04x:%02x:%02x.0): 31, pid=%d, name=%.*s, Channel %08x, TSG %u, FaultVA 0x%llx (inst=0x%llx notified=%u gr_st=0x%x ctx=0x%x eng=0x%x)\n".as_ptr().cast(),
                (self.gpu >> 16) & 0xffff,
                (self.gpu >> 8) & 0xff,
                self.gpu & 0xff,
                (*current).pid,
                bindings::TASK_COMM_LEN as i32,
                (&raw const (*current).comm).cast::<c_void>(),
                recovery.channel, recovery.tsg, self.address, self.instance, recovery.notified,
                recovery.diag[0], recovery.diag[1], recovery.diag[2],
            )
        };
    }
}

unsafe extern "C" fn poll_faults(_: *mut bindings::work_struct) {
    if POLLING.load(Ordering::Acquire) == 0 {
        return;
    }
    // Legacy rings and BAR0-window USERD writes need RM followed by UVM.
    // Neither lock may stall this worker during teardown.
    for _ in 0..16 {
        if POLLING.load(Ordering::Acquire) == 0 {
            break;
        }
        let Some(rmapi) = RmapiGuard::try_lock() else { break };
        let mut legacy = LEGACY.lock();
        let reasons = POLLING.load(Ordering::Acquire);
        let cancels = reasons & POLL_CANCEL != 0;
        let backfill = reasons & POLL_BACKFILL != 0;
        let batch = if let Some(_uvm) = UvmGuard::try_lock() {
            // SAFETY: RMAPI and UVM are both held, in that order.
            let batch = unsafe { crate::uvm_node::nv_rs_uvm_service_replayable_faults(*legacy || cancels || backfill) };
            if *legacy && !batch.keep_legacy {
                *legacy = false;
                POLLING.fetch_and(!POLL_LEGACY, Ordering::AcqRel);
            }
            batch
        } else {
            crate::uvm_node::FaultBatch::default()
        };
        let recovered = batch.cancelled.map(|(gpu, instance, address)| {
            let fault = CancelledFault { gpu, instance, address };
            let recovery = fault.recover(&rmapi);
            (fault, recovery)
        });
        // SAFETY: RM serializes the last dequeue, recovery, retry and every new cancel.
        if cancels && !unsafe { crate::rmapi_node::nv_rs_rmapi_has_ready_cancelled() } {
            POLLING.fetch_and(!POLL_CANCEL, Ordering::AcqRel);
        }
        // SAFETY: RM serializes a take with all retries and this last check.
        if backfill && !unsafe { crate::rmapi_node::nv_rs_rmapi_owes_take_backfill() } {
            POLLING.fetch_and(!POLL_BACKFILL, Ordering::AcqRel);
        }
        drop(legacy);
        drop(rmapi);
        if batch.raw != 0 {
            unsafe {
                bindings::_printk(
                    c"\x016nvidia_rs: UVM replayable fault batch serviced: raw=%u mapped=%u replays=%u\n".as_ptr().cast(),
                    batch.raw, batch.mapped, batch.replays,
                )
            };
        }
        let Some((fault, recovery)) = recovered else { break };
        if recovery.retry { break; }
        fault.log(recovery);
    }
    // A replay push can wait seconds for its tracking semaphore. System
    // USERD has a published push port, so do not hold RM across that wait.
    // A contended UVM lock still permits cancel-only servicing.
    #[cfg(all(nv_rs_unified, not(nv_rs_edu_guest)))]
    if POLLING.load(Ordering::Acquire) & POLL_R620 != 0 {
        let raw = {
            let uvm = UvmGuard::try_lock();
            let raw = crate::uvm_r620::poll_without_rm_lock(uvm.as_ref());
            if uvm.is_some() {
                // SAFETY: the lock remains held across fault processing and queue cleanup.
                unsafe { crate::uvm_node::r620_hmm_finish_cancelling() };
            }
            raw
        };
        if raw != 0 {
            kernel::pr_info!(
                "nvidia_rs: UVM replayable fault batch serviced: raw={raw} mapped=0 replays=0\n"
            );
        }
    }
    #[cfg(all(nv_rs_unified, CONFIG_HMM_MIRROR, CONFIG_MMU_NOTIFIER, CONFIG_DEVICE_PRIVATE, CONFIG_MIGRATION, nv_rs_migrate_device_range))]
    if crate::uvm_node::pageable_faults_enabled() && POLLING.load(Ordering::Acquire) & POLL_R620 != 0 {
        resolve_pageable_faults();
    }
    if POLLING.load(Ordering::Acquire) != 0 {
        queue_fault_poll();
    }
}

/// Snapshot the queue once after cancelled-fault recovery, before resolving
/// any page. Otherwise a page requeued by a racing notifier can consume the
/// whole budget. Collect only owned mm references and resolution tickets.
#[cfg(all(nv_rs_unified, CONFIG_HMM_MIRROR, CONFIG_MMU_NOTIFIER, CONFIG_DEVICE_PRIVATE, CONFIG_MIGRATION, nv_rs_migrate_device_range))]
#[inline(never)]
fn resolve_pageable_faults() {
    use crate::nv_rs_core::uvm::hmm_faults::DEFERRED_PAGES;
    use super::hmm::device::FaultWork;
    use kernel::alloc::KVVec;

    // No allocation on an idle poll. A failed allocation still allows the
    // first page to progress, with the queue cursor rotating on each take.
    let first = {
        let Some(rm) = RmapiGuard::try_lock() else { return };
        let Some(uvm) = UvmGuard::try_lock() else { return };
        let Some(first) = FaultWork::take(&rm, &uvm) else { return };
        first
    };
    // A full queue will not fit on the kernel stack. Allocate outside both
    // locks, and never release an mm reference while holding either lock.
    fn collect(rest: &mut KVVec<FaultWork>) {
        let Some(rm) = RmapiGuard::try_lock() else { return };
        let Some(uvm) = UvmGuard::try_lock() else { return };
        for _ in 1..DEFERRED_PAGES {
            let Some(work) = FaultWork::take(&rm, &uvm) else { break };
            // Capacity was reserved for exactly this many entries.
            let _ = rest.push_within_capacity(work);
        }
    }
    let mut rest = KVVec::with_capacity(DEFERRED_PAGES - 1, super::GFP_KERNEL_ACCOUNT).ok();
    if let Some(rest) = rest.as_mut() {
        collect(rest);
    }
    // run() resolves unlocked, then tries RM followed by UVM and validates
    // the ticket again. Unfinished tickets are reclaimed by begin_hmm_pass.
    if POLLING.load(Ordering::Acquire) & POLL_R620 != 0 {
        first.run();
    }
    if let Some(rest) = rest {
        for work in rest {
            if POLLING.load(Ordering::Acquire) & POLL_R620 == 0 {
                break;
            }
            work.run();
        }
    }
}

fn queue_fault_poll() {
    // SAFETY: The static work remains valid until all teardown joins complete.
    unsafe {
        bindings::queue_delayed_work_on(
            CPU_UNBOUND,
            bindings::system_percpu_wq,
            Opaque::cast_into(&raw const FAULT_WORK),
            1,
        )
    };
}

/// Set up the static work items before publishing the UVM device.
///
/// # Safety
/// Called once during module initialization, before any use of the work items.
pub(super) unsafe fn init() {
    #[cfg(all(nv_rs_unified, not(nv_rs_edu_guest)))]
    // SAFETY: Exactly once before this worker and the PCI driver are published.
    unsafe { crate::uvm_r620::init() };
    unsafe {
        #[cfg(all(nv_rs_unified, CONFIG_HMM_MIRROR, CONFIG_MMU_NOTIFIER, CONFIG_DEVICE_PRIVATE, CONFIG_MIGRATION, nv_rs_migrate_device_range, nv_rs_folio_pgmap))]
        super::hmm::device::pagemap::init();
        POLL_USERS.init();
        LEGACY.init();
    }
    #[cfg(not(nv_rs_edu_guest))]
    unsafe {
        let backing = Opaque::cast_into(&raw const BACKING_WORK);
        bindings::init_work_with_key(
            &raw mut (*backing).work, Some(reclaim_backings), false,
            c"nv_rs_uvm_backing_work".as_ptr().cast(), static_lock_class!().as_ptr(),
        );
        bindings::timer_init_key(
            &raw mut (*backing).timer, Some(bindings::delayed_work_timer_fn),
            bindings::TIMER_IRQSAFE, c"nv_rs_uvm_backing_timer".as_ptr().cast(), static_lock_class!().as_ptr(),
        );
        BACKING_LIVE.store(true, Ordering::Release);
    }
    let delayed = Opaque::cast_into(&raw const FAULT_WORK);
    unsafe {
        bindings::init_work_with_key(
            Opaque::cast_into(&raw const DRAIN_WORK),
            Some(drain_deferred),
            false,
            c"nv_rs_uvm_drain_work".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
        bindings::init_work_with_key(
            &raw mut (*delayed).work,
            Some(poll_faults),
            false,
            c"nv_rs_uvm_fault_work".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
        bindings::timer_init_key(
            &raw mut (*delayed).timer,
            Some(bindings::delayed_work_timer_fn),
            bindings::TIMER_IRQSAFE,
            c"nv_rs_uvm_fault_timer".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
    }
}

#[cfg(not(nv_rs_unified))]
#[no_mangle]
pub(crate) extern "C" fn nv_rs_uvm_schedule_deferred_drain() {
    schedule_deferred_drain()
}

#[cfg(nv_rs_unified)]
pub(crate) fn nv_rs_uvm_schedule_deferred_drain() {
    schedule_deferred_drain()
}

/// Schedule the shared UVM deferred-free worker.
pub(crate) fn schedule_deferred_drain() {
    unsafe {
        bindings::queue_work_on(
            CPU_UNBOUND,
            bindings::system_percpu_wq,
            Opaque::cast_into(&raw const DRAIN_WORK),
        )
    };
}

/// Join the reclaim queued by pagemap::stopped after DMA quiescence. The
/// last PageMapLease can hold the module pin until memunmap_pages returns.
/// Leave maps with live pages or unconfirmed DMA stops pinned.
#[cfg(nv_rs_unified)]
pub(crate) fn flush_hmm_reclaim() {
    if super::hmm_migration_enabled() {
        // SAFETY: UVM workers outlive PCI registration. Removal has dropped
        // the RM and UVM locks that drain_deferred needs to reclaim the map.
        unsafe { bindings::flush_work(Opaque::cast_into(&raw const DRAIN_WORK)) };
    }
}

#[derive(Default)]
struct PollUsers {
    r620: u32,
    closed: bool,
}

kernel::sync::global_lock! {
    unsafe(uninit) static POLL_USERS: Mutex<PollUsers> = PollUsers { r620: 0, closed: false };
}

// Worker passes only take LEGACY, never POLL_USERS. A legacy stop waits
// through recovery even when another GPU keeps the worker running.
kernel::sync::global_lock! {
    unsafe(uninit) static LEGACY: Mutex<bool> = false;
}

fn update_polling(users: &PollUsers, legacy: bool) {
    let mut reasons = 0;
    if !users.closed {
        if legacy {
            reasons |= POLL_LEGACY;
        }
        if users.r620 != 0 {
            reasons |= POLL_R620;
        }
    }
    // The worker clears CANCEL and BACKFILL under RM, never while holding POLL_USERS.
    // Do not restore those bits from a stale snapshot during a legacy stop.
    let _ = POLLING.try_update(Ordering::AcqRel, Ordering::Acquire, |old| {
        Some(if users.closed { 0 } else { reasons | (old & (POLL_CANCEL | POLL_BACKFILL)) })
    });
    // A stop can run under RM. A worker in hmm_range_fault may be
    // faulting a private page back to RAM and need that same lock.
    // A queued pass observes zero and exits. An in-flight pass takes
    // references of its own and revalidates the ticket before publishing.
    if POLLING.load(Ordering::Acquire) != 0 {
        queue_fault_poll();
    }
}

pub(crate) fn fault_poll_r620(on: bool) {
    let mut users = POLL_USERS.lock();
    users.r620 = if on { users.r620.saturating_add(1) } else { users.r620.saturating_sub(1) };
    let legacy = *LEGACY.lock();
    update_polling(&users, legacy);
}

/// Drop a DMA-leaked GPU's replay buffer reference without waiting for
/// LEGACY or cancelling work. RM teardown may be needed to finish a pending
/// invalidation. Only module exit joins the worker.
pub(crate) fn fault_poll_r620_abandon() {
    let mut users = POLL_USERS.lock();
    users.r620 = users.r620.saturating_sub(1);
    if users.r620 == 0 {
        POLLING.fetch_and(!POLL_R620, Ordering::Release);
    }
}

/// RM is held. Even after a handoff to stock UVM keep servicing cancels
/// already issued by this driver, without claiming stock's rings.
pub(crate) fn fault_poll_cancels() {
    request_poll(POLL_CANCEL);
}

/// RM is held. A handoff can leave pages pending after the last ring stops.
pub(crate) fn fault_poll_backfill() {
    request_poll(POLL_BACKFILL);
}

fn request_poll(reason: u8) {
    let users = POLL_USERS.lock();
    if !users.closed {
        POLLING.fetch_or(reason, Ordering::AcqRel);
        queue_fault_poll();
    }
}

pub(crate) fn legacy_polling(active: bool) {
    let users = POLL_USERS.lock();
    *LEGACY.lock() = active;
    update_polling(&users, active);
}

fn shutdown_polling() {
    let mut users = POLL_USERS.lock();
    users.closed = true;
    update_polling(&users, false);
    drop(users);
    // SAFETY: only module shutdown joins the static work. No RM, UVM,
    // legacy or poll lock is held and new requests cannot rearm polling.
    unsafe { bindings::cancel_delayed_work_sync(Opaque::cast_into(&raw const FAULT_WORK)) };
}

#[cfg(not(nv_rs_edu_guest))]
pub(crate) fn stop_backing_reclaim() {
    if BACKING_LIVE.swap(false, Ordering::AcqRel) {
        unsafe { bindings::disable_delayed_work_sync(Opaque::cast_into(&raw const BACKING_WORK)) };
    }
}

/// Stop the device and drain remaining UVM work and DMA state.
///
/// # Safety
/// Called once during module shutdown, after successful node registration and
/// after PCI users are disconnected. No new fault polling may start.
#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_uvm_node_exit() {
    shutdown_polling();
    #[cfg(not(nv_rs_edu_guest))]
    stop_backing_reclaim();
    unsafe { super::unregister() };
    let deferred = Opaque::cast_into(&raw const DRAIN_WORK);
    unsafe { bindings::cancel_work_sync(deferred) };
    crate::gpu_owner_native::nv_rs_rm_api_lock();
    {
        let _rmapi = RmapiGuard::lock();
        let _uvm = UvmGuard::lock();
        unsafe { nv_rs_uvm_node_cleanup() };
    }
    crate::gpu_owner_native::nv_rs_rm_api_unlock();
    #[cfg(all(nv_rs_unified, CONFIG_PROC_FS))]
    // SAFETY: Device and clients are gone. No driver locks are held while
    // procfs waits for any readers or an in-flight stock module notification.
    unsafe { super::procfs::shutdown() };
    #[cfg(all(nv_rs_unified, CONFIG_HMM_MIRROR, CONFIG_MMU_NOTIFIER, CONFIG_DEVICE_PRIVATE, CONFIG_MIGRATION, nv_rs_migrate_device_range))]
    super::hmm::device::drain_retired();
    #[cfg(all(nv_rs_unified, CONFIG_HMM_MIRROR, CONFIG_MMU_NOTIFIER, CONFIG_DEVICE_PRIVATE, CONFIG_MIGRATION, nv_rs_migrate_device_range, nv_rs_folio_pgmap))]
    // No module-pinned PFNs or fault workers remain. Unregister the
    // pagemaps with neither RM nor UVM held.
    super::hmm::device::pagemap::reclaim(true);
    // Cleanup can enqueue a final deferred free, so join the work a second time.
    unsafe {
        bindings::cancel_work_sync(deferred);
        nv_rs_uvm_drain_cpu_dma_ht();
    }
}
