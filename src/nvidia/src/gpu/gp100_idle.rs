//! GP100 (Tesla P100): idle clocks under the clock plan (`gp100_pmu_idle_s`).
//!
//! NVIDIA's driver idles a P100 at 405 MHz (its first point, the plan's rung 0, 810000 kHz of
//! the doubled GPC clock). With `gp100_pmu_idle_s` seconds without work, the hold tick lowers
//! the target to rung 0 through the application clock limit's own move (`target_limit`, the
//! lower of the two), and raises it again as soon as work is seen.
//!
//! The signal is read only, from three public sources:
//! - `NV_PTOP_DEVICE_INFO` (0x22700, 64 words): the engines' FIFO engine ids, as Linux's
//!   nouveau reads them (`nvkm/subdev/top/gk104.c`, `gk104_top_parse`: an ENUM word, bits 1:0
//!   = 2, with bit 5 set carries the engine id in bits 29:26). `engine_mask`.
//! - `NV_PFIFO_ENGINE_STATUS(i)` (0x2640 + 8 i): bit 31 `ENGINE` (0 idle, 1 busy) and bit 15
//!   `CTXSW` (a context switch in progress), from NVIDIA's open-gpu-doc
//!   `manuals/volta/gv100/dev_fifo.ref.txt` and nouveau's `gk104_engn_status`
//!   (`nvkm/engine/fifo/gk104.c`; nouveau's GP100 FIFO uses these gk104 engine functions).
//! - `0x40060c` bit 0 (GR busy), read after `0x400700`, as nouveau's `gf100_gr_wait_idle`
//!   (`nvkm/engine/gr/gf100.c`) does to make `0x2640` up to date.
//!
//! An engine counts as working while its busy bit or its context switch bit is set; a read
//! that fails, a PRI error word (0xbadf....) or an all-ones word counts as work too (unknown is
//! never idle). A loaded model server that waits has channels and a resident context but no
//! engine busy: idle. A long kernel with no new submissions keeps GR busy: never idle.

/// `NV_PTOP_DEVICE_INFO`, 64 words.
pub const DEVICE_INFO: u32 = 0x2_2700;
pub const DEVICE_INFO_WORDS: u32 = 64;
/// `NV_PFIFO_ENGINE_STATUS(i)`.
pub const ENGINE_STATUS: u32 = 0x2640;
pub const ENGINE_STATUS_STRIDE: u32 = 8;
/// `NV_PFIFO_ENGINE_STATUS_ENGINE_BUSY` (bit 31).
pub const ENGINE_BUSY: u32 = 1 << 31;
/// `NV_PFIFO_ENGINE_STATUS_CTXSW_IN_PROGRESS` (bit 15).
pub const ENGINE_CTXSW: u32 = 1 << 15;
/// Read first, as nouveau does, so that `ENGINE_STATUS` is up to date.
pub const GR_ACTIVITY: u32 = 0x40_0700;
/// GR status: bit 0 busy.
pub const GR_STATUS: u32 = 0x40_060c;
pub const GR_BUSY: u32 = 1;
/// How often the park loop looks for work with `gp100_pmu_idle_s` set (ms); 1000 without.
pub const POLL_MS: u32 = 100;
/// `gp100_pmu_idle_s` at most (s).
pub const MAX_IDLE_S: u32 = 3600;

/// The `ENGINE_STATUS` indices of the engines in `NV_PTOP_DEVICE_INFO` (bit i: engine id i).
/// 0: none found (the signal is then never idle).
pub fn engine_mask(words: impl IntoIterator<Item = u32>) -> u16 {
    let mut mask = 0u16;
    for word in words {
        if word & 3 == 2 && word & 0x20 != 0 {
            mask |= 1 << ((word >> 26) & 0xf);
        }
    }
    mask
}

/// A word that is not a register value: a failed PRI access (0xbadf....) or all ones.
pub const fn not_a_value(word: u32) -> bool {
    word >> 16 == 0xbadf || word == u32::MAX
}

/// What one look found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seen {
    /// No engine busy.
    Idle,
    /// GR status busy (or unreadable): the word.
    Graphics(u32),
    /// An engine busy, in a context switch, or unreadable: its id and its word.
    Engine(u32, u32),
}

impl Seen {
    pub const fn idle(self) -> bool {
        matches!(self, Self::Idle)
    }

    /// For notes: bit 31 GR, else the engine id in bits 7:0; then the word.
    pub const fn code(self) -> (u32, u32) {
        match self {
            Self::Idle => (0, 0),
            Self::Graphics(word) => (1 << 31, word),
            Self::Engine(id, word) => (id, word),
        }
    }
}

/// One look: the GR status word, then `status(id)` for every engine of `mask` (None: the read
/// failed). Any engine working, or anything unknown, is not idle; an empty mask is not idle.
pub fn look(gr_status: Option<u32>, mask: u16, mut status: impl FnMut(u32) -> Option<u32>) -> Seen {
    match gr_status {
        Some(word) if !not_a_value(word) && word & GR_BUSY == 0 => {}
        Some(word) => return Seen::Graphics(word),
        None => return Seen::Graphics(u32::MAX),
    }
    if mask == 0 {
        return Seen::Engine(0xff, 0);
    }
    for id in 0..16 {
        if mask & (1 << id) == 0 {
            continue;
        }
        match status(id) {
            Some(word) if !not_a_value(word) && word & (ENGINE_BUSY | ENGINE_CTXSW) == 0 => {}
            Some(word) => return Seen::Engine(id, word),
            None => return Seen::Engine(id, u32::MAX),
        }
    }
    Seen::Idle
}

pub use super::pascal_dvfs::governor::ActivityChange as Change;
use super::pascal_dvfs::governor::{Activity, Governor};

/// Adapt the P100's idle timeout and activity probes to the shared governor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IdleWatch {
    idle: Governor,
    light_load: Governor,
    last_busy_ms: Option<u64>,
}

impl IdleWatch {
    pub const NEW: Self = Self {
        idle: Governor::NEW,
        light_load: Governor::NEW,
        last_busy_ms: None,
    };

    /// Drop to the intermediate point after a second without sustained work.
    /// Leave enough time to verify it before the full idle transition.
    pub const fn light(&self) -> bool {
        self.light_load.idle() && !self.idle()
    }

    pub fn restart_light_window(&mut self) {
        self.light_load = Governor::NEW;
    }

    pub const fn idle(&self) -> bool {
        self.idle.idle()
    }

    /// One look at `now_ms`; `after_ms` 0 never enters idle.
    pub fn sample(&mut self, now_ms: u64, idle: bool, after_ms: u64) -> Change {
        let activity = if idle {
            Activity::Quiet
        } else {
            Activity::Busy
        };
        let change = self
            .idle
            .observe(now_ms, activity, (after_ms != 0).then_some(after_ms));
        // A wake requests boost immediately. Isolated engine activity keeps
        // full idle away, but only closely spaced busy polls sustain boost.
        // The hold tick can re-read the same event right after the poll.
        let mut sustained = matches!(change, Change::Woke(_));
        if !idle {
            let gap = self
                .last_busy_ms
                .map_or(u64::MAX, |last| now_ms.saturating_sub(last));
            if gap >= u64::from(POLL_MS) / 2 {
                sustained |= gap <= 4 * u64::from(POLL_MS);
                self.last_busy_ms = Some(now_ms);
            }
        }
        self.light_load.observe(
            now_ms,
            if sustained {
                Activity::Busy
            } else {
                Activity::Quiet
            },
            (after_ms >= 4000).then_some(1000),
        );
        change
    }
}

/// The limit the hold follows: the application clock limit, or, while idle, the lower of it
/// and `idle_khz` (rung 0's GPC clock).
pub fn target_limit(clock_limit: Option<u32>, idle: bool, idle_khz: u32) -> Option<u32> {
    match (clock_limit, idle) {
        (limit, false) => limit,
        (Some(limit), true) => Some(limit.min(idle_khz)),
        (None, true) => Some(idle_khz),
    }
}

/// `gp100_pmu_idle_s` as ms (0: off; above `MAX_IDLE_S`: off).
pub const fn after_ms(idle_s: u32) -> u64 {
    if idle_s > MAX_IDLE_S {
        0
    } else {
        idle_s as u64 * 1000
    }
}

#[cfg(test)]
#[path = "gp100_idle_tests.rs"]
mod tests;
