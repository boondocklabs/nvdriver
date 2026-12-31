// SPDX-License-Identifier: MIT

//! BAR1 admission and teardown. System suspend and runtime retirement have
//! separate epochs. Neither rollback may undo a newer transition or a loss.

use core::{pin::Pin, ptr};
use kernel::{bindings as b, static_lock_class, sync::Mutex, types::Opaque};

use super::{
    gpu_node, rmapi_bar1_dynamic as mappings,
    rmapi_device_state::{pci_device, DeviceLock},
    rmapi_userd, GpuNode, MAX_GPUS,
};
use crate::dmabuf_native::vram;
pub(crate) use crate::rmapi_node::nv_rs_rmapi_runtime_retirement_pending as runtime_retirement_pending;

const BUSY: i32 = -(b::EBUSY as i32);
type Callback = fn(u32, u32, Option<usize>) -> Result<(), i32>;

// Keep the callback's module alive through the last in-flight operation.
// Never wait for modeset with the device spinlock or an RM lock held.
kernel::sync::global_lock! {
    unsafe(uninit) static MODESET: Mutex<Option<Callback>> = None;
}

#[no_mangle]
pub fn nv_rs_modeset_register_bar1_revoke(callback: Option<Callback>) {
    *MODESET.lock() = callback;
}

// Display teardown is a separate step after the last reversible PM gate.
// In particular, neither saved GSP sessions nor PCI error recovery may
// issue these display commands. Registration pins the callbacks until
// the last in-flight operation completes, independently of BAR1 workers.
type DisplayPm = (fn(u32) -> u32, fn(u32, u32) -> Result<(), i32>);
kernel::sync::global_lock! {
    unsafe(uninit) static DISPLAY_PM: Mutex<Option<DisplayPm>> = None;
}

#[no_mangle]
pub fn nv_rs_modeset_register_display_pm(callbacks: Option<DisplayPm>) {
    *DISPLAY_PM.lock() = callbacks;
}

pub(crate) fn suspend_display(gpu: u32) {
    let callbacks = DISPLAY_PM.lock();
    if let Some((suspend, _)) = *callbacks {
        let client = suspend(gpu);
        with_node(gpu, |n| n.bar1.sleep_client = client);
    }
}

pub(crate) fn sleeping_display_client(gpu: u32) -> Option<u32> {
    with_node(gpu, |n| n.bar1.sleep_client).filter(|client| *client != 0)
}

pub(crate) fn resume_display(gpu: u32) {
    let callbacks = DISPLAY_PM.lock();
    let Some(client) = sleeping_display_client(gpu) else { return };
    if let Some((_, resume)) = *callbacks {
        if let Err(error) = resume(gpu, client) {
            kernel::pr_err!("display session restore failed gpu={:#x} error={}\n", gpu, error);
        }
    }
    with_node(gpu, |n| n.bar1.sleep_client = 0);
}

#[derive(Clone, Copy, PartialEq)]
#[repr(u32)]
enum Operation {
    QuiescePm = 0,
    CommitPm = 1,
    RestorePm = 2,
    Lost = 3,
    QuiesceRuntime = 5,
    CommitRuntime = 6,
    RestoreRuntime = 7,
}

#[derive(Clone, Copy)]
struct Request {
    ticket: u64,
    op: Operation,
    pm: u64,
    runtime: u64,
    resume: bool,
    deadline: Option<usize>,
}

#[derive(Default)]
pub(crate) struct Lifecycle {
    pm: u64,
    runtime: u64,
    dma: u64,
    pub(super) pm_blocked: bool,
    sleep_client: u32,
    userd: bool,
    dynamic: bool,
    limit: Option<u64>,
    ticket: u64,
    pending: Option<Request>,
    done: u64,
    status: i32,
}

impl Lifecycle {
    pub(super) fn new(generation: u32) -> Self {
        let epoch = (u64::from(generation) << 32) | 1;
        Self {
            pm: epoch,
            runtime: epoch,
            ticket: epoch,
            done: epoch,
            ..Self::default()
        }
    }
}

// The caller can only operate on a published slot, and cannot keep a reference
// after releasing DeviceLock. All closures here are non-sleeping.
fn with_node<T>(gpu: u32, f: impl FnOnce(&mut GpuNode) -> T) -> Option<T> {
    let guard = DeviceLock::lock();
    let node = guard.node(gpu)?;
    Some(unsafe { f(&mut *node) })
}

fn now() -> usize {
    unsafe { ptr::read_volatile(&raw const b::jiffies) }
}

fn until(ms: u32) -> usize {
    now().wrapping_add(unsafe { b::__msecs_to_jiffies(ms) }.max(1))
}

fn expired(deadline: usize) -> bool {
    deadline.wrapping_sub(now()) as isize <= 0
}

fn notify(gpu: u32, op: Operation, deadline: Option<usize>, current: impl FnOnce() -> bool) -> i32 {
    let guard = if let Some(end) = deadline {
        loop {
            if expired(end) {
                return BUSY;
            }
            if let Some(guard) = MODESET.try_lock() {
                break guard;
            }
            unsafe { b::msleep(1) };
        }
    } else {
        MODESET.lock()
    };
    if !current() || deadline.is_some_and(expired) {
        return BUSY;
    }
    match *guard {
        None => 0,
        Some(callback) => callback(gpu, op as u32, deadline).err().unwrap_or(0),
    }
}

pub(crate) fn pm_lost_latched(gpu: u32) -> bool {
    with_node(gpu, |n| n.userd_pm_lost || n.dyn_bar1_lost).unwrap_or(false)
}

pub(crate) fn pm_bar1_gen(gpu: u32) -> u64 {
    with_node(gpu, |n| n.bar1.pm).unwrap_or(0)
}

pub(crate) fn runtime_bar1_seq(gpu: u32) -> u64 {
    with_node(gpu, |n| n.bar1.runtime).unwrap_or(0)
}

pub(crate) fn pm_bar1_begin(gpu: u32) -> (u64, u64) {
    with_node(gpu, |n| {
        n.bar1.pm = n.bar1.pm.wrapping_add(1);
        (n.bar1.pm, n.bar1.runtime)
    })
    .unwrap_or_default()
}

fn quiesce(n: &mut GpuNode) {
    if !n.bar1.pm_blocked && !n.userd_pm_lost && !n.dyn_bar1_lost {
        n.bar1.userd |= n.userd_runtime_live;
        n.bar1.dynamic |= n.dyn_bar1_live;
    }
    n.userd_runtime_live = false;
    n.dyn_bar1_live = false;
}

fn block(n: &mut GpuNode, lost: bool) {
    quiesce(n);
    n.bar1.pm = n.bar1.pm.wrapping_add(1);
    n.bar1.runtime = n.bar1.runtime.wrapping_add(1);
    n.bar1.pm_blocked = true;
    n.bar1.userd = false;
    n.bar1.dynamic = false;
    n.bar1.limit = None;
    if lost {
        n.dyn_bar1_lost = true;
        n.userd_pm_lost = true;
        n.static_bar1_end = Some(0);
    }
}

pub(crate) fn block_pm_bar1_admission(gpu: u32) {
    with_node(gpu, |n| block(n, false));
}

pub(crate) fn runtime_userd_ready_pm_gen(gpu: u32, pm: u64) -> bool {
    with_node(gpu, |n| {
        if n.bar1.pm != pm || n.bar1.done != n.bar1.ticket {
            return false;
        }
        n.bar1.pm_blocked = false;
        n.userd_pm_lost = false;
        n.dyn_bar1_lost = false;
        true
    })
    .unwrap_or(false)
}

pub(crate) fn runtime_userd_ready(gpu: u32, verified: bool) {
    if verified {
        runtime_userd_ready_pm_gen(gpu, pm_bar1_gen(gpu));
    } else {
        rmapi_userd::nv_rs_rmapi_runtime_userd_ready(gpu, false);
    }
}

fn restore(n: &mut GpuNode, seq: u64, userd: bool, dynamic: bool) {
    if seq == 0 || seq != n.bar1.runtime || n.bar1.pm_blocked || n.dyn_bar1_lost || n.userd_pm_lost
    {
        return;
    }
    if userd {
        n.userd_runtime_live |= n.bar1.userd && n.pascal_userd_gpu;
        n.bar1.userd = false;
    }
    if dynamic {
        n.dyn_bar1_live |= n.bar1.dynamic;
        n.bar1.dynamic = false;
        if let Some(limit) = n.bar1.limit.take() {
            n.static_bar1_end = Some(limit);
        }
    }
}

pub(crate) fn runtime_userd_ready_seq(gpu: u32, seq: u64) {
    with_node(gpu, |n| restore(n, seq, true, false));
}

pub(crate) fn dyn_bar1_cancel_quiesce_seq(gpu: u32, seq: u64) {
    with_node(gpu, |n| restore(n, seq, false, true));
}

pub(crate) fn revoke_native_dmabufs(gpu: u32, revoke_static: bool) {
    if let Some(dev) = pci_device(gpu) {
        if revoke_static {
            vram::revoke_all_pdev(dev.0);
        } else {
            vram::revoke_dynamic(dev.0);
        }
    }
}

pub(crate) fn quiesce_for_retirement(gpu: u32, seq: &mut u64) -> i32 {
    let dev = pci_device(gpu);
    let mut rollback = None;
    *seq = with_node(gpu, |n| {
        // Gate registration and sequence publication are a single transition.
        // The gate only takes its own spinlock. Wait for importers after
        // releasing DeviceLock and keep the PCI reference across that wait.
        if let Some(dev) = &dev {
            if dev.0 != n.pdev {
                return 0;
            }
            let (generation, held) = vram::block_pdev_runtime(dev.0);
            if !held {
                rollback = Some(generation);
            }
            n.bar1.dma = generation;
        } else if !n.pdev.is_null() {
            return 0;
        }
        quiesce(n);
        n.bar1.runtime = n.bar1.runtime.wrapping_add(1);
        n.bar1.runtime
    })
    .unwrap_or(0);
    if *seq == 0 {
        return if dev.is_some() { BUSY } else { 0 };
    }
    let deadline = until(10_000);
    let mut status = 0;
    if let Some(dev) = &dev {
        status = vram::quiesce_pdev_bounded(dev.0, deadline, false)
            .err()
            .unwrap_or(0);
    }
    if status == 0 {
        status = notify(gpu, Operation::QuiesceRuntime, Some(deadline), || {
            runtime_bar1_seq(gpu) == *seq
        });
    }
    if status != 0 {
        if let (Some(generation), Some(dev)) = (rollback, dev) {
            vram::rollback_runtime_bounded(dev.0, deadline, generation);
        }
    }
    status
}

pub(crate) fn commit_runtime_bar1(gpu: u32) -> u64 {
    let Some((seq, dma)) = with_node(gpu, |n| {
        quiesce(n);
        n.bar1.runtime = n.bar1.runtime.wrapping_add(1);
        if n.static_bar1_end.is_some_and(|v| v != 0) {
            n.bar1.limit = n.static_bar1_end.replace(0);
        }
        (n.bar1.runtime, n.bar1.dma)
    }) else {
        return 0;
    };
    rmapi_userd::nv_rs_rmapi_revoke_runtime_userd(gpu, false);
    mappings::revoke_runtime(gpu, false, true);
    if let Some(dev) = pci_device(gpu) {
        vram::mark_runtime_committed(dev.0, dma);
    }
    notify(gpu, Operation::CommitRuntime, None, || {
        runtime_bar1_seq(gpu) == seq
    });
    seq
}

fn restore_runtime(gpu: u32, seq: u64, rollback: bool) {
    while seq != 0 && runtime_bar1_seq(gpu) == seq {
        let deadline = until(50);
        let status = notify(gpu, Operation::RestoreRuntime, Some(deadline), || {
            runtime_bar1_seq(gpu) == seq
        });
        if status == 0 {
            break;
        }
        if status != BUSY {
            return;
        }
        unsafe { b::msleep(1) };
    }
    let Some(dev) = pci_device(gpu) else { return };
    let Some(Some(dma)) = with_node(gpu, |n| {
        if seq == 0 || seq != n.bar1.runtime || n.bar1.pm_blocked || n.dyn_bar1_lost {
            return None;
        }
        if rollback {
            restore(n, seq, true, true);
        }
        n.bar1.userd = false;
        n.bar1.dynamic = false;
        n.bar1.limit = None;
        Some(n.bar1.dma)
    }) else {
        return;
    };
    while dma != 0 && runtime_bar1_seq(gpu) == seq {
        // Both paths are past commit. Pre-commit rollback refuses to
        // release a committed generation, including an eviction refusal.
        let done = vram::restore_runtime_bounded(dev.0, until(50), dma);
        if done {
            break;
        }
        unsafe { b::msleep(1) };
    }
}

pub(crate) fn restore_runtime_bar1_seq(gpu: u32, seq: u64) {
    restore_runtime(gpu, seq, false);
}
pub(crate) fn rollback_runtime_bar1_seq(gpu: u32, seq: u64) {
    restore_runtime(gpu, seq, true);
}

// CPU PTE invalidation and a modeset callback can both sleep for longer
// than an AER deadline. Each PCI slot owns one serial worker. DeviceLock
// publishes requests and results. Retirement drains it before slot reuse.
static mut WORK: [Opaque<b::work_struct>; MAX_GPUS] = [const { Opaque::uninit() }; MAX_GPUS];

fn work(index: usize) -> *mut b::work_struct {
    // SAFETY: all indices come from the bounded slot table.
    unsafe {
        Opaque::cast_into(
            (&raw const WORK)
                .cast::<Opaque<b::work_struct>>()
                .add(index),
        )
    }
}

pub(super) unsafe fn init_workers() {
    unsafe {
        MODESET.init();
        DISPLAY_PM.init();
        crate::modeset_exports::init_sessions();
        for i in 0..MAX_GPUS {
            b::init_work_with_key(
                work(i),
                Some(worker),
                false,
                c"nv_rs_bar1_pm".as_ptr().cast(),
                static_lock_class!().as_ptr(),
            );
        }
    }
}

pub(super) fn drain_worker(i: usize) {
    if i < MAX_GPUS {
        unsafe { b::flush_work(work(i)) };
    }
}

pub(super) fn drain_workers() {
    for i in 0..MAX_GPUS {
        drain_worker(i);
    }
}

unsafe extern "C" fn worker(item: *mut b::work_struct) {
    let Some(index) = (0..MAX_GPUS).find(|&i| work(i) == item) else {
        return;
    };
    loop {
        let (gpu, request) = {
            let _guard = DeviceLock::lock();
            let node = unsafe { &mut *gpu_node(index) };
            if !node.live {
                return;
            }
            let Some(request) = node.bar1.pending.take() else {
                return;
            };
            (node.gpu_id, request)
        };
        let status = execute(gpu, request);
        with_node(gpu, |n| {
            if n.bar1.ticket == request.ticket {
                n.bar1.done = request.ticket;
                n.bar1.status = status;
            }
        });
    }
}

fn execute(gpu: u32, req: Request) -> i32 {
    let current = || pm_bar1_gen(gpu) == req.pm;
    if !current() {
        return BUSY;
    }
    if matches!(req.op, Operation::CommitPm | Operation::Lost) {
        let lost = req.op == Operation::Lost;
        rmapi_userd::nv_rs_rmapi_revoke_runtime_userd(gpu, lost);
        mappings::revoke_runtime(gpu, lost, req.deadline.is_none());
    }
    let rc = notify(gpu, req.op, req.deadline, current);
    if req.op == Operation::RestorePm && rc == 0 {
        with_node(gpu, |n| {
            if n.bar1.pm != req.pm || n.userd_pm_lost || n.dyn_bar1_lost {
                return;
            }
            n.bar1.pm_blocked = false;
            if req.resume {
                restore(n, req.runtime, true, true);
            }
        });
    }
    rc
}

// Deadline expiry only abandons the wait. A rollback queues behind an
// already-running callback. A newer PM epoch cancels stale restoration.
fn submit(
    gpu: u32,
    op: Operation,
    deadline: Option<usize>,
    wait: bool,
    rollback: Option<(u64, u64, bool)>,
) -> i32 {
    let ticket = {
        let _guard = DeviceLock::lock();
        let Some(i) =
            (0..MAX_GPUS).find(|&i| unsafe { (*gpu_node(i)).live && (*gpu_node(i)).gpu_id == gpu })
        else {
            return 0;
        };
        let n = unsafe { &mut *gpu_node(i) };
        let (pm, runtime, resume) = if let Some(expected) = rollback {
            if n.bar1.pm != expected.0 || n.userd_pm_lost || n.dyn_bar1_lost {
                return BUSY;
            }
            expected
        } else {
            match op {
                Operation::Lost => block(n, true),
                Operation::CommitPm => block(n, false),
                Operation::QuiescePm => quiesce(n),
                Operation::RestorePm if n.dyn_bar1_lost || n.userd_pm_lost => return BUSY,
                _ => {}
            }
            (n.bar1.pm, n.bar1.runtime, false)
        };
        let ticket = n.bar1.ticket.wrapping_add(1);
        n.bar1.ticket = ticket;
        n.bar1.pending = Some(Request {
            ticket,
            op,
            pm,
            runtime,
            resume,
            deadline: if rollback.is_some() { None } else { deadline },
        });
        unsafe {
            b::queue_work_on(
                b::wq_misc_consts_WORK_CPU_UNBOUND as i32,
                b::system_dfl_wq,
                work(i),
            )
        };
        ticket
    };
    if !wait {
        return 0;
    }
    loop {
        match with_node(gpu, |n| {
            if n.bar1.ticket != ticket {
                return Some(BUSY);
            }
            (n.bar1.done == ticket).then_some(n.bar1.status)
        }) {
            Some(None) => {}
            Some(Some(status)) => return status,
            None => return 0,
        }
        if deadline.is_some_and(expired) {
            return BUSY;
        }
        unsafe { b::msleep(1) };
    }
}

pub(crate) fn revoke_runtime_userd_bounded(gpu: u32, lost: bool, deadline: usize) -> i32 {
    submit(
        gpu,
        if lost {
            Operation::Lost
        } else {
            Operation::QuiescePm
        },
        Some(deadline),
        true,
        None,
    )
}

pub(crate) fn revoke_runtime_userd(gpu: u32, lost: bool) -> i32 {
    submit(
        gpu,
        if lost {
            Operation::Lost
        } else {
            Operation::QuiescePm
        },
        None,
        true,
        None,
    )
}

pub(crate) fn schedule_revoke_lost(gpu: u32) {
    submit(gpu, Operation::Lost, None, false, None);
}

pub(crate) fn commit_pm_bar1_suspend(gpu: u32) {
    submit(gpu, Operation::CommitPm, None, true, None);
}

pub(crate) fn commit_pm_bar1_suspend_bounded(gpu: u32, deadline: usize) -> i32 {
    submit(gpu, Operation::CommitPm, Some(deadline), true, None)
}

pub(crate) fn rollback_pm_bar1_bounded(gpu: u32, deadline: usize, resume: bool, pm: u64, seq: u64) {
    submit(
        gpu,
        Operation::RestorePm,
        Some(deadline),
        true,
        Some((pm, seq, resume)),
    );
}

pub(crate) fn restore_bar1_suspend(gpu: u32) {
    submit(gpu, Operation::RestorePm, None, true, None);
}
