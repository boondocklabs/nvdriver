// SPDX-License-Identifier: MIT
//! PCI identity for DMA backings that can outlive a modeset module.
//! Unknown sessions are never treated as stopped.

#[derive(Clone, Copy)]
struct Active {
    gpu: u32,
    id: u64,
    device: usize,
}

#[derive(Clone, Copy)]
struct Verdict {
    gpu: u32,
    id: u64,
    stopped: bool,
}

#[derive(Clone, Copy)]
struct Reset {
    gpu: u32,
    before: Option<u64>,
}

pub(crate) struct Sessions {
    active: [Option<Active>; 32],
    stopped: [Option<Verdict>; 128],
    resets: [Option<Reset>; 32],
}

impl Sessions {
    pub(crate) const fn new() -> Self {
        Self {
            active: [None; 32],
            stopped: [None; 128],
            resets: [None; 32],
        }
    }

    pub(crate) fn current(&self, gpu: u32) -> Option<(u64, usize)> {
        self.active
            .iter()
            .flatten()
            .find(|s| s.gpu == gpu)
            .map(|s| (s.id, s.device))
    }

    pub(crate) fn probe(&mut self, gpu: u32, id: u64, device: usize) {
        if id == 0 || device == 0 {
            return;
        }
        for r in self.resets.iter_mut().flatten() {
            if r.gpu == gpu && r.before.is_none() {
                r.before = Some(id);
            }
        }
        let slot = self
            .active
            .iter()
            .position(|s| s.is_some_and(|s| s.gpu == gpu))
            .or_else(|| self.active.iter().position(Option::is_none));
        if let Some(i) = slot {
            self.active[i] = Some(Active { gpu, id, device });
        }
    }

    pub(crate) fn confirm(&mut self, gpu: u32, id: u64, stopped: bool) -> bool {
        if id == 0 {
            if !stopped {
                return false;
            }
            let slot = self
                .resets
                .iter()
                .position(|s| s.is_some_and(|r| r.gpu == gpu))
                .or_else(|| self.resets.iter().position(Option::is_none));
            let Some(i) = slot else { return false };
            self.resets[i] = Some(Reset {
                gpu,
                before: self.current(gpu).map(|s| s.0),
            });
            for v in self.stopped.iter_mut().flatten() {
                if v.gpu == gpu && self.resets[i].is_some_and(|r| r.before.is_none_or(|b| v.id < b))
                {
                    v.stopped = true;
                }
            }
            return true;
        }
        for s in &mut self.active {
            if s.is_some_and(|v| (v.gpu, v.id) == (gpu, id)) {
                *s = None;
            }
        }
        if let Some(v) = self
            .stopped
            .iter_mut()
            .flatten()
            .find(|v| (v.gpu, v.id) == (gpu, id))
        {
            // A failed join remains unsafe until explicit reset, even if a
            // second cleanup pass has no work left.
            v.stopped &= stopped;
            return true;
        }
        let slot = self.stopped.iter().position(Option::is_none).or_else(|| {
            if !stopped {
                return None;
            }
            self.stopped.iter().position(|s| {
                s.is_some_and(|v| {
                    !v.stopped && !self.resets.iter().flatten().any(|r| v.gpu == r.gpu)
                })
            })
        });
        let Some(i) = slot else { return false };
        self.stopped[i] = Some(Verdict { gpu, id, stopped });
        true
    }

    /// An RM client free or successful runtime stop only speaks for its own
    /// binding. An older allocation needs independent proof of quiescence.
    pub(crate) fn releasable(&self, gpu: u32, id: u64) -> bool {
        id != 0 && (self.current(gpu).is_some_and(|s| s.0 == id) || self.stopped(gpu, id))
    }

    pub(crate) fn stopped(&self, gpu: u32, id: u64) -> bool {
        if self.current(gpu).is_some_and(|a| a.0 == id) {
            return false;
        }
        if let Some(v) = self
            .stopped
            .iter()
            .flatten()
            .find(|v| (v.gpu, v.id) == (gpu, id))
        {
            return v.stopped;
        }
        self.resets
            .iter()
            .flatten()
            .any(|r| r.gpu == gpu && r.before.is_none_or(|b| id != 0 && id < b))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stale_removal_cannot_clear_the_new_binding() {
        let mut s = Sessions::new();
        s.probe(0x100, 1, 99);
        assert_eq!(s.current(0x100), Some((1, 99)));
        s.probe(0x100, 2, 100);
        assert!(s.confirm(0x100, 1, false));
        assert!(s.confirm(0x100, 1, true));
        assert_eq!(s.current(0x100), Some((2, 100)));
        assert!(!s.stopped(0x100, 1));
        assert!(!s.stopped(0x100, 2));
        assert!(s.confirm(0x100, 2, true));
        assert!(s.stopped(0x100, 2));
        assert!(!s.stopped(0x101, 2));
    }

    #[test]
    fn replacement_free_cannot_retire_a_failed_session() {
        let mut s = Sessions::new();
        s.probe(10, 4, 1);
        assert!(s.releasable(10, 4));
        assert!(s.confirm(10, 4, false));
        s.probe(10, 5, 2);
        assert!(!s.releasable(10, 4));
        assert!(!s.releasable(10, 0));
        assert!(s.releasable(10, 5));
        assert!(s.confirm(10, 0, true));
        assert!(s.stopped(10, 4));
        assert!(!s.stopped(10, 5));
        assert!(!s.stopped(11, 4));
        assert!(s.confirm(10, 5, false));
        assert!(!s.releasable(10, 5));
    }

    #[test]
    fn full_table_fails_closed_and_reset_never_covers_a_replacement() {
        let mut s = Sessions::new();
        for id in 1..=128 {
            assert!(s.confirm(0x100, id, true));
        }
        assert!(!s.confirm(0x200, 130, true));
        assert!(!s.stopped(0x200, 130));
        assert!(s.confirm(0x200, 0, true));
        assert!(s.stopped(0x200, 130));
        s.probe(0x200, 131, 22);
        assert!(!s.stopped(0x200, 0));
        assert!(!s.stopped(0x200, 131));
        assert!(!s.stopped(0x200, 132));
        assert!(s.stopped(0x200, 130));
        assert!(s.stopped(0x100, 1));
    }
}
