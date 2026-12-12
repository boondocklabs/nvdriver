//! Pascal PMGR power-monitor status over the PMU framebuffer queue.

use super::{
    pmu_fbq::{self, Queue, Transport},
    pmu_pmgr::{FUNC_BOARDOBJ_GRP_CMD, UNIT_PMGR},
};
use crate::le;
use nv_rs_abi::NvStatus;

pub const STATUS_SURFACE_OFFSET: u32 = 0x38690;
pub const STATUS_SURFACE_BYTES: usize = 0xe20;
pub const STATUS_HEADER_BYTES: usize = 12;
pub const STATUS_REQUEST_BYTES: usize = 0x14;
pub const STATUS_SCRATCH_BYTES: usize = 0x60;
pub(crate) const STATUS_FIELDS: &[(u8, u8)] = &[(0x10, 0x28), (0x11, 1)];

pub const STATUS_MASK_AT: u32 = 8;
pub const CHANNEL_AT: u32 = 0x10;
pub const CHANNEL_POWER_AT: u32 = 0x0c;
const CHANNEL_STRIDE: u32 = 0x60;
const SECONDARY_STATUS_AT: usize = CHANNEL_AT as usize + 32 * CHANNEL_STRIDE as usize;

mod sealed {
    pub trait Sealed {}
}

/// Firmware details for the monitor reply. The chip backend also owns PMGR
/// initialization and must finish loading its board groups before sampling.
pub trait Monitor: sealed::Sealed {
    const BOARD_CHANNEL: u8;
    const MAX_BOARD_MW: u32;
    const SECONDARY_HEADER: Option<[u8; STATUS_HEADER_BYTES]>;
}

pub struct Gp100;

impl sealed::Sealed for Gp100 {}

impl Monitor for Gp100 {
    const BOARD_CHANNEL: u8 = 0;
    const MAX_BOARD_MW: u32 = 300_000;
    const SECONDARY_HEADER: Option<[u8; STATUS_HEADER_BYTES]> = None;
}

/// The GP104 layout captured on the GTX 1070 with stock 580.178.04.
pub struct Gp104;

impl sealed::Sealed for Gp104 {}

impl Monitor for Gp104 {
    const BOARD_CHANNEL: u8 = 0;
    const MAX_BOARD_MW: u32 = 300_000;
    // GP104 sequence 44 at 41.184980 s in the stock GTX 1070 trace. The
    // adjacent header is at 0x392a0 relative to the framebuffer queue surface.
    const SECONDARY_HEADER: Option<[u8; STATUS_HEADER_BYTES]> =
        Some([1, 0xff, 0xff, 0, 7, 0, 0, 0, 0, 0, 0, 0]);
}

/// Class 0x28 BOARDOBJGRP GET_STATUS, as used by GP100 and GP104.
pub const fn status_request() -> [u8; STATUS_REQUEST_BYTES] {
    let mut request = [0; STATUS_REQUEST_BYTES];
    request[1] = UNIT_PMGR;
    request[2] = FUNC_BOARDOBJ_GRP_CMD;
    let mut i = 0;
    while i < STATUS_FIELDS.len() {
        let (offset, value) = STATUS_FIELDS[i];
        request[offset as usize] = value;
        i += 1;
    }
    request
}

/// Prepare the status surface using the E32 header of the loaded monitor group.
pub fn prepare_status<M: Monitor>(
    surface: &mut [u8; STATUS_SURFACE_BYTES],
    monitor_header: &[u8; STATUS_HEADER_BYTES],
) -> Result<(), NvStatus> {
    if monitor_header[0] != 1
        || monitor_header[1] != 0xff
        || monitor_header[2] != STATUS_FIELDS[0].1
    {
        return Err(NvStatus::INVALID_ARGUMENT);
    }
    le::idx::zero(surface);
    le::idx::copy(&mut surface[..STATUS_HEADER_BYTES], monitor_header);
    if let Some(header) = M::SECONDARY_HEADER {
        le::idx::copy(
            &mut surface[SECONDARY_STATUS_AT..SECONDARY_STATUS_AT + STATUS_HEADER_BYTES],
            &header,
        );
    }
    Ok(())
}

/// Raw words for the board-total channel, also used by the GP100 diagnostics.
pub struct BoardStatus {
    pub mask: u32,
    pub channel_type: u32,
    pub power_mw: u32,
}

impl BoardStatus {
    pub fn board_mw<M: Monitor>(&self) -> Option<u32> {
        (self.mask & (1 << M::BOARD_CHANNEL) != 0
            && self.channel_type & 0xff != 0
            && self.power_mw <= M::MAX_BOARD_MW)
            .then_some(self.power_mw)
    }
}

/// Read the board-total channel from a completed status surface. The callback
/// takes a byte offset relative to the start of the status region.
pub fn read_status<M: Monitor, E>(
    mut read: impl FnMut(u32) -> Result<u32, E>,
) -> Result<BoardStatus, E> {
    let mask = read(STATUS_MASK_AT)?;
    let channel = CHANNEL_AT + u32::from(M::BOARD_CHANNEL) * CHANNEL_STRIDE;
    let channel_type = read(channel)?;
    let power_mw = read(channel + CHANNEL_POWER_AT)?;
    Ok(BoardStatus {
        mask,
        channel_type,
        power_mw,
    })
}

/// Query an initialized PMGR through the caller's live framebuffer queue.
/// The caller supplies workspace so the status surface stays off the stack.
pub fn sample_board_mw<M: Monitor>(
    transport: &mut Transport,
    io: &mut impl pmu_fbq::Io,
    monitor_header: &[u8; STATUS_HEADER_BYTES],
    surface: &mut [u8; STATUS_SURFACE_BYTES],
) -> Result<Option<u32>, NvStatus> {
    prepare_status::<M>(surface, monitor_header)?;
    io.surface_write(STATUS_SURFACE_OFFSET, surface)?;
    let mut request = status_request();
    let status =
        transport.execute_with_scratch(io, Queue::Low, &mut request, STATUS_SCRATCH_BYTES)?;
    if status != NvStatus::OK {
        return Err(status);
    }
    let reading = read_status::<M, NvStatus>(|offset| {
        let mut word = [0; 4];
        io.surface_read(STATUS_SURFACE_OFFSET + offset, &mut word)?;
        Ok(le::idx::u32(&word, 0))
    })?;
    Ok(reading.board_mw::<M>())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gpu::{gp100_pmgr, gp100_replay};

    #[test]
    fn status_request_matches_both_pascal_traces() {
        let expected = [
            0, 0x18, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x28, 1, 0, 0,
        ];
        assert_eq!(status_request(), expected);
        let mut out = [0; gp100_replay::MAX_REQUEST];
        assert_eq!(gp100_pmgr::build(&gp100_pmgr::STATUS, &mut out), expected);
        let (fbq_header, heap) =
            pmu_fbq::command_header_with_scratch(0, 0, 44, &expected, STATUS_SCRATCH_BYTES)
                .unwrap();
        // Stock GP104 wrote these words at LPQ slot 0 before the doorbell.
        assert_eq!(heap, 0x88);
        assert_eq!(
            fbq_header,
            [0, 0, 0, 0, 0x88, 0, 0, 0, 0x18, 0x0c, 1, 44, 0, 0, 0, 0, 0x14, 0, 0, 0,]
        );
        let mut wire = status_request();
        wire[4] = pmu_fbq::STATUS_PRESET;
        assert_eq!(
            wire,
            [0, 0x18, 0, 0, 0x1b, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x28, 1, 0, 0,]
        );
    }

    #[test]
    fn gp104_status_surface_matches_stock_headers_and_channel_zero() {
        let mut surface = [0xff; STATUS_SURFACE_BYTES];
        let first_header = [1, 0xff, 0x28, 0, 12, 0, 0, 0, 0x9b, 0x0c, 0, 0];
        prepare_status::<Gp104>(&mut surface, &first_header).unwrap();
        assert_eq!(&surface[..12], &first_header);
        assert_eq!(
            &surface[0xc10..0xc1c],
            &[1, 0xff, 0xff, 0, 7, 0, 0, 0, 0, 0, 0, 0]
        );
        assert!(surface[12..0xc10].iter().all(|&v| v == 0));
        assert!(surface[0xc1c..].iter().all(|&v| v == 0));

        // Stock GP104 reads after PMGR unit 0x18 replied for sequence 44.
        surface[0x10] = 1;
        surface[0x1c..0x20].copy_from_slice(&0x8667u32.to_le_bytes());
        let status =
            read_status::<Gp104, ()>(|offset| Ok(le::idx::u32(&surface, offset as usize))).unwrap();
        assert_eq!(status.board_mw::<Gp104>(), Some(34_407));
        surface[8] &= !1;
        let status =
            read_status::<Gp104, ()>(|offset| Ok(le::idx::u32(&surface, offset as usize))).unwrap();
        assert_eq!(status.board_mw::<Gp104>(), None);
    }
}
