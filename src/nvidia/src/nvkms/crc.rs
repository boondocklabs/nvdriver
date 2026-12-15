//! NVDisplay C37D CRC notifier layout and Core method encoding.

const HEADER_WORDS: usize = 8;
const ENTRY_WORDS: usize = 8;
const MAX_ENTRIES: usize = 2047;
const FRAME_VALID: u32 = 1 << 31;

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

/// Read the latest completed frame from a notifier filled in frame order.
/// The reader orders DMA loads after each entry's status word.
pub fn latest(words: usize, mut read: impl FnMut(usize) -> u32) -> Option<FrameCrc> {
    let entries = words.saturating_sub(HEADER_WORDS) / ENTRY_WORDS;
    let mut first = 0;
    let mut end = entries.min(MAX_ENTRIES);
    while first < end {
        let entry = first + (end - first) / 2;
        if read(HEADER_WORDS + entry * ENTRY_WORDS) & FRAME_VALID != 0 {
            first = entry + 1;
        } else {
            end = entry;
        }
    }

    let start = HEADER_WORDS + first.checked_sub(1)? * ENTRY_WORDS;
    let crc = FrameCrc {
        compositor: read(start + 3),
        raster: read(start + 4),
        output: read(start + 5),
    };
    (read(start) & FRAME_VALID != 0).then_some(crc)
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
    fn reads_published_frames_with_a_zero_header() {
        let mut words = [0; HEADER_WORDS + 3 * ENTRY_WORDS];
        assert_eq!(latest(words.len(), |i| words[i]), None);
        words[8] = FRAME_VALID;
        words[11..14].copy_from_slice(&[0x12, 0x34, 0x56]);
        words[19..22].copy_from_slice(&[0x78, 0x9a, 0]);
        assert_eq!(latest(words.len(), |i| words[i]).unwrap().output, 0x56);
        words[16] = FRAME_VALID;
        assert_eq!(
            latest(words.len(), |i| words[i]),
            Some(FrameCrc {
                compositor: 0x78,
                raster: 0x9a,
                output: 0,
            }),
        );
    }

    #[test]
    fn rejects_incomplete_entries_without_reading_past_the_buffer() {
        let words = [0; HEADER_WORDS + ENTRY_WORDS - 1];
        assert!(latest(words.len(), |i| words[i]).is_none());
    }
}
