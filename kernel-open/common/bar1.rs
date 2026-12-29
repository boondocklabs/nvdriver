// SPDX-License-Identifier: MIT

//! NVKMS/DRM BAR1 admission word. Preparation drains peers and kernel
//! borrows but leaves direct userspace faults working until commit.

use core::sync::atomic::{AtomicU32, Ordering};

const SYSTEM: u32 = 1;
const RUNTIME: u32 = 2;
const LOST: u32 = 4;
const PREPARE_SYSTEM: u32 = 8;
const PREPARE_RUNTIME: u32 = 16;
const REASONS: u32 = SYSTEM | RUNTIME | LOST | PREPARE_SYSTEM | PREPARE_RUNTIME;
const PIN: u32 = REASONS + 1;

pub(crate) fn next(previous: u32, op: u32) -> Option<u32> {
    Some(match op {
        0 => previous | PREPARE_SYSTEM,
        1 => (previous & !PREPARE_SYSTEM) | SYSTEM,
        2 => previous & !(PREPARE_SYSTEM | SYSTEM),
        3 => previous | LOST,
        5 => previous | PREPARE_RUNTIME,
        6 => (previous & !PREPARE_RUNTIME) | RUNTIME,
        7 => previous & !(PREPARE_RUNTIME | RUNTIME),
        _ => return None,
    })
}

pub(crate) fn set(gate: &AtomicU32, reasons: u32) -> bool {
    gate.try_update(Ordering::AcqRel, Ordering::Acquire, |word| {
        let pins = word & !REASONS;
        if pins != 0 && reasons != 0 && reasons & LOST == 0 {
            return None;
        }
        Some(pins | reasons)
    })
    .is_ok()
}

pub(crate) fn user_access(gate: &AtomicU32) -> bool {
    gate.load(Ordering::Acquire) & (SYSTEM | RUNTIME | LOST) == 0
}

pub(crate) fn peer_access(gate: &AtomicU32) -> bool {
    gate.load(Ordering::Acquire) & REASONS == 0
}

pub(crate) fn pin(gate: &AtomicU32) -> bool {
    gate.try_update(Ordering::AcqRel, Ordering::Acquire, |word| {
        if word & REASONS == 0 {
            word.checked_add(PIN)
        } else {
            None
        }
    })
    .is_ok()
}

pub(crate) fn unpin(gate: &AtomicU32) {
    let _ = gate.try_update(Ordering::Release, Ordering::Relaxed, |word| {
        word.checked_sub(PIN)
    });
}
