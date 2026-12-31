// SPDX-License-Identifier: MIT
//! Bounded, lossless error records reserved before submitting an OS semaphore wait.
//!
//! All changes are serialized by the RM node lock. A reservation owns a slot,
//! not a file pointer. Close revokes every slot for that file before freeing it,
//! so delayed completion of a revoked reservation cannot reach a reused file.

use super::{wake_rmapi_file, FileContext, NodeLock};
use core::{ptr::NonNull, sync::atomic::Ordering};

const MAX_EVENTS: usize = 512;
const PER_FILE: usize = 128;
const PER_UID: usize = 128;

#[must_use]
pub(crate) struct Reservation(u64);

#[derive(Clone, Copy)]
struct Event {
    file: NonNull<FileContext>,
    uid: u32,
    id: u64,
    posted: u64,
    serial: u64,
    handle: u32,
    status: u32,
}

struct Table {
    sequence: u64,
    events: [Option<Event>; MAX_EVENTS],
}

fn table(_lock: &mut NodeLock) -> &mut Table {
    static mut TABLE: Table = Table {
        sequence: 0,
        events: [None; MAX_EVENTS],
    };
    // SAFETY: only this module accesses TABLE and every access requires the
    // unique RM lock guard. No borrow can outlive the guard or span a callback.
    unsafe { &mut *(&raw mut TABLE) }
}

/// The caller must supply the live RM file owner, with its close path serialized
/// against this lock. The owner is the address exposed by context_new().
#[cfg(nv_rs_unified)]
pub(crate) unsafe fn reserve(lock: &mut NodeLock, owner: u64) -> Option<Reservation> {
    let file = NonNull::new(core::ptr::with_exposed_provenance_mut(owner as usize))?;
    let uid = crate::rmapi_task_native::current_uid();
    let table = table(lock);
    let mut owned = 0;
    let mut user = 0;
    for event in table.events.iter().flatten() {
        owned += usize::from(event.file == file);
        user += usize::from(event.uid == uid);
        if owned >= PER_FILE || user >= PER_UID {
            return None;
        }
    }
    let slot = table.events.iter_mut().find(|e| e.is_none())?;
    // Never recycle a reservation ID, even if a stale token outlives close.
    let id = table.sequence.checked_add(1)?;
    table.sequence = id;
    *slot = Some(Event {
        file,
        uid,
        id,
        posted: 0,
        serial: 0,
        handle: 0,
        status: 0,
    });
    Some(Reservation(id))
}

pub(crate) fn release(lock: &mut NodeLock, reservation: Reservation) {
    let events = &mut table(lock).events;
    if let Some(slot) = events
        .iter_mut()
        .find(|e| e.is_some_and(|e| e.id == reservation.0))
    {
        *slot = None;
    }
}

pub(crate) fn post(
    lock: &mut NodeLock,
    reservation: Reservation,
    handle: u32,
    serial: u64,
    status: u32,
) {
    let table = table(lock);
    let Some(event) = table
        .events
        .iter_mut()
        .flatten()
        .find(|e| e.id == reservation.0)
    else {
        return;
    };
    // Posting order is independent of the order in which credits were reserved.
    table.sequence = table.sequence.saturating_add(1);
    event.posted = table.sequence;
    event.serial = serial;
    event.handle = handle;
    event.status = status;
    let context = event.file.as_ptr();
    // SAFETY: while the node lock is held, close cannot revoke this live slot.
    unsafe {
        (*context).semsurf_ready.fetch_add(1, Ordering::Release);
        wake_rmapi_file(context);
    }
}

pub(crate) fn purge(lock: &mut NodeLock, owner: u64, serial: u64) {
    if serial == 0 {
        return;
    }
    for slot in &mut table(lock).events {
        if let Some(event) = *slot {
            if event.file.as_ptr().addr() as u64 == owner && event.serial == serial {
                *slot = None;
                // SAFETY: only posted records carry a serial, and close revokes under this lock.
                unsafe {
                    (*event.file.as_ptr())
                        .semsurf_ready
                        .fetch_sub(1, Ordering::Release)
                };
            }
        }
    }
}

pub(super) fn dequeue(lock: &mut NodeLock, file: *mut FileContext) -> Option<[u32; 4]> {
    let slot = table(lock)
        .events
        .iter_mut()
        .filter(|e| e.is_some_and(|e| e.file.as_ptr() == file && e.posted != 0))
        .min_by_key(|e| e.map_or(u64::MAX, |e| e.posted))?;
    let event = slot.take()?;
    // SAFETY: the record belongs to a live context until close obtains this lock.
    unsafe {
        (*event.file.as_ptr())
            .semsurf_ready
            .fetch_sub(1, Ordering::Release)
    };
    Some([event.handle, 0, event.status, 0])
}

pub(super) fn close(lock: &mut NodeLock, file: *mut FileContext) {
    for slot in &mut table(lock).events {
        if slot.is_some_and(|e| e.file.as_ptr() == file) {
            *slot = None;
        }
    }
}
