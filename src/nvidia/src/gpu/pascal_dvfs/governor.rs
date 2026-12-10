//! Runtime graphics-clock policy shared by Pascal adapters. The adapter
//! supplies activity and board-specific limits, then applies the selected
//! point through its existing clock transition and readback path.

use super::{select, Demand, OperatingPoints, Target};
use nv_rs_abi::NvStatus;

/// Activity confirmed by submissions or by the engine activity counters.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Activity {
    Busy,
    Quiet,
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ActivityChange {
    None,
    WentIdle(u64),
    Woke(u64),
}

/// Limits in graphics kHz. The hardware adapter supplies thermal and power
/// ceilings according to its board policy and the available sensor readings.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Ceilings {
    pub application_khz: Option<u32>,
    pub thermal_khz: Option<u32>,
    pub power_khz: Option<u32>,
}

impl Ceilings {
    pub fn effective(self) -> Option<u32> {
        [self.application_khz, self.thermal_khz, self.power_khz]
            .into_iter()
            .flatten()
            .min()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Governor {
    quiet_since_ms: Option<u64>,
    idle_since_ms: Option<u64>,
}

impl Default for Governor {
    fn default() -> Self {
        Self::NEW
    }
}

impl Governor {
    pub const NEW: Self = Self {
        quiet_since_ms: None,
        idle_since_ms: None,
    };

    pub const fn idle(&self) -> bool {
        self.idle_since_ms.is_some()
    }

    /// Observe activity at a monotonic timestamp. `None` disables idle entry
    /// and `Some(0)` allows immediate idle entry. Unknown activity breaks the
    /// quiet interval because idleness requires affirmative evidence.
    pub fn observe(
        &mut self,
        now_ms: u64,
        activity: Activity,
        idle_delay_ms: Option<u64>,
    ) -> ActivityChange {
        if activity != Activity::Quiet {
            self.quiet_since_ms = None;
            return match self.idle_since_ms.take() {
                Some(since) => ActivityChange::Woke(now_ms.saturating_sub(since)),
                None => ActivityChange::None,
            };
        }
        let quiet_since = *self.quiet_since_ms.get_or_insert(now_ms);
        let quiet_ms = now_ms.saturating_sub(quiet_since);
        if self.idle() || idle_delay_ms.is_none_or(|delay| quiet_ms < delay) {
            return ActivityChange::None;
        }
        self.idle_since_ms = Some(now_ms);
        ActivityChange::WentIdle(quiet_ms)
    }

    /// Resolve the current demand, including limit changes between activity
    /// samples. An idle restore is allowed under a ceiling only if the
    /// verified restore clock is itself within that ceiling.
    pub fn demand(&self, ceilings: Ceilings, restore_khz: Option<u32>) -> Demand {
        let ceiling_khz = ceilings.effective();
        if self.idle()
            && ceiling_khz.is_none_or(|ceiling| restore_khz.is_some_and(|idle| idle <= ceiling))
        {
            Demand::Idle
        } else {
            Demand::Active { ceiling_khz }
        }
    }

    /// Choose a native operating point. A successful selection still
    /// requires the adapter's hardware checks, transition and confirmation.
    pub fn target<P: OperatingPoints>(
        &self,
        points: &P,
        ceilings: Ceilings,
        restore_khz: Option<u32>,
    ) -> Result<Target<P::Point>, NvStatus> {
        select(points, self.demand(ceilings, restore_khz))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Points;

    impl OperatingPoints for Points {
        type Point = u32;

        fn active_point(&self, ceiling_khz: Option<u32>) -> Result<u32, NvStatus> {
            [1_800_000, 1_200_000, 900_000]
                .into_iter()
                .find(|&khz| ceiling_khz.is_none_or(|cap| khz <= cap))
                .ok_or(NvStatus::NOT_SUPPORTED)
        }
    }

    #[test]
    fn sustained_quiet_restores_and_busy_or_unknown_wakes() {
        let mut governor = Governor::NEW;
        let delay = Some(200);
        assert_eq!(
            governor.observe(100, Activity::Quiet, delay),
            ActivityChange::None
        );
        assert_eq!(
            governor.observe(290, Activity::Unknown, delay),
            ActivityChange::None
        );
        assert_eq!(
            governor.observe(300, Activity::Quiet, delay),
            ActivityChange::None
        );
        assert_eq!(
            governor.observe(499, Activity::Quiet, delay),
            ActivityChange::None
        );
        assert_eq!(
            governor.observe(500, Activity::Quiet, delay),
            ActivityChange::WentIdle(200)
        );
        assert_eq!(
            governor.target(&Points, Ceilings::default(), None),
            Ok(Target::Restore)
        );
        assert_eq!(
            governor.observe(510, Activity::Busy, delay),
            ActivityChange::Woke(10)
        );
        assert_eq!(
            governor.target(&Points, Ceilings::default(), None),
            Ok(Target::Apply(1_800_000))
        );
    }

    #[test]
    fn tightest_ceiling_applies_even_during_idle() {
        let mut governor = Governor::NEW;
        let mut limits = Ceilings {
            application_khz: Some(1_800_000),
            thermal_khz: Some(1_200_000),
            power_khz: Some(900_000),
        };
        assert_eq!(
            governor.target(&Points, limits, None),
            Ok(Target::Apply(900_000))
        );
        governor.observe(0, Activity::Quiet, Some(0));
        assert_eq!(
            governor.target(&Points, limits, Some(800_000)),
            Ok(Target::Restore)
        );
        assert_eq!(
            governor.target(&Points, limits, Some(1_000_000)),
            Ok(Target::Apply(900_000))
        );
        assert_eq!(
            governor.target(&Points, limits, None),
            Ok(Target::Apply(900_000))
        );

        limits.power_khz = Some(800_000);
        assert_eq!(
            governor.target(&Points, limits, None),
            Err(NvStatus::NOT_SUPPORTED)
        );
        limits.power_khz = None;
        assert_eq!(
            governor.target(&Points, limits, None),
            Ok(Target::Apply(1_200_000))
        );

        assert_eq!(
            governor.observe(1, Activity::Unknown, Some(0)),
            ActivityChange::Woke(1)
        );
        assert_eq!(
            governor.observe(2, Activity::Quiet, None),
            ActivityChange::None
        );
        assert_eq!(
            governor.observe(3, Activity::Quiet, None),
            ActivityChange::None
        );
    }
}
