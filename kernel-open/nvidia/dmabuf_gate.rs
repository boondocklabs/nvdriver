// SPDX-License-Identifier: MIT

//! Admission state for a single PCI registration. Independent suspend reasons
//! may overlap. Only the owner of a generation can unwind that generation.

pub(crate) const BLOCK_AER: u32 = 1;
pub(crate) const BLOCK_PM: u32 = 2;
pub(crate) const BLOCK_AER_DISCONNECT: u32 = 4;
pub(crate) const BLOCK_RUNTIME: u32 = 8;
pub(crate) const BLOCK_ALL: u32 = BLOCK_AER | BLOCK_PM | BLOCK_RUNTIME;

#[derive(Clone, Copy)]
pub(super) struct Gate {
    reasons: u32,
    suspended: u32,
    pm: u64,
    runtime: u64,
    established: bool,
    disconnect: u64,
}

impl Gate {
    pub(super) const EMPTY: Self = Self {
        reasons: 0,
        suspended: 0,
        pm: 0,
        runtime: 0,
        established: false,
        disconnect: 0,
    };

    pub(super) fn disconnect(&mut self, through: u64) {
        self.reasons |= BLOCK_AER_DISCONNECT;
        self.disconnect = self.disconnect.max(through);
    }

    pub(super) fn unavailable(&self, seq: u64, cpu: bool) -> bool {
        let mask = if cpu { BLOCK_AER } else { BLOCK_ALL };
        self.suspended != 0
            || self.reasons & mask != 0
            || (self.reasons & BLOCK_AER_DISCONNECT != 0 && seq <= self.disconnect)
    }

    pub(super) fn block(&mut self, reason: u32, generation: u64) -> bool {
        let held = self.established && self.reasons & BLOCK_RUNTIME != 0;
        if reason & BLOCK_RUNTIME != 0 {
            self.runtime = generation;
            self.established = held;
        }
        if reason & BLOCK_PM != 0 {
            self.pm = generation;
        }
        self.reasons |= reason;
        held
    }

    pub(super) fn commit(&mut self) {
        self.suspended |= self.reasons & (BLOCK_AER | BLOCK_PM);
    }

    pub(super) fn commit_runtime(&mut self, generation: u64) {
        if generation != 0 && self.runtime == generation {
            self.established = true;
        }
    }

    pub(super) fn restore(&mut self, reason: u32) {
        if reason & BLOCK_PM != 0 {
            self.pm = 0;
        }
        if reason & BLOCK_RUNTIME != 0 {
            self.runtime = 0;
            self.established = false;
        }
        if reason & BLOCK_AER_DISCONNECT != 0 {
            self.disconnect = 0;
        }
        self.reasons &= !reason;
        self.suspended &= !reason;
    }

    pub(super) fn rollback_pm(&mut self, generation: u64) {
        if generation != 0 && self.pm == generation {
            self.restore(BLOCK_PM);
        }
    }

    pub(super) fn restore_runtime(&mut self, generation: u64, rollback: bool) {
        if generation != 0 && self.runtime == generation && !(rollback && self.established) {
            self.restore(BLOCK_RUNTIME);
        }
    }
}
