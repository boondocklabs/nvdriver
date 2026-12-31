// SPDX-License-Identifier: MIT
//! Keep posting the last published OS-event routes while RM edits its table.
//! The regular coalesced GR0 path stays first. The IRQ thread always runs
//! during a change to handle kernel callbacks and asynchronous waiters.

use crate::gsp_route::{FastNonstallEntry, FAST_NONSTALL_MAX};
use core::pin::Pin;

#[derive(Clone, Copy)]
struct Pending {
    gpu: u32,
    posted: u32,
}

struct Routes {
    entries: [FastNonstallEntry; FAST_NONSTALL_MAX],
    len: usize,
    changing: bool,
    pending: [Pending; super::MAX_GPUS],
}

impl Routes {
    const EMPTY: Self = Self {
        entries: [FastNonstallEntry {
            gpu_id: 0,
            slot_mask: 0,
            owner: 0,
        }; FAST_NONSTALL_MAX],
        len: 0,
        changing: false,
        pending: [Pending { gpu: 0, posted: 0 }; super::MAX_GPUS],
    };

    fn take_posted(&mut self, gpu: u32, mask: u32) -> u32 {
        let Some(p) = self
            .pending
            .iter_mut()
            .find(|p| p.gpu == gpu && p.posted != 0)
        else {
            return 0;
        };
        let posted = p.posted & mask;
        p.posted &= !mask;
        posted
    }

    fn post(&mut self, gpu: u32, mask: u32, mut wake: impl FnMut(u64)) {
        if !self.changing || self.len == 0 {
            // Another IRQ after replacement must reach the new listeners.
            self.take_posted(gpu, mask);
            return;
        }
        let slot = self
            .pending
            .iter()
            .position(|p| p.posted != 0 && p.gpu == gpu)
            .or_else(|| self.pending.iter().position(|p| p.posted == 0));
        // No room for duplicate suppression. Leave all delivery to the thread.
        let Some(slot) = slot else { return };
        let mut posted = 0;
        for route in &self.entries[..self.len] {
            if route.gpu_id == gpu && route.slot_mask & mask != 0 && route.owner != 0 {
                wake(route.owner);
                posted |= route.slot_mask & mask;
            }
        }
        self.pending[slot].gpu = gpu;
        self.pending[slot].posted |= posted;
    }
}

kernel::sync::global_lock! {
    unsafe(uninit) static ROUTES: SpinLockIrq<Routes> = Routes::EMPTY;
}

pub(super) unsafe fn init() {
    // SAFETY: called once before publishing the node or enabling IRQs.
    unsafe { ROUTES.init() };
}

pub(crate) fn begin_change(off: bool) {
    let mut routes = ROUTES.lock();
    routes.changing = !off;
    if off {
        routes.len = 0;
        for p in &mut routes.pending {
            p.posted = 0;
        }
    }
}

pub(crate) fn publish(entries: &[FastNonstallEntry]) {
    let mut routes = ROUTES.lock();
    // Copy complete routes under the IRQ lock. A runtime-sized slice copy
    // lowers to an external memcpy in the freestanding kernel build.
    for (destination, source) in routes.entries[..entries.len()].iter_mut().zip(entries) {
        *destination = *source;
    }
    routes.len = entries.len();
    routes.changing = false;
}

pub(super) fn purge(owner: u64) {
    let mut routes = ROUTES.lock();
    let len = routes.len;
    for entry in &mut routes.entries[..len] {
        if entry.owner == owner {
            entry.owner = 0;
        }
    }
}

pub(crate) fn post(gpu: u32, mask: u32) {
    // SAFETY: release purges the owner under this same IRQ-safe lock before
    // freeing its file. No pointer escapes and the wake is IRQ-safe.
    ROUTES
        .lock()
        .post(gpu, mask, |file| unsafe { super::rmapi_file_post(file) });
}

pub(crate) fn take_unposted(gpu: u32, mask: u32) -> u32 {
    mask & !ROUTES.lock().take_posted(gpu, mask)
}
