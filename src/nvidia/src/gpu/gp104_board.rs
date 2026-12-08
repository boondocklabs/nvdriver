//! Read-only admission of GP104 board performance data.
//!
//! The input is the logical BIT image after `rom_image::compact_uefi_in_place`.
//! This module validates table relationships but does not authorize a PMU
//! clock or voltage transition.

use super::{
    gp107_clock_domains::ClockDomains, gp107_clock_programs::ClockPrograms,
    gp107_clock_pstate::ClockPstates, gp107_clock_thermal::ClockThermal, gp107_clock_vfe::ClockVfe,
    gp107_voltage, rom_bit,
};
use nv_rs_abi::NvStatus;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FllTopology {
    pub gpc: u8,
    pub xbar: u8,
    pub sys: u8,
}

pub struct Board<'a> {
    pub domains: ClockDomains<'a>,
    pub programs: ClockPrograms<'a>,
    pub pstates: ClockPstates<'a>,
    pub vfe: ClockVfe<'a>,
    pub thermal: ClockThermal<'a>,
    pub fll: FllTopology,
}

impl<'a> Board<'a> {
    pub fn from_logical_rom(rom: &'a [u8], voltage_group: &mut [u8]) -> Result<Self, NvStatus> {
        let domains = ClockDomains::from_rom(rom)?;
        let programs = ClockPrograms::from_rom(rom)?;
        let pstates = ClockPstates::from_gp104_rom(rom)?;
        let vfe = ClockVfe::from_rom(rom)?;
        programs.validate_vfe(&vfe)?;
        let thermal = ClockThermal::from_rom(rom)?;
        gp107_voltage::serialize_groups(rom, voltage_group)?;
        let fll = FllTopology::from_logical_rom(rom)?;
        Ok(Self {
            domains,
            programs,
            pstates,
            vfe,
            thermal,
            fll,
        })
    }
}

/// Complete the board's logic-rail group with the live PWM duty sampled
/// before upload. The period and duty are validated against the VBIOS device
/// descriptor, so a stale or unreadable register cannot enter the PMU group.
pub fn set_live_vid_duty(groups: &mut [u8], period: u32, duty: u32) -> Result<u32, NvStatus> {
    let vid = gp107_voltage::ThermalVid::from_groups(groups)?;
    let (duty, uv) = vid.readback(period, duty)?;
    let offset = gp107_voltage::DEVICE_GROUP_BYTES + 0x5c;
    if duty > u8::MAX as u32 || groups[offset..offset + 4] != [0, 1, 0, 0] {
        return Err(NvStatus::NOT_SUPPORTED);
    }
    groups[offset] = duty as u8;
    Ok(uv)
}

impl FllTopology {
    pub fn from_logical_rom(rom: &[u8]) -> Result<Self, NvStatus> {
        let invalid = || NvStatus::INVALID_ARGUMENT;
        let bit = rom_bit::locate(rom, 0).map_err(|_| invalid())?;
        if bit.status != NvStatus::OK {
            return Err(bit.status);
        }
        let token = gp107_voltage::token_v2(rom, bit.offset, rom_bit::BitTokenId::Clock)?;
        let (header, records, stride) = gp107_voltage::table_v10(rom, token, 0x10, 6, 15)?;
        if header.len() != 6 || stride != 15 || header[4..6] != [0, 0] {
            return Err(NvStatus::NOT_SUPPORTED);
        }
        let mut topology = Self {
            gpc: 0,
            xbar: 0,
            sys: 0,
        };
        let mut ids = 0u32;
        for row in records.chunks_exact(stride) {
            if row[0] == 0 {
                continue;
            }
            // GP104's active FLL records use 0xff in byte 8, unlike the
            // GP107 PMU group serializer's zero-only admission check.
            if row[0] != 1
                || row[8] != 0xff
                || row[5] == 0xff
                || row[6] == 0xff
                || row[7] & 0x1f == 0
                || row[11..13] == [0, 0]
            {
                return Err(NvStatus::NOT_SUPPORTED);
            }
            let id = 1u32
                .checked_shl(u32::from(row[2]))
                .filter(|mask| ids & mask == 0)
                .ok_or_else(invalid)?;
            ids |= id;
            let count = match row[1] & 0x1f {
                0 => &mut topology.gpc,
                1 => &mut topology.xbar,
                3 => &mut topology.sys,
                _ => return Err(NvStatus::NOT_SUPPORTED),
            };
            *count = count.checked_add(1).ok_or_else(invalid)?;
        }
        if topology.gpc == 0 || topology.xbar == 0 || topology.sys == 0 {
            return Err(NvStatus::NOT_SUPPORTED);
        }
        Ok(topology)
    }
}
