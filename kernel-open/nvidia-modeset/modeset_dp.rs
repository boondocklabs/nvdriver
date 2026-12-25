// SPDX-License-Identifier: MIT
//! RM-managed DisplayPort SST. One coherent probe result per display bit.
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

pub(super) struct Cache {
    generation: AtomicU32,
    slots: [AtomicU64; 32],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Sink {
    pub rate: u8,
    pub lanes: u8,
    pub enhanced: bool,
    pub repeaters: Option<u8>,
}

impl Cache {
    pub fn begin(&self) -> u32 {
        self.generation
            .fetch_add(1, Ordering::Relaxed)
            .wrapping_add(1)
    }

    fn slot(&self, id: u32) -> Option<&AtomicU64> {
        if !id.is_power_of_two() {
            return None;
        }
        self.slots.get(id.trailing_zeros() as usize)
    }

    pub fn publish(&self, id: u32, generation: u32, sink: Option<Sink>) {
        let Some(slot) = self.slot(id) else { return };
        // Keep the generation even on disconnect. A slow AUX read must not
        // resurrect a monitor after a more recent observation.
        let data = sink.map_or(0, |s| {
            u64::from(s.rate)
                | (u64::from(s.lanes) << 8)
                | (u64::from(s.enhanced) << 16)
                | (u64::from(s.repeaters.unwrap_or(255)) << 24)
        });
        let _ = slot.try_update(Ordering::Release, Ordering::Relaxed, |old| {
            let delta = generation.wrapping_sub((old >> 32) as u32);
            (old == 0 || (delta as i32) > 0).then_some((u64::from(generation) << 32) | data)
        });
    }

    pub fn load(&self, id: u32) -> Sink {
        let word = self.slot(id).map_or(0, |slot| slot.load(Ordering::Acquire));
        if word as u8 == 0 {
            return Sink {
                rate: 30,
                lanes: 4,
                enhanced: false,
                repeaters: None,
            };
        }
        let count = (word >> 24) as u8;
        Sink {
            rate: word as u8,
            lanes: (word >> 8) as u8,
            enhanced: word & (1 << 16) != 0,
            repeaters: (count <= 6).then_some(count),
        }
    }
}

pub(super) fn probe(
    mut read: impl FnMut(u32, &mut [u8]) -> bool,
    rm_count: impl FnOnce() -> Option<u8>,
) -> Option<Sink> {
    let mut interval = [0];
    if !read(14, &mut interval) {
        return None;
    }
    let mut block = [0; 16];
    if !read(if interval[0] & 128 != 0 { 0x2200 } else { 0 }, &mut block) {
        return None;
    }
    let mut phy = [0; 3];
    let count = if read(0xf0000, &mut phy) && phy[2].is_power_of_two() && phy[2] >= 4 {
        phy[2].leading_zeros() as u8 + 1
    } else {
        0
    };
    Some(Sink {
        rate: match block[1] {
            v @ (6 | 10 | 20 | 30) => v,
            _ => 10,
        },
        lanes: match block[2] & 31 {
            v @ (0 | 1 | 2 | 4) => v,
            8 => 4,
            _ => 1,
        },
        enhanced: block[2] & 128 != 0,
        repeaters: rm_count().filter(|&v| v == count),
    })
}

impl Sink {
    // Preserve the framebuffer format. Only the transmitted pixel depth changes.
    pub fn plan(self, hz: u32, deep: bool, max_rate: u8) -> Option<(u32, bool)> {
        if hz == 0 || self.lanes == 0 {
            return None;
        }
        for ten in [true, false] {
            if ten && !deep {
                continue;
            }
            let need = u64::from(hz) * if ten { 30 } else { 24 };
            let limit = self.rate.min(max_rate);
            for rate in [6, 10, 20, 30] {
                if rate > limit {
                    break;
                }
                let mbps = u64::from(rate) * 216 * u64::from(self.lanes);
                // RM may use the nominal ceiling when no higher rate exists.
                if need < mbps * 994_000 || (rate == limit && need <= mbps * 1_000_000) {
                    return Some(((u32::from(rate) << 8) | u32::from(self.lanes), ten));
                }
            }
        }
        None
    }
}

pub(super) fn train(
    data: u32,
    downspread: bool,
    repeaters: Option<u8>,
    mut issue: impl FnMut(u32, u32) -> Result<(), u32>,
    mut wait: impl FnMut(u32),
) -> bool {
    let cmd =
        0x83 | if downspread { 0 } else { 0x104 } | if repeaters.is_some() { 1 << 13 } else { 0 };
    for target in (0..=repeaters.unwrap_or(0)).rev() {
        let request = data | (u32::from(target) << 19);
        let mut trained = false;
        for attempt in 0..3 {
            match issue(cmd, request) {
                Ok(()) => {
                    trained = true;
                    break;
                }
                Err(ms) if ms != 0 && attempt < 2 => wait(ms.min(1000)),
                _ => break,
            }
        }
        if !trained && issue(cmd | (1 << 14), request).is_err() {
            return false;
        }
    }
    true
}
