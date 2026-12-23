// SPDX-License-Identifier: MIT
//! Firmware ownership of the CA7D display core. Offsets are relative to the display BAR.
use super::{DP, HDMI};

#[derive(Default, Copy, Clone)]
pub(super) struct Route {
    pub id: u32,
    pub head: u32,
    pub sor: u32,
    pub multi: bool,
    pub rgb8: bool,
}

pub(super) fn matches(ctrl: u32, head: u32) -> bool {
    head < 4 && ctrl & 255 == 1 << head && matches!((ctrl >> 8) & 15, 8 | 9)
}

impl Route {
    pub fn capture(class: u32, id: u32, heads: u32, sors: u32, read: impl Fn(u32) -> u32) -> Self {
        let mut found = Self::default();
        if class != 0xca7d || !id.is_power_of_two() {
            return found;
        }
        for sor in 0..if sors == 0 { 4 } else { sors.min(4) } {
            let ctrl = read(0x300 + sor * 0x20);
            for head in 0..heads.min(4) {
                if !matches(ctrl, head) {
                    continue;
                }
                let owner = read(0x2020 + head * 0x800);
                if owner != 0 && owner != id {
                    continue;
                }
                if found.id != 0 {
                    return Self::default();
                }
                found = Self {
                    id,
                    head,
                    sor,
                    ..Self::default()
                };
            }
        }
        found
    }

    pub fn possible(self, id: u32, connected: u32, mask: u32) -> u32 {
        let primary = 1 << self.head;
        let other = mask & !primary;
        if !self.multi || connected & self.id == 0 || mask & primary == 0 || other == 0 {
            return mask;
        }
        if id == self.id {
            return primary;
        }
        let first = other & other.wrapping_neg();
        let rest = other ^ first;
        first | (rest & rest.wrapping_neg())
    }

    pub fn allows(
        self,
        id: u32,
        head: u32,
        connected: bool,
        heads: u32,
        running: Option<u32>,
    ) -> bool {
        !self.multi
            || self.id == 0
            || !connected
            || (head < heads.min(4)
                && self.possible(id, self.id, (1 << heads.min(4)) - 1) & (1 << head) != 0
                && (id == self.id || running == Some(self.id)))
    }

    pub fn rgb8(self, id: u32, kind: u32) -> bool {
        self.id != 0
            && self.rgb8
            && if id == self.id {
                kind == DP
            } else {
                self.multi && matches!(kind, DP | HDMI)
            }
    }
}

pub(super) fn secondary_tile(head: u32, window: u32, read: impl Fn(u32) -> u32) -> Option<u32> {
    let mut used = 0;
    for i in 0..4 {
        if i != head {
            used |= read(0x2060 + i * 0x800);
        }
    }
    for i in 0..8 {
        if i != window {
            used |= read(0x1014 + i * 0x80);
        }
    }
    (2..=3).find(|tile| used & (1 << tile) == 0)
}

pub(super) fn can_switch_sst(uhbr: bool, busy: bool, sors: u32, read: impl Fn(u32) -> u32) -> bool {
    !uhbr
        && !busy
        && sors <= 4
        && (0..if sors == 0 { 4 } else { sors }).all(|i| read(0x300 + 0x20 * i) & 255 == 0)
}
