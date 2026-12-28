//! Pascal DVFS policy and VBIOS limits. Frequencies in this interface are
//! graphics kHz (half of GPC2CLK). Each backend retains its native clock and
//! voltage point and its own hardware checks and transition sequence.
//! GP100 also uses graphics FLLs, with separate logic and SRAM rails.
//! Memory-clock programming is outside this policy.

use super::{
    gp100_app_clock, gp100_ladder, gp100_operating_point,
    gp100_vbios_tables::Gp100Tables,
    gp100_voltage::{DOMAIN_LOGIC, DOMAIN_SRAM},
    gp107_clock_pstate::ClockPstates,
    gp107_clock_transition::{self, OperatingPoint},
    gp107_voltage::ThermalVid,
};
use nv_rs_abi::NvStatus;

pub mod governor;

/// The three 14-bit fields in a Pascal VBIOS P-state clock slot.
/// Some chips also use this encoding for the PCIe rate-code slot.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ClockBounds {
    pub nominal_mhz: u16,
    pub min_mhz: u16,
    pub max_mhz: u16,
}

impl ClockBounds {
    pub(crate) const fn from_pstate_words(nominal: u16, range: u32) -> Self {
        Self {
            nominal_mhz: Self::pstate_mhz(nominal),
            min_mhz: Self::pstate_mhz(range as u16),
            max_mhz: Self::pstate_mhz((range >> 14) as u16),
        }
    }

    pub(crate) const fn pstate_mhz(word: u16) -> u16 {
        word & 0x3fff
    }

    /// Return the decoded fields and whether the reserved bits are zero.
    pub(super) fn decode(slot: &[u8; 6]) -> (Self, bool) {
        let nominal = u16::from_le_bytes([slot[0], slot[1]]);
        let limits = u32::from_le_bytes([slot[2], slot[3], slot[4], slot[5]]);
        let bounds = Self::from_pstate_words(nominal, limits);
        (bounds, nominal >> 14 == 0 && limits >> 28 == 0)
    }

    pub(super) const fn ordered(self) -> bool {
        self.min_mhz <= self.nominal_mhz && self.nominal_mhz <= self.max_mhz
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GraphicsLimits {
    pub min_khz: u32,
    pub nominal_khz: u32,
    pub max_khz: u32,
}

impl GraphicsLimits {
    fn from_gpc2_mhz(min: u16, nominal: u16, max: u16) -> Self {
        Self {
            min_khz: u32::from(min) * 500,
            nominal_khz: u32::from(nominal) * 500,
            max_khz: u32::from(max) * 500,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Rail {
    Logic,
    Sram,
}

/// A regulator's VBIOS bounds. The actual operating limits also depend on
/// evaluated VF points, board policies, and the current hardware state.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct VoltageDeviceLimits {
    pub min_uv: u32,
    pub max_uv: u32,
}

pub trait BoardLimits {
    fn graphics_limits(&self) -> Result<GraphicsLimits, NvStatus>;
    fn voltage_device_limits(&self, rail: Rail) -> Option<VoltageDeviceLimits>;
}

impl BoardLimits for Gp100Tables<'_> {
    fn graphics_limits(&self) -> Result<GraphicsLimits, NvStatus> {
        let gpc = self
            .pstates
            .by_level(15)
            .ok_or(NvStatus::NOT_SUPPORTED)?
            .clocks[0];
        Ok(GraphicsLimits::from_gpc2_mhz(
            gpc.min_mhz,
            gpc.nominal_mhz,
            gpc.max_mhz,
        ))
    }

    fn voltage_device_limits(&self, rail: Rail) -> Option<VoltageDeviceLimits> {
        let domain = match rail {
            Rail::Logic => DOMAIN_LOGIC,
            Rail::Sram => DOMAIN_SRAM,
        };
        let device = self.voltage.device_for_domain(domain)?;
        Some(VoltageDeviceLimits {
            min_uv: device.min_uv,
            max_uv: device.max_uv,
        })
    }
}

/// The shared single-rail GP104 and GP107 clock inputs. Select the VBIOS format
/// using the chip-specific constructor, and pass VID data from the same board.
pub struct SingleRailBoard<'a> {
    rom: &'a [u8],
    pstates: ClockPstates<'a>,
    vid: &'a ThermalVid,
}

impl<'a> SingleRailBoard<'a> {
    pub fn gp104(rom: &'a [u8], vid: &'a ThermalVid) -> Result<Self, NvStatus> {
        Ok(Self {
            rom,
            pstates: ClockPstates::from_gp104_rom(rom)?,
            vid,
        })
    }

    pub fn gp107(rom: &'a [u8], vid: &'a ThermalVid) -> Result<Self, NvStatus> {
        Ok(Self {
            rom,
            pstates: ClockPstates::from_rom(rom)?,
            vid,
        })
    }
}

impl BoardLimits for SingleRailBoard<'_> {
    fn graphics_limits(&self) -> Result<GraphicsLimits, NvStatus> {
        let boost = self.pstates.boost_clock(0).ok_or(NvStatus::NOT_SUPPORTED)?;
        let gpc = self
            .pstates
            .state_by_id(boost.pstate_id)
            .ok_or(NvStatus::NOT_SUPPORTED)?
            .clocks[0];
        Ok(GraphicsLimits::from_gpc2_mhz(
            gpc.min_mhz,
            gpc.nominal_mhz,
            gpc.max_mhz,
        ))
    }

    fn voltage_device_limits(&self, rail: Rail) -> Option<VoltageDeviceLimits> {
        match rail {
            Rail::Logic => {
                let (min_uv, max_uv) = self.vid.device_bounds_uv();
                Some(VoltageDeviceLimits { min_uv, max_uv })
            }
            Rail::Sram => None,
        }
    }
}

/// An active performance request, optionally capped by the caller's
/// application, thermal or power policy. Idle asks the adapter to restore
/// its own previously verified baseline.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Demand {
    Idle,
    Active { ceiling_khz: Option<u32> },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Target<P> {
    Restore,
    Apply(P),
}

pub trait OperatingPoints {
    type Point;

    /// Choose an active point under the requested graphics ceiling, or
    /// return an error if there is no supported point under it.
    fn active_point(&self, ceiling_khz: Option<u32>) -> Result<Self::Point, NvStatus>;
}

/// Select a target. The caller owns demand tracking, transition
/// serialization, readback and rollback.
pub fn select<P: OperatingPoints>(
    points: &P,
    demand: Demand,
) -> Result<Target<P::Point>, NvStatus> {
    match demand {
        Demand::Idle => Ok(Target::Restore),
        Demand::Active { ceiling_khz } => points.active_point(ceiling_khz).map(Target::Apply),
    }
}

/// GP100's native multi-rail plan after admission by its board-specific
/// checks. Callers must still use GP100's existing checked move path.
pub struct Gp100Points<'a> {
    pub plan: &'a gp100_ladder::Plan,
    /// A rung at or below the admitted plan ceiling and any live constraints.
    pub highest_rung: usize,
}

impl OperatingPoints for Gp100Points<'_> {
    type Point = gp100_operating_point::Point;

    fn active_point(&self, ceiling_khz: Option<u32>) -> Result<Self::Point, NvStatus> {
        let ceiling = self.highest_rung.min(self.plan.aim());
        let limit = ceiling_khz.map(|khz| khz.saturating_mul(2));
        // Preserve GP100's settling floor for active requests.
        let rung = gp100_app_clock::target_rung(self.plan.rungs, ceiling, limit, false);
        let point = self.plan.point(rung).ok_or(NvStatus::NOT_SUPPORTED)?;
        if limit.is_some_and(|limit| point.clocks[0] > limit) {
            return Err(NvStatus::NOT_SUPPORTED);
        }
        Ok(point)
    }
}

/// GP104/GP107 FLL targets from the VBIOS and the PMU's evaluated VF status.
/// The caller supplies all three inputs from the same initialized board.
pub struct SingleRailPoints<'a> {
    pub board: &'a SingleRailBoard<'a>,
    pub fll: &'a [u8],
    pub vf_status: &'a [u8],
}

impl OperatingPoints for SingleRailPoints<'_> {
    type Point = OperatingPoint;

    fn active_point(&self, ceiling_khz: Option<u32>) -> Result<Self::Point, NvStatus> {
        let point = gp107_clock_transition::boost_operating_point_with_pstates(
            self.board.rom,
            self.fll,
            self.vf_status,
            &self.board.pstates,
            ceiling_khz.map(|khz| u16::try_from(khz / 500).unwrap_or(u16::MAX)),
        )?;
        self.board.vid.expected_duty(point.rail.target_uv)?;
        Ok(point)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gp100_selects_native_points_and_respects_the_graphics_ceiling() {
        let plan = gp100_ladder::plan_for_capture();
        let points = Gp100Points {
            plan: &plan,
            highest_rung: plan.aim(),
        };
        assert_eq!(select(&points, Demand::Idle), Ok(Target::Restore));
        assert_eq!(
            select(&points, Demand::Active { ceiling_khz: None }),
            Ok(Target::Apply(plan.point(plan.aim()).unwrap()))
        );

        let point = plan.point(plan.aim() - 1).unwrap();
        let ceiling_khz = point.clocks[0] / 2;
        assert_eq!(
            select(
                &points,
                Demand::Active {
                    ceiling_khz: Some(ceiling_khz)
                }
            ),
            Ok(Target::Apply(point))
        );
        assert_eq!(
            select(
                &points,
                Demand::Active {
                    ceiling_khz: Some(1)
                }
            ),
            Err(NvStatus::NOT_SUPPORTED)
        );
    }
}
