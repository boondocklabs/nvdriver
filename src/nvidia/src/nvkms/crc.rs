//! NVDisplay C37D CRC notifier layout and Core method encoding.

/// The notifier covers 336 little endian words, including 32 frame entries.
pub const NOTIFIER_WORDS: usize = 336;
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

/// Read the latest published frame. The reader supplies native-endian words and
/// orders DMA reads after the status word before returning it.
pub fn latest(mut read: impl FnMut(usize) -> u32) -> Option<FrameCrc> {
    let status = read(0);
    let count = ((status >> 16) & 0xfff).min(32) as usize;
    if count == 0 || status & (0x7 << 3) != 0 {
        return None;
    }
    let start = 11 + (count - 1) * 10;
    let crc = FrameCrc {
        compositor: read(start),
        raster: read(start + 1),
        output: read(start + 2),
    };
    // Retry if the device published a new count or overflow during sampling.
    (status == read(0)).then_some(crc)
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
    fn reads_the_latest_complete_frame_and_rejects_overflow() {
        let mut words = [0; NOTIFIER_WORDS];
        assert_eq!(latest(|i| words[i]), None);
        words[0] = 2 << 16;
        words[21..24].copy_from_slice(&[0x12, 0x34, 0x56]);
        assert_eq!(
            latest(|i| words[i]),
            Some(FrameCrc {
                compositor: 0x12,
                raster: 0x34,
                output: 0x56
            }),
        );
        words[0] |= 1 << 4;
        assert_eq!(latest(|i| words[i]), None);
    }

    #[test]
    fn rejects_a_count_that_changes_during_the_read() {
        let mut status_reads = 0;
        assert_eq!(
            latest(|i| {
                if i != 0 {
                    return 0x1234;
                }
                status_reads += 1;
                status_reads << 16
            }),
            None,
        );
    }
}
