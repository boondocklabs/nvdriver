// SPDX-License-Identifier: MIT

//! Deferred PGRAPH recovery. Hard IRQ producers reserve bounded per-GPU storage.

use core::sync::atomic::{AtomicU32, Ordering};
use kernel::{bindings as b, static_lock_class, types::Opaque};

use super::{NodeLock, MAX_GPUS};

// Hard IRQ producers cannot take the node mutex. Publish only the GPU IDs
// whose SM reports MMU_NACK (warp error 0x20 is a real error on Pascal).
static GV100: [AtomicU32; MAX_GPUS] = [const { AtomicU32::new(0) }; MAX_GPUS];

pub(super) fn publish_chip(slot: usize, gpu: u32, boot0: u32) {
    let id = if (boot0 >> 20) & 0x1f0 == 0x140 { gpu } else { 0 };
    GV100[slot].store(id, Ordering::Release);
}

fn has_nack(gpu: u32) -> bool {
    gpu != 0 && GV100.iter().any(|id| id.load(Ordering::Acquire) == gpu)
}

const CAPACITY: usize = 64;
const RETRIES: u8 = 3;

#[derive(Clone, Copy)]
pub(crate) struct Fault {
    pub(crate) generation: u64,
    pub(crate) instance: u64,
    pub(crate) xid: u32,
    pub(crate) mask: u32,
    pub(crate) detail: u32,
    pub(crate) warp_esr: u32,
    pub(crate) restarts: u64,
}

impl Fault {
    fn detail_word(self) -> u64 {
        (u64::from(self.mask) << 32) | u64::from(self.detail)
    }

    const EMPTY: Self = Self {
        generation: 0,
        instance: 0,
        xid: 0,
        mask: 0,
        detail: 0,
        warp_esr: 0,
        restarts: 0,
    };

    fn merge(&mut self, other: Self, nack: bool) -> bool {
        if (self.generation, self.instance, self.xid)
            != (other.generation, other.instance, other.xid)
        {
            return false;
        }
        // Xid 31 encodes one VA and INFO record. Keep the first fault intact.
        if self.xid == 31 {
            return self.detail_word() == other.detail_word()
                && (self.instance == 0 || self.restarts == other.restarts);
        }
        self.restarts = self.restarts.max(other.restarts);
        self.mask |= other.mask;
        if matches!(self.xid, 32 | 80) {
            self.detail |= other.detail;
            self.warp_esr |= other.warp_esr;
            return true;
        }
        if self.detail == 0 || (nack && self.xid == 13 && self.warp_esr == 0x20 && other.warp_esr != 0x20) {
            self.detail = other.detail;
        }
        if (nack && self.warp_esr == 0x20) || (self.warp_esr == 0 && !(nack && other.warp_esr == 0x20)) {
            self.warp_esr = other.warp_esr;
        }
        true
    }
}

#[derive(Clone, Copy)]
struct Request {
    fault: Fault,
    retries: u8,
}

struct Queue {
    gpu: u32,
    epoch: u64,
    ring: [Request; CAPACITY],
    head: usize,
    count: usize,
    reserved: usize,
    poll: bool,
    deadline: Option<u64>,
    diagnostic: Option<Fault>,
    diagnostic_overflow: Option<(u32, Fault)>,
    dropped: Option<Fault>,
    in_flight_instance: u64,
    in_flight_stale: bool,
}

impl Queue {
    const EMPTY: Self = Self {
        gpu: 0,
        epoch: 0,
        ring: [Request {
            fault: Fault::EMPTY,
            retries: 0,
        }; CAPACITY],
        head: 0,
        count: 0,
        reserved: 0,
        poll: false,
        deadline: None,
        diagnostic: None,
        diagnostic_overflow: None,
        dropped: None,
        in_flight_instance: 0,
        in_flight_stale: false,
    };

    fn has_room(&self) -> bool {
        self.count + self.reserved < CAPACITY
    }

    fn idle(&self) -> bool {
        self.count == 0
            && self.reserved == 0
            && !self.poll
            && self.deadline.is_none()
            && self.diagnostic.is_none()
            && self.diagnostic_overflow.is_none()
            && self.dropped.is_none()
    }

    fn diagnose(&mut self, fault: Fault) {
        if let Some(previous) = self.diagnostic.as_mut() {
            if previous.merge(fault, has_nack(self.gpu)) {
                return;
            }
            if previous.generation == fault.generation {
                let count = self.diagnostic_overflow.map_or(0, |(count, _)| count);
                self.diagnostic_overflow = Some((count.saturating_add(1), fault));
                return;
            }
        }
        self.diagnostic = Some(fault);
    }

    fn push(&mut self, request: Request) -> bool {
        let nack = has_nack(self.gpu);
        for index in 0..self.count {
            let existing = &mut self.ring[(self.head + index) % CAPACITY];
            if existing.fault.merge(request.fault, nack) {
                existing.retries = existing.retries.max(request.retries);
                return true;
            }
        }
        if self.has_room() {
            self.ring[(self.head + self.count) % CAPACITY] = request;
            self.count += 1;
            true
        } else {
            self.dropped = Some(request.fault);
            false
        }
    }
}

struct State {
    queues: [Queue; MAX_GPUS],
    epoch: u64,
    cursor: usize,
    live: bool,
}

impl State {
    fn queue(&mut self, gpu: u32, allocate: bool) -> Option<&mut Queue> {
        if !self.live || gpu == 0 {
            return None;
        }
        if let Some(index) = self.queues.iter().position(|queue| queue.gpu == gpu) {
            return Some(&mut self.queues[index]);
        }
        if !allocate {
            return None;
        }
        let queue = self
            .queues
            .iter_mut()
            .find(|queue| queue.gpu == 0 || queue.idle())?;
        self.epoch = self.epoch.wrapping_add(1).max(1);
        queue.gpu = gpu;
        queue.epoch = self.epoch;
        Some(queue)
    }

    fn next(
        &mut self,
    ) -> Option<(
        u32,
        u64,
        Option<Request>,
        bool,
        Option<Fault>,
        Option<(u32, Fault)>,
        Option<Fault>,
    )> {
        if !self.live {
            return None;
        }
        for step in 0..MAX_GPUS {
            let index = (self.cursor + step) % MAX_GPUS;
            let queue = &mut self.queues[index];
            let poll = queue.poll && queue.has_room();
            if queue.count == 0 && !poll && queue.diagnostic.is_none() && queue.diagnostic_overflow.is_none() && queue.dropped.is_none() {
                continue;
            }
            self.cursor = (index + 1) % MAX_GPUS;
            let request = if queue.count == 0 {
                None
            } else {
                let request = queue.ring[queue.head];
                queue.head = (queue.head + 1) % CAPACITY;
                queue.count -= 1;
                queue.reserved += 1;
                queue.in_flight_instance = request.fault.instance;
                queue.in_flight_stale = false;
                Some(request)
            };
            queue.poll &= !poll;
            return Some((
                queue.gpu,
                queue.epoch,
                request,
                poll,
                queue.diagnostic.take(),
                queue.diagnostic_overflow.take(),
                queue.dropped.take(),
            ));
        }
        None
    }
}

static mut LOCK: b::raw_spinlock_t = unsafe { core::mem::zeroed() };
static mut STATE: State = State {
    queues: [const { Queue::EMPTY }; MAX_GPUS],
    epoch: 0,
    cursor: 0,
    live: false,
};
static mut DELAYED: Opaque<b::delayed_work> = Opaque::uninit();
static mut WORK: Opaque<b::work_struct> = Opaque::uninit();

struct Guard(usize);
impl Drop for Guard {
    fn drop(&mut self) {
        unsafe { b::_raw_spin_unlock_irqrestore(&raw mut LOCK, self.0) };
    }
}

fn with_state<T>(f: impl FnOnce(&mut State) -> T) -> T {
    let _guard = Guard(unsafe { b::_raw_spin_lock_irqsave(&raw mut LOCK) });
    // The raw spinlock serializes hard IRQ, teardown and workqueue access.
    f(unsafe { &mut *(&raw mut STATE) })
}

fn work() -> *mut b::work_struct {
    Opaque::cast_into(&raw const WORK)
}

fn kick() {
    unsafe {
        b::queue_work_on(
            b::wq_misc_consts_WORK_CPU_UNBOUND as i32,
            b::system_dfl_wq,
            work(),
        )
    };
}

fn delayed() -> *mut b::delayed_work {
    Opaque::cast_into(&raw const DELAYED)
}

fn ticks() -> u64 {
    // SAFETY: jiffies is a word-sized kernel counter read like READ_ONCE.
    unsafe { (&raw const b::jiffies).read_volatile() as u64 }
}

// All deadlines are at most one u32 millisecond interval away. Compare
// relative to the current tick to order them correctly across wraparound.
fn remaining(deadline: u64, now: u64) -> u64 {
    (deadline.wrapping_sub(now) as i64).max(0) as u64
}

fn schedule_next(state: &State, now: u64) {
    if let Some(delay) = state.queues.iter().filter_map(|q| q.deadline)
        .map(|at| remaining(at, now)).min()
    {
        // SAFETY: the state lock excludes shutdown and the delayed work was initialized at start.
        unsafe { b::mod_delayed_work_on(b::wq_misc_consts_WORK_CPU_UNBOUND as i32,
            b::system_dfl_wq, delayed(), delay as _) };
    }
}

unsafe extern "C" fn promote(_: *mut b::work_struct) {
    with_state(|state| {
        if !state.live { return; }
        let now = ticks();
        let mut ready = false;
        for queue in &mut state.queues {
            if queue.deadline.is_some_and(|at| remaining(at, now) == 0) {
                queue.deadline = None;
                queue.poll = true;
                ready = true;
            }
        }
        if ready { kick(); }
        schedule_next(state, now);
    });
}

pub(crate) fn request_poll_delayed(gpu: u32, delay_ms: u32) {
    with_state(|state| {
        let Some(queue) = state.queue(gpu, true) else { return };
        let now = ticks();
        let delay = unsafe { b::__msecs_to_jiffies(delay_ms.max(1)) } as u64;
        if queue.deadline.is_none_or(|at| remaining(at, now) > delay) {
            queue.deadline = Some(now.wrapping_add(delay));
            schedule_next(state, now);
        }
    });
}

pub(super) fn init() {
    unsafe {
        #[cfg(CONFIG_DEBUG_SPINLOCK)]
        {
            unsafe extern "C" {
                fn __raw_spin_lock_init(
                    lock: *mut b::raw_spinlock_t,
                    name: *const kernel::ffi::c_char,
                    key: *mut b::lock_class_key,
                    inner: i16,
                );
            }
            __raw_spin_lock_init(
                &raw mut LOCK,
                c"nv_rs_pgraph_rc_lock".as_ptr().cast(),
                static_lock_class!().as_ptr(),
                b::lockdep_wait_type_LD_WAIT_SPIN as i16,
            );
        }
        let timer = delayed();
        b::init_work_with_key(
            &raw mut (*timer).work, Some(promote), false,
            c"nv_rs_pgraph_rc_delayed".as_ptr().cast(), static_lock_class!().as_ptr(),
        );
        b::timer_init_key(
            &raw mut (*timer).timer, Some(b::delayed_work_timer_fn), b::TIMER_IRQSAFE,
            c"nv_rs_pgraph_rc_timer".as_ptr().cast(), static_lock_class!().as_ptr(),
        );
        b::init_work_with_key(
            work(),
            Some(run),
            false,
            c"nv_rs_pgraph_rc_work".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
    }
    with_state(|state| state.live = true);
}

pub(super) fn stop() {
    with_state(|state| state.live = false);
    unsafe { b::cancel_delayed_work_sync(delayed()) };
    unsafe { b::cancel_work_sync(work()) };
}

pub(crate) fn reserve(gpu: u32, poll_on_full: bool) -> u64 {
    with_state(|state| {
        let Some(queue) = state.queue(gpu, true) else {
            return 0;
        };
        if queue.has_room() {
            queue.reserved += 1;
            return queue.epoch;
        }
        if poll_on_full {
            queue.poll = true;
            kick();
        }
        0
    })
}

pub(crate) fn request_poll(gpu: u32) {
    with_state(|state| {
        if let Some(queue) = state.queue(gpu, true) {
            queue.deadline = None;
            queue.poll = true;
            kick();
        }
    });
}

pub(crate) fn release(gpu: u32, epoch: u64, slots: u32) {
    with_state(|state| {
        if let Some(queue) = state.queue(gpu, false).filter(|queue| queue.epoch == epoch) {
            queue.reserved = queue.reserved.saturating_sub(slots as usize);
            if queue.poll && queue.has_room() {
                kick();
            }
        }
    });
}

pub(crate) fn submit(gpu: u32, epoch: u64, fault: Fault) {
    with_state(|state| {
        let Some(queue) = state
            .queue(gpu, epoch == 0)
            .filter(|queue| epoch == 0 || queue.epoch == epoch)
        else {
            return;
        };
        if epoch != 0 {
            queue.reserved = queue.reserved.saturating_sub(1);
        }
        if fault.xid != 0 {
            if fault.instance == 0 {
                queue.diagnose(fault);
            } else {
                queue.push(Request { fault, retries: 0 });
            }
        }
        kick();
    });
}

/// A stale request is rejected by the runtime generation once processing takes the RMAPI lock.
pub(crate) fn purge(gpu: u32) {
    with_state(|state| {
        if let Some(queue) = state.queue(gpu, false) {
            queue.gpu = 0;
            queue.count = 0;
            queue.reserved = 0;
            queue.poll = false;
            queue.deadline = None;
            queue.diagnostic = None;
            queue.diagnostic_overflow = None;
            queue.dropped = None;
            queue.in_flight_instance = 0;
            queue.in_flight_stale = false;
        }
    });
}

pub(crate) fn cancel_instance(gpu: u32, instance: u64) {
    if instance == 0 {
        return;
    }
    with_state(|state| {
        let Some(queue) = state.queue(gpu, false) else {
            return;
        };
        let mut kept = 0;
        for index in 0..queue.count {
            let request = queue.ring[(queue.head + index) % CAPACITY];
            if request.fault.instance != instance {
                queue.ring[(queue.head + kept) % CAPACITY] = request;
                kept += 1;
            }
        }
        queue.count = kept;
        if queue.in_flight_instance == instance {
            queue.in_flight_stale = true;
        }
    });
}

/// The deferred worker is not the faulting process. Print only GPU context.
struct FaultLine<'a> {
    gpu: u32,
    fault: Fault,
    result: &'a crate::rmapi_node::FaultRecovery,
    mmu: &'a str,
}

impl kernel::fmt::Display for FaultLine<'_> {
    fn fmt(&self, out: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let gpu = self.gpu;
        let fault = self.fault;
        let result = self.result;
        let [gr, ctx, eng] = result.diag;
        write!(out, "NVRM: Xid (PCI:{:04x}:{:02x}:{:02x}.0): {}, Channel {:08x}, TSG {}, ",
            gpu >> 16, (gpu >> 8) & 0xff, gpu & 0xff, fault.xid, result.channel, result.tsg)?;
        match fault.xid {
            31 => write!(out, "{} (info={:#x} ", self.mmu, fault.warp_esr)?,
            32 | 80 => write!(out, "PBDMA error pbdma_mask={:#x} intr0={:#x} intr1={:#x} (",
                fault.warp_esr, fault.mask, fault.detail)?,
            _ => write!(out, "ExDetail {:#x} warp_esr={:#x} (",
                fault.detail_word(), fault.warp_esr)?,
        }
        write!(out, "inst={:#x} notified={} gr_st={gr:#x} ctx={ctx:#x} eng={eng:#x})",
            fault.instance, result.notified)
    }
}

fn log_fault(gpu: u32, fault: Fault, reason: &str) {
    kernel::pr_err!("nvidia_rs: GPU {gpu:#x} Xid {} PGRAPH {reason} (instance={:#x} mask={:#x} detail={:#x} warp={:#x})\n",
        fault.xid, fault.instance, fault.mask, fault.detail, fault.warp_esr);
}

unsafe extern "C" fn run(_: *mut b::work_struct) {
    loop {
        let Some((gpu, epoch, request, poll, diagnostic, overflow, dropped)) = with_state(State::next) else {
            return;
        };
        if let Some(fault) = diagnostic {
            if fault.xid == 13 && fault.warp_esr == 0x20 && has_nack(gpu) {
                kernel::pr_info!("nvidia_rs: GPU {gpu:#x} MMU_NACK without channel context\n");
            } else {
                log_fault(gpu, fault, "has no context");
            }
        }
        if let Some((count, fault)) = overflow {
            kernel::pr_err!("nvidia_rs: GPU {gpu:#x} dropped {count} PGRAPH diagnostics without context, last Xid {} (detail={:#x} warp={:#x})\n",
                fault.xid, fault.detail_word(), fault.warp_esr);
        }
        if let Some(fault) = dropped {
            log_fault(gpu, fault, "recovery queue full");
        }
        if let Some(mut request) = request {
            let fault = request.fault;
            let mut retry = false;
            let mut waiting = false;
            let mut stale;
            let mut mmu = [0u8; 192];
            let mut recovery = None;
            {
                let _lock = NodeLock::uninterruptible();
                stale = with_state(|state| {
                    state.queue(gpu, false).is_none_or(|queue| {
                        queue.epoch != epoch || queue.in_flight_stale
                    })
                });
                if !stale {
                    // SAFETY: the node lock is held and the queued generation was checked above.
                    let (result, retired) = unsafe {
                        crate::rmapi_node::recover_deferred_fault(
                            gpu, fault.generation, fault.instance, fault.xid, fault.warp_esr, fault.restarts,
                        )
                    };
                    retry = result.retry;
                    waiting = retired && retry;
                    // A cancelled MMU fault has its own recovery queued. A
                    // waiting NACK consumes no IRQ quiesce retry budget.
                    stale = retired && !retry;
                    if !retry && fault.xid == 31 {
                        let va = fault.detail_word();
                        // SAFETY: the node lock protects the architecture lookup.
                        unsafe { crate::rmapi_node::mmu_fault_text(gpu, va, fault.warp_esr, &mut mmu) };
                    }
                    recovery = Some(result);
                }
            }
            let requeue = retry && (waiting || request.retries < RETRIES);
            if requeue {
                if !waiting { request.retries += 1; }
                unsafe { b::msleep(5) };
            }
            // A close or purge may have invalidated this request during the
            // sleep. Serialize the final ownership check and queued-bit clear
            // with channel teardown. Never take the node lock under the spinlock.
            {
                let _lock = NodeLock::uninterruptible();
                let abandoned = with_state(|state| {
                    let Some(queue) = state.queue(gpu, false).filter(|q| q.epoch == epoch) else {
                        stale = true;
                        return false;
                    };
                    stale |= queue.in_flight_stale;
                    queue.reserved -= 1;
                    queue.in_flight_instance = 0;
                    !stale && retry && !(requeue && queue.push(request))
                });
                if abandoned {
                    // SAFETY: the node lock excludes replacement. The helper
                    // additionally checks the runtime generation.
                    unsafe { crate::rmapi_node::abandon_pgraph_fault(
                        gpu, fault.generation, fault.instance, fault.xid,
                    ) };
                }
            }
            if stale && fault.xid == 13 && fault.warp_esr == 0x20 && has_nack(gpu) {
                kernel::pr_info!("nvidia_rs: GPU {gpu:#x} MMU_NACK stops no channel (inst={:#x})\n", fault.instance);
            } else if stale && mmu[0] != 0 {
                let text = core::ffi::CStr::from_bytes_until_nul(&mmu).unwrap_or(c"").to_str().unwrap_or("MMU Fault");
                if recovery.as_ref().is_some_and(|rc| rc.notified != 0) {
                    kernel::pr_info!("nvidia_rs: GPU {gpu:#x} additional MMU fault on stopped channel: {text}\n");
                } else {
                    log_fault(gpu, fault, text);
                }
            } else if !stale && !requeue {
                if retry {
                    log_fault(gpu, fault, "recovery retries exhausted");
                } else if let Some(result) = recovery {
                    let bytes = core::ffi::CStr::from_bytes_until_nul(&mmu).unwrap_or(c"");
                    let line = FaultLine {
                        gpu, fault, result: &result, mmu: bytes.to_str().unwrap_or("MMU Fault"),
                    };
                    kernel::pr_err!("{}\n", line);
                }
            }
        }
        if poll {
            let _lock = NodeLock::uninterruptible();
            unsafe { crate::rmapi_node::nv_rs_rmapi_service_interrupts_for_gpu(gpu) };
        }
    }
}
