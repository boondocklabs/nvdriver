// SPDX-License-Identifier: MIT

//! Deferred PGRAPH recovery. Hard IRQ producers reserve bounded per-GPU storage.

use kernel::{bindings as b, static_lock_class, types::Opaque};

use super::{NodeLock, MAX_GPUS};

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
}

impl Fault {
    const EMPTY: Self = Self {
        generation: 0,
        instance: 0,
        xid: 0,
        mask: 0,
        detail: 0,
        warp_esr: 0,
    };

    fn merge(&mut self, other: Self) -> bool {
        if (self.generation, self.instance, self.xid)
            != (other.generation, other.instance, other.xid)
        {
            return false;
        }
        // Xid 31 encodes one VA and INFO record. Keep the first fault intact.
        if self.xid == 31 {
            return true;
        }
        self.mask |= other.mask;
        if self.xid == 32 {
            self.detail |= other.detail;
            self.warp_esr |= other.warp_esr;
            return true;
        }
        if self.detail == 0 {
            self.detail = other.detail;
        }
        if self.warp_esr == 0 {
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
    diagnostic: Option<Fault>,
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
        diagnostic: None,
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
            && self.diagnostic.is_none()
            && self.dropped.is_none()
    }

    fn push(&mut self, request: Request) {
        for index in 0..self.count {
            let existing = &mut self.ring[(self.head + index) % CAPACITY];
            if existing.fault.merge(request.fault) {
                existing.retries = existing.retries.max(request.retries);
                return;
            }
        }
        if self.has_room() {
            self.ring[(self.head + self.count) % CAPACITY] = request;
            self.count += 1;
        } else {
            self.dropped = Some(request.fault);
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
        Option<Fault>,
    )> {
        if !self.live {
            return None;
        }
        for step in 0..MAX_GPUS {
            let index = (self.cursor + step) % MAX_GPUS;
            let queue = &mut self.queues[index];
            let poll = queue.poll && queue.has_room();
            if queue.count == 0 && !poll && queue.diagnostic.is_none() && queue.dropped.is_none() {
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
                if !queue
                    .diagnostic
                    .as_mut()
                    .is_some_and(|queued| queued.merge(fault))
                {
                    queue.diagnostic = Some(fault);
                }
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
            queue.diagnostic = None;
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

fn log_fault(gpu: u32, fault: Fault, reason: &str) {
    kernel::pr_err!("nvidia_rs: GPU {gpu:#x} Xid {} PGRAPH {reason} (instance={:#x} mask={:#x} detail={:#x} warp={:#x})\n",
        fault.xid, fault.instance, fault.mask, fault.detail, fault.warp_esr);
}

unsafe extern "C" fn run(_: *mut b::work_struct) {
    loop {
        let Some((gpu, epoch, request, poll, diagnostic, dropped)) = with_state(State::next) else {
            return;
        };
        if let Some(fault) = diagnostic {
            log_fault(gpu, fault, "has no context");
        }
        if let Some(fault) = dropped {
            log_fault(gpu, fault, "recovery queue full");
        }
        if let Some(mut request) = request {
            let fault = request.fault;
            let mut retry = false;
            let mut stale;
            let mut chid = u32::MAX;
            let mut tsg = u32::MAX;
            let mut diagnostic = [0; 3];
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
                            gpu, fault.generation, fault.instance, fault.xid, fault.warp_esr,
                        )
                    };
                    chid = result.channel;
                    tsg = result.tsg;
                    diagnostic = result.diag;
                    retry = result.retry;
                    stale = retired;
                }
            }
            if retry && request.retries < RETRIES {
                request.retries += 1;
                unsafe { b::msleep(5) };
                with_state(|state| {
                    if let Some(queue) =
                        state.queue(gpu, false).filter(|queue| queue.epoch == epoch)
                    {
                        queue.reserved -= 1;
                        if !queue.in_flight_stale {
                            queue.push(request);
                        }
                        queue.in_flight_instance = 0;
                    }
                });
            } else {
                if !stale {
                    log_fault(
                        gpu,
                        fault,
                        if retry {
                            "recovery retries exhausted"
                        } else {
                            "fault processed"
                        },
                    );
                }
                with_state(|state| {
                    if let Some(queue) = state.queue(gpu, false).filter(|queue| queue.epoch == epoch) {
                        queue.in_flight_instance = 0;
                    }
                });
                release(gpu, epoch, 1);
            }
        }
        if poll {
            let _lock = NodeLock::uninterruptible();
            unsafe { crate::rmapi_node::nv_rs_rmapi_service_interrupts_for_gpu(gpu) };
        }
    }
}
