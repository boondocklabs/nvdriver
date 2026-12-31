// SPDX-License-Identifier: MIT
//! HDMI Forum sink capabilities used by both validation and link setup.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub(super) struct Sink {
    max_mhz: u16,
    scdc: bool,
    scramble_low: bool,
    frl: u8,
    dsc: bool,
}

fn intact(block: &[u8]) -> bool {
    block.iter().copied().fold(0u8, u8::wrapping_add) == 0
}

impl Sink {
    pub(super) fn parse(edid: &[u8]) -> Self {
        let mut blocks = edid.chunks_exact(128);
        let Some(base) = blocks.next() else {
            return Self::default();
        };
        if base[..8] != [0, 255, 255, 255, 255, 255, 255, 0] || !intact(base) {
            return Self::default();
        }
        for block in blocks.take(base[126] as usize) {
            if block[0] != 2 || block[1] < 3 || !(5..=127).contains(&block[2]) || !intact(block) {
                continue;
            }
            let mut data = &block[4..block[2] as usize];
            while let Some((&header, rest)) = data.split_first() {
                let Some((payload, tail)) = rest.split_at_checked((header & 31) as usize) else {
                    break;
                };
                data = tail;
                if payload.len() < 7 || payload[3] != 1 {
                    continue;
                }
                let forum = match header >> 5 {
                    3 => payload[..3] == [0xd8, 0x5d, 0xc4],
                    7 => payload[0] == 0x79,
                    _ => false,
                };
                if forum {
                    let rate = payload[6] >> 4;
                    return Self {
                        max_mhz: u16::from(payload[4]) * 5,
                        scdc: payload[5] & 128 != 0,
                        scramble_low: payload[5] & 8 != 0,
                        frl: if rate <= 6 { rate } else { 0 },
                        dsc: payload.get(10).is_some_and(|value| value & 128 != 0),
                    };
                }
            }
        }
        Self::default()
    }

    pub(super) fn caps(self, class: u32) -> u32 {
        let basic = u32::from(self.max_mhz != 0)
            | (u32::from(self.scramble_low) << 1)
            | (u32::from(self.scdc) << 2);
        if class < 0xc67d {
            return basic;
        }
        basic | (u32::from(self.frl) << 3) | (u32::from(self.dsc) * 0xc0)
    }

    pub(super) fn allows(self, class: u32, hz: u64, deep: bool) -> bool {
        let tmds = if deep { hz.saturating_mul(5) / 4 } else { hz };
        if deep && class >= 0xc67d && hz > 324_000_000 && tmds <= 600_000_000 {
            return false;
        }
        match tmds {
            ..=340_000_000 => true,
            ..=600_000_000 => self.scdc && tmds <= u64::from(self.max_mhz) * 1_000_000,
            _ => class >= 0xc67d && frl_rate(tmds).is_some_and(|rate| self.frl >= rate),
        }
    }
}

pub(super) fn frl_rate(tmds: u64) -> Option<u8> {
    Some(match tmds {
        ..=880_000_000 => 3,
        ..=1_180_000_000 => 4,
        ..=1_480_000_000 => 5,
        ..=1_780_000_000 => 6,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn both_forum_encodings_and_clock_caps() {
        for (tag, oui) in [(3, [0xd8, 0x5d, 0xc4]), (7, [0x79, 0, 0])] {
            let mut edid = [0u8; 256];
            edid[1..7].fill(255);
            edid[126] = 1;
            edid[128..133].copy_from_slice(&[2, 3, 16, 0, tag << 5 | 11]);
            edid[133..136].copy_from_slice(&oui);
            edid[136..144].copy_from_slice(&[1, 120, 136, 96, 0, 0, 0, 128]);
            for b in edid.chunks_exact_mut(128) {
                b[127] = 0u8.wrapping_sub(b.iter().copied().fold(0u8, u8::wrapping_add));
            }
            let s = Sink::parse(&edid);
            assert_eq!(s.caps(0xc57d), 7);
            assert_eq!(s.caps(0xc67d), 247);
            assert!(s.allows(0xc67d, 324_000_000, true));
            assert!(!s.allows(0xc67d, 324_000_001, true));
            assert!(s.allows(0xc57d, 480_000_000, true));
            assert!(!s.allows(0xc57d, 600_000_001, false));
            assert!(s.allows(0xc67d, 1_780_000_000, false));
            assert!(!s.allows(0xc67d, 1_780_000_001, false));
            edid[130] -= 1;
            assert!(!Sink::parse(&edid).allows(0xc67d, 340_000_001, false));
            edid[255] = edid[255].wrapping_add(1);
            assert_eq!(Sink::parse(&edid), Sink::default());
        }
    }
}
