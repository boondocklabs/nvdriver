//! NVDisplay C37D CRC notifier layout and Core method encoding.

const HEADER_WORDS: usize = 8;
const ENTRY_WORDS: usize = 8;
const MAX_ENTRIES: usize = 2047;

/// CRC notifier size for C37D/C57D display heads.
pub const NOTIFIER_WORDS: usize = HEADER_WORDS + MAX_ENTRIES * ENTRY_WORDS;
pub const SET_CONTEXT_DMA_CRC: u32 = 0x0180;
pub const SET_CRC_CONTROL: u32 = 0x0184;

/// Crtc CRCs copied from a single frame entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameCrc {
    pub compositor: u32,
    pub raster: u32,
    pub output: u32,
}

/// Encode HEAD_SET_CRC_CONTROL for the output protocol and controlling window.
pub fn control(protocol: u32, sor: u32, window: u32) -> u32 {
    // DP_A and DP_B use the scanout formatter. TMDS and FRL use the SOR.
    let source = if matches!(protocol, 8 | 9) {
        0x30
    } else {
        0x50 + (sor & 7)
    };
    (source << 12) | (window & 0x1f)
}

/// A one-shot capture returns the first CRC. STATUS_0 stays in word zero
/// even if further vblanks append 8-word frame records before stop latches.
pub fn latest(words: usize, mut read: impl FnMut(usize) -> u32) -> Option<FrameCrc> {
    if words < HEADER_WORDS + ENTRY_WORDS {
        return None;
    }
    let status = read(0);
    if status & 1 == 0 || status & 0x38 != 0 || status & 0x0fff_0000 == 0 {
        return None;
    }
    Some(FrameCrc {
        compositor: read(11),
        raster: read(12),
        output: read(13),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routes_dp_to_scanout_and_hdmi_to_selected_sor() {
        assert_eq!(control(8, 5, 2), 0x30002);
        assert_eq!(control(9, 5, 2), 0x30002);
        assert_eq!(control(1, 5, 3), 0x55003);
        assert_eq!(control(12, 5, 3), 0x55003);
    }

    #[test]
    fn only_completed_first_entry_is_returned() {
        let mut words = [0; HEADER_WORDS + 3 * ENTRY_WORDS];
        words[11..14].copy_from_slice(&[0x12, 0x34, 0x56]);
        words[19..22].copy_from_slice(&[0x78, 0x9a, 0]);
        for status in [0, 1, 1 << 16, 0x1_0009, 0x1_0011, 0x1_0021] {
            words[0] = status;
            assert_eq!(latest(words.len(), |i| words[i]), None);
        }
        for count in 1..=3 {
            words[0] = (count << 16) | 1;
            assert_eq!(
                latest(words.len(), |i| words[i]),
                Some(FrameCrc {
                    compositor: 0x12,
                    raster: 0x34,
                    output: 0x56,
                }),
            );
        }
    }

    #[test]
    fn rejects_incomplete_entries_without_reading_past_the_buffer() {
        let words = [0; HEADER_WORDS + ENTRY_WORDS - 1];
        assert!(latest(words.len(), |i| words[i]).is_none());
    }
}
