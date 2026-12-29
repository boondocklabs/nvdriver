// SPDX-License-Identifier: MIT

//! Separate admission from potentially sleeping exporter teardown. PM/AER
//! callbacks only take a short spinlock and may wait until their own deadline.
//! The worker performs VMA zaps and peer callbacks without holding either lock.

use super::{Export, CPU_UNBOUND, EINVAL, ENODEV, REGISTRY};
use crate::thread_state_native::{lock_irqsave, unlock_irqrestore};
use core::ptr;
use kernel::{bindings as b, static_lock_class, types::Opaque};

#[path = "dmabuf_gate.rs"]
mod gate;
use gate::Gate;
pub(crate) use gate::{BLOCK_AER, BLOCK_AER_DISCONNECT, BLOCK_ALL, BLOCK_PM, BLOCK_RUNTIME};

const BUSY: i32 = -(b::EBUSY as i32);
// RM has 32 minor slots. Reserve twice that many for concurrent detach/attach.
// Probe fails before publication if there is no slot, so no device escapes blocking.
const CAPACITY: usize = 64;

#[derive(Clone, Copy, PartialEq)]
enum Operation {
    Quiesce,
    Suspend,
    Disconnect,
}

#[derive(Clone, Copy)]
struct Request {
    serial: u64,
    op: Operation,
    deadline: Option<usize>,
}

#[derive(Clone, Copy)]
struct Slot {
    dev: *mut b::pci_dev,
    gate: Gate,
    pending: Option<Request>,
    current: u64,
    finished: u64,
    status: i32,
    closing: bool,
}

impl Slot {
    const EMPTY: Self = Self {
        dev: ptr::null_mut(),
        gate: Gate::EMPTY,
        pending: None,
        current: 0,
        finished: 0,
        status: 0,
        closing: false,
    };
}

struct Devices {
    serial: u64,
    slots: [Slot; CAPACITY],
}

impl Devices {
    fn next(&mut self) -> u64 {
        self.serial = self.serial.wrapping_add(1).max(1);
        self.serial
    }

    fn slot(&mut self, dev: *mut b::pci_dev) -> Option<&mut Slot> {
        if dev.is_null() {
            return None;
        }
        self.slots.iter_mut().find(|slot| slot.dev == dev)
    }
}

static mut DEVICES: Devices = Devices {
    serial: 0,
    slots: [Slot::EMPTY; CAPACITY],
};
static mut LOCK: Opaque<b::spinlock_t> = Opaque::uninit();
static mut WORK: [Opaque<b::work_struct>; CAPACITY] = [const { Opaque::uninit() }; CAPACITY];

fn work(index: usize) -> *mut b::work_struct {
    // SAFETY: index is the slot number reserved in DEVICES.
    unsafe {
        Opaque::cast_into(
            (&raw const WORK)
                .cast::<Opaque<b::work_struct>>()
                .add(index),
        )
    }
}

fn locked<R>(run: impl FnOnce(&mut Devices) -> R) -> R {
    // SAFETY: initialized before the PCI driver is registered. No references
    // escape the callback, and no callback recurses or sleeps.
    unsafe {
        let lock = Opaque::cast_into(&raw const LOCK);
        let flags = lock_irqsave(lock);
        let result = run(&mut *(&raw mut DEVICES));
        unlock_irqrestore(lock, flags);
        result
    }
}

pub(super) unsafe fn init() {
    // SAFETY: the module's init path calls us once before probing PCI devices.
    unsafe {
        b::__spin_lock_init(
            Opaque::cast_into(&raw const LOCK),
            c"nv_rs_dmabuf_gate".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
        for i in 0..CAPACITY {
            b::init_work_with_key(
                work(i),
                Some(worker),
                false,
                c"nv_rs_dmabuf_pm".as_ptr().cast(),
                static_lock_class!().as_ptr(),
            );
        }
    }
}

pub(super) fn flush() {
    for i in 0..CAPACITY {
        // SAFETY: all items remain allocated for the entire module lifetime.
        unsafe { b::flush_work(work(i)) };
    }
}

pub(crate) fn register_block_pdev(dev: *mut b::pci_dev) -> Result<(), i32> {
    if dev.is_null() {
        return Err(EINVAL);
    }
    locked(|devices| {
        if devices.slot(dev).is_some() {
            return Err(BUSY);
        }
        let slot = devices
            .slots
            .iter_mut()
            .find(|slot| slot.dev.is_null())
            .ok_or(-(b::ENOSPC as i32))?;
        slot.dev = dev;
        Ok(())
    })
}

pub(crate) fn unregister_block_pdev(dev: *mut b::pci_dev) {
    if dev.is_null() {
        return;
    }
    let index = locked(|devices| {
        let i = devices
            .slots
            .iter()
            .position(|s| s.dev == dev && !s.closing)?;
        devices.slots[i].closing = true;
        Some(i)
    });
    if let Some(i) = index {
        // SAFETY: closing prevents new queue submissions. PCI unregister
        // retains the device until this last work item returns.
        unsafe { b::flush_work(work(i)) };
        locked(|devices| devices.slots[i] = Slot::EMPTY);
    }
}

pub(super) fn admit(dev: *mut b::pci_dev) -> Option<u64> {
    locked(|devices| {
        let sequence = devices.next();
        let slot = devices.slot(dev)?;
        (!slot.closing && !slot.gate.unavailable(sequence, false)).then_some(sequence)
    })
}

pub(super) fn unavailable(entry: &Export, cpu: bool) -> bool {
    locked(|devices| {
        devices
            .slot(entry.device)
            .is_none_or(|slot| slot.closing || slot.gate.unavailable(entry.sequence, cpu))
    })
}

fn block(dev: *mut b::pci_dev, reason: u32) -> (u64, bool) {
    locked(|devices| {
        let generation = devices.next();
        let Some(slot) = devices.slot(dev) else {
            return (0, false);
        };
        if reason & BLOCK_AER_DISCONNECT != 0 {
            slot.gate.disconnect(generation);
        }
        (generation, slot.gate.block(reason, generation))
    })
}

fn change(dev: *mut b::pci_dev, update: impl FnOnce(&mut Gate)) {
    locked(|devices| {
        if let Some(slot) = devices.slot(dev) {
            update(&mut slot.gate);
        }
    });
}

pub(crate) fn block_pdev_reason(dev: *mut b::pci_dev, reason: u32, blocked: bool) {
    if blocked {
        block(dev, reason);
    } else {
        change(dev, |gate| gate.restore(reason));
    }
}

pub(crate) fn block_pdev_pm(dev: *mut b::pci_dev) -> u64 {
    block(dev, BLOCK_PM).0
}

pub(crate) fn block_pdev_runtime(dev: *mut b::pci_dev) -> (u64, bool) {
    block(dev, BLOCK_RUNTIME)
}

pub(crate) fn mark_runtime_committed(dev: *mut b::pci_dev, generation: u64) {
    change(dev, |gate| gate.commit_runtime(generation));
}

pub(crate) fn restore_pdev(dev: *mut b::pci_dev) {
    change(dev, |gate| gate.restore(BLOCK_PM));
}

pub(crate) fn restore_aer_pdev(dev: *mut b::pci_dev) {
    change(dev, |gate| gate.restore(BLOCK_AER));
}

// Restore only changes admission. There is no per-export lock to wait for:
// a subsequent fault/map always consults the current generation.
pub(crate) fn restore_pdev_bounded(dev: *mut b::pci_dev, _: usize, generation: u64) {
    change(dev, |gate| gate.rollback_pm(generation));
}

pub(crate) fn rollback_runtime_bounded(dev: *mut b::pci_dev, _: usize, generation: u64) -> bool {
    change(dev, |gate| gate.restore_runtime(generation, true));
    true
}

pub(crate) fn restore_runtime_bounded(dev: *mut b::pci_dev, _: usize, generation: u64) -> bool {
    change(dev, |gate| gate.restore_runtime(generation, false));
    true
}

fn left(deadline: usize) -> usize {
    let now = unsafe { ptr::read_volatile(&raw const b::jiffies) };
    (deadline.wrapping_sub(now) as isize).max(0) as usize
}

fn submit(
    dev: *mut b::pci_dev,
    op: Operation,
    deadline: Option<usize>,
    wait: bool,
) -> Result<(), i32> {
    if dev.is_null() {
        return Ok(());
    }
    let serial = locked(|devices| {
        let serial = devices.next();
        let index = devices
            .slots
            .iter()
            .position(|s| s.dev == dev && !s.closing)
            .ok_or(ENODEV)?;
        let slot = &mut devices.slots[index];
        if op == Operation::Disconnect {
            slot.gate.disconnect(serial);
        }
        if op == Operation::Suspend {
            slot.gate.commit();
        }
        if !super::super::any_live() {
            return Ok(0);
        }
        if slot.pending.is_some() && op != Operation::Disconnect {
            return Err(BUSY);
        }
        slot.pending = Some(Request {
            serial,
            op,
            deadline,
        });
        // SAFETY: the device registration owns this work item until unregister.
        unsafe { b::queue_work_on(CPU_UNBOUND, b::system_percpu_wq, work(index)) };
        Ok(serial)
    })?;
    if !wait || serial == 0 {
        return Ok(());
    }
    loop {
        if let Some(result) = locked(|devices| {
            let Some(slot) = devices.slot(dev) else {
                return Some(Err(ENODEV));
            };
            if slot.finished == serial {
                Some(if slot.status == 0 {
                    Ok(())
                } else {
                    Err(slot.status)
                })
            } else if slot.current != serial && slot.pending.is_none_or(|req| req.serial != serial)
            {
                Some(Err(BUSY))
            } else {
                None
            }
        }) {
            return result;
        }
        if deadline.is_some_and(|d| left(d) == 0) {
            return Err(BUSY);
        }
        unsafe { b::msleep(1) };
    }
}

pub(crate) fn invalidate_pdev_nowait(dev: *mut b::pci_dev) {
    let _ = submit(dev, Operation::Disconnect, None, false);
}

pub(crate) fn quiesce_pdev_bounded(
    dev: *mut b::pci_dev,
    deadline: usize,
    permanent: bool,
) -> Result<(), i32> {
    submit(
        dev,
        if permanent {
            Operation::Disconnect
        } else {
            Operation::Quiesce
        },
        Some(deadline),
        true,
    )
}

pub(crate) fn commit_pdev_suspend_bounded(
    dev: *mut b::pci_dev,
    deadline: usize,
) -> Result<(), i32> {
    submit(dev, Operation::Suspend, Some(deadline), true)
}

pub(crate) fn commit_pdev_suspend(dev: *mut b::pci_dev) {
    let _ = submit(dev, Operation::Suspend, None, true);
}

unsafe extern "C" fn worker(item: *mut b::work_struct) {
    let Some(index) = (0..CAPACITY).find(|i| work(*i) == item) else {
        return;
    };
    while let Some((dev, request)) = locked(|devices| {
        let slot = &mut devices.slots[index];
        let request = slot.pending.take()?;
        slot.current = request.serial;
        Some((slot.dev, request))
    }) {
        let status = drain(dev, request).err().unwrap_or(0);
        locked(|devices| {
            let slot = &mut devices.slots[index];
            slot.current = 0;
            slot.finished = request.serial;
            slot.status = status;
        });
    }
}

fn drain(dev: *mut b::pci_dev, request: Request) -> Result<(), i32> {
    let mut through = request.serial;
    let mut result = Ok(());
    loop {
        if request.deadline.is_some_and(|d| left(d) == 0) {
            return Err(BUSY);
        }
        // The registry is newest first. Snapshot a bounded number of file
        // references before sleeping in importer or mm callbacks. Removal
        // concurrent with this scan performs its own permanent drain.
        let mut batch = [None; 16];
        let more = {
            let registry = REGISTRY.lock();
            let mut cursor = registry.live;
            for row in &mut batch {
                while !cursor.is_null() {
                    // SAFETY: REGISTRY owns the list and serializes release.
                    let entry = unsafe { &mut *cursor };
                    cursor = entry.next;
                    if entry.device != dev || entry.sequence > through {
                        continue;
                    }
                    through = entry.sequence.saturating_sub(1);
                    if request.op == Operation::Disconnect {
                        entry.revoked = true;
                    }
                    let buf = entry.dmabuf;
                    if !unsafe { b::get_file_active(&raw mut (*buf).file) }.is_null() {
                        let had_peer = entry.peer_mapped;
                        *row = Some((ptr::from_mut(entry), buf, had_peer));
                        break;
                    }
                }
            }
            !cursor.is_null()
        };
        for (entry, buf, had_peer) in batch.into_iter().flatten() {
            // SAFETY: get_file_active keeps both dma_buf and its private data
            // valid. Drop every borrowed reference even on partial failure.
            if request.deadline.is_some_and(|d| left(d) == 0) {
                result = Err(BUSY);
            } else if let Err(err) = unsafe { drain_one(entry, buf, had_peer, request) } {
                result = Err(err);
            }
            unsafe { b::dma_buf_put(buf) };
        }
        if !more {
            return result;
        }
    }
}

unsafe fn drain_one(
    entry: *mut Export,
    buf: *mut b::dma_buf,
    had_peer: bool,
    request: Request,
) -> Result<(), i32> {
    unsafe {
        if request.op != Operation::Quiesce {
            b::unmap_mapping_range((*(*buf).file).f_mapping, 0, 0, 1);
        }
        if request.op == Operation::Suspend {
            return Ok(());
        }
        let resv = (*buf).resv;
        let wait = move |ticks| {
            b::dma_resv_wait_timeout(
                resv,
                b::dma_resv_usage_DMA_RESV_USAGE_BOOKKEEP,
                false,
                ticks,
            )
        };
        if request.op == Operation::Quiesce && !had_peer && wait(0) > 0 {
            return Ok(());
        }
        // A wedged importer must not hold up unrelated GPUs. The asynchronous
        // disconnect path has no caller deadline, so cap each peer wait too.
        let deadline = request.deadline.unwrap_or_else(|| {
            ptr::read_volatile(&raw const b::jiffies).wrapping_add(b::__msecs_to_jiffies(5000))
        });
        while b::ww_mutex_trylock(&raw mut (*resv).lock, ptr::null_mut()) == 0 {
            if left(deadline) == 0 {
                return Err(BUSY);
            }
            b::msleep(1);
        }
        b::dma_buf_invalidate_mappings(buf);
        b::ww_mutex_unlock(&raw mut (*resv).lock);
        if wait(left(deadline)) <= 0 && wait(0) <= 0 {
            return Err(BUSY);
        }
        loop {
            {
                let _registry = REGISTRY.lock();
                if (*entry).maps == 0 {
                    return Ok(());
                }
            }
            if left(deadline) == 0 {
                return Err(BUSY);
            }
            b::msleep(1);
        }
    }
}
