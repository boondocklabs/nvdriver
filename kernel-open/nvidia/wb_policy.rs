// SPDX-License-Identifier: MIT
//! Write-back pool policy. A bit identifies the lifetime of a published RM minor.
#[derive(Default)]
pub(super) struct Policy {
    pub major: u32,
    gsp: u32,
    legacy: u32,
}

impl Policy {
    pub const fn new() -> Self {
        Self {
            major: 0,
            gsp: 0,
            legacy: 0,
        }
    }

    pub fn observe(&mut self, minor: u32, boot: Option<u32>) {
        let Some(bit) = 1u32.checked_shl(minor) else {
            return;
        };
        self.gsp &= !bit;
        self.legacy &= !bit;
        if let Some(id) = boot {
            let architecture = ((id >> 3 & 0x20) | (id >> 24 & 0x1f)) << 4;
            if architecture >= 0x160 {
                self.gsp |= bit
            } else {
                self.legacy |= bit
            }
        }
    }

    pub fn limit(&self, mb: i32, shift: u32) -> u64 {
        let cap = match mb {
            -1 if self.major >= 620 && self.gsp != 0 && self.legacy == 0 => 256,
            n if n > 0 => n as u64,
            _ => 0,
        };
        (cap << 20) >> shift
    }
}

pub(super) fn major(version: &[u8]) -> u32 {
    version
        .iter()
        .take_while(|c| c.is_ascii_digit())
        .fold(0u32, |v, c| {
            v.saturating_mul(10).saturating_add(u32::from(*c - b'0'))
        })
}

pub(super) const MIN: usize = 4;
pub(super) const MAX: usize = 9;

// Never join unrelated allocations unless the PFNs and direct map both agree.
pub(super) fn span(pfn: usize, remaining: usize, mut valid: impl FnMut(usize) -> bool) -> usize {
    let mut checked = 0;
    for order in (MIN..=MAX).rev() {
        let count = 1usize << order;
        if count > remaining || pfn & (count - 1) != 0 {
            continue;
        }
        while checked < count && valid(checked) {
            checked += 1
        }
        if checked >= count {
            return count;
        }
    }
    0
}
