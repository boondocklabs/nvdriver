//! GP100 performance points from ROM clocks and the PMU's evaluated curves.
use super::{
    gp100_clock_tables::{
        fll_reference, ClockDomains, ProgramRows, MASTER_RATIO, MASTER_TABLE, SOURCE_FLL,
    },
    gp100_operating_point::{Point, Rail, STEP_UV},
    gp100_perf_tables::{BaseClocks, Pstates},
    gp100_replay::{Image, Record},
    gp100_vbios_tables::Gp100Rom,
    gp100_voltage::VoltageTables,
};

const DOMAINS: [usize; 4] = [0, 1, 2, 4];
const PLL: usize = 8;
const MEMORY: usize = 5;
const FLL_NDIVS_PER_REF: u32 = 16;
const VF_FIRST: u32 = 0x11c;
const VF_STRIDE: u32 = 0xa0;

#[derive(Clone, Copy)]
struct Span {
    first: u16,
    last: u16,
}

#[derive(Clone, Copy)]
struct Curve {
    spans: [Span; 2],
}

impl Curve {
    fn from_program(record: &Record<'_>, index: u8, equations: [u8; 2]) -> Option<Self> {
        let base = 0x30 + 0xb0 * usize::from(index);
        let span = |rail: usize| {
            let at = base + 0x0e + 6 * rail;
            if *record.data.get(at)? != equations[rail] {
                return None;
            }
            let first = u16::from_le_bytes(record.data.get(at + 2..at + 4)?.try_into().ok()?);
            let last = u16::from_le_bytes(record.data.get(at + 4..at + 6)?.try_into().ok()?);
            (first <= last && u32::from(last) < (0x50110 - VF_FIRST - 4) / VF_STRIDE)
                .then_some(Span { first, last })
        };
        Some(Self {
            spans: [span(0)?, span(1)?],
        })
    }

    fn voltage(
        &self,
        rail: usize,
        mhz: u32,
        read: &mut impl FnMut(u32) -> Option<u32>,
    ) -> Option<u32> {
        let span = self.spans[rail];
        let mut previous = (0, 0);
        for index in span.first..=span.last {
            let at = VF_FIRST + VF_STRIDE * u32::from(index);
            let (frequency, voltage) = (read(at)?, read(at + 4)?);
            if frequency < previous.0 || voltage < previous.1 || frequency == 0 || voltage == 0 {
                return None;
            }
            if frequency >= mhz {
                return Some(voltage);
            }
            previous = (frequency, voltage);
        }
        None
    }
}

#[derive(Clone, Copy)]
pub struct OperatingPoint {
    pub point: Point,
    /// Full PERF CLK_LOAD domain array in VBIOS clock-domain order.
    pub perf_khz: [u32; 10],
}

pub struct Ladder {
    min: [u32; 10],
    max: [u32; 10],
    rated: u32,
    reference: u32,
    ratios: [u32; 3],
    gpc: Curve,
    pll: [Curve; 3],
    pll_mhz: [u32; 3],
    memory_max: u32,
    vmin: [u32; 2],
    vmax: [u32; 2],
    pub pwm: super::gp100_voltage::VoltageDevice,
    pub vid: super::gp100_voltage::VoltageDevice,
}

impl Ladder {
    /// The curve indices are assigned during PMU setup. Verify their VFE
    /// references against the ROM before consuming live replies at those slots.
    #[inline(never)]
    pub fn new(rom: &[u8], image: &Image<'_>, evaluated: [u32; 6]) -> Option<Self> {
        let rom = Gp100Rom::new(rom).ok()?;
        let (min, max, rated, pll_mhz) = pstate(&rom)?;
        let (reference, ratios, gpc, pll, memory_max) =
            programs(&rom, &image.record(31)?, &min, max[0], pll_mhz)?;
        if memory_max > max[MEMORY] {
            return None;
        }
        let voltage = VoltageTables::from_rom(&rom).ok()?;
        let vid = *voltage.device_for_domain(0)?;
        let pwm = *voltage.device_for_domain(1)?;
        // The independent hardware watchdog uses these transfer functions.
        if vid.gpio_vid_uv(0) != Some(1_200_000)
            || vid.scale_uv != -(STEP_UV as i32)
            || pwm.pwm_uv(0, 1) != Some(300_000)
            || pwm.scale_uv != 1_000_000
        {
            return None;
        }
        let rails = image.record(18)?;
        let mut vmin = [0; 2];
        let mut vmax = [0; 2];
        for (rail, device) in [vid, pwm].into_iter().enumerate() {
            let at = 0x20 + 0x50 * rail;
            let rom_ids = voltage.rails()[rail].vfe_equations;
            for (field, id) in [(6, rom_ids[0]), (10, rom_ids[2]), (12, rom_ids[4])] {
                let bytes = rails.data.get(at + field..at + field + 2)?;
                if u16::from_le_bytes(bytes.try_into().ok()?) != u16::from(id) {
                    return None;
                }
            }
            let [rel, min, ov] = evaluated.as_chunks::<3>().0[rail];
            if min == 0 || !(min..=ov).contains(&rel) {
                return None;
            }
            vmin[rail] = min.max(device.min_uv).checked_next_multiple_of(STEP_UV)?;
            vmax[rail] = rel.min(device.max_uv);
            if vmin[rail] > vmax[rail] {
                return None;
            }
        }
        Some(Self {
            min,
            max,
            rated,
            reference,
            ratios,
            gpc,
            pll,
            pll_mhz,
            memory_max,
            vmin,
            vmax,
            pwm,
            vid,
        })
    }

    pub fn idle(&self) -> u32 {
        self.min[0]
    }
    pub fn rated(&self) -> u32 {
        self.rated
    }

    pub fn boost(&self) -> u32 {
        self.max[0]
    }

    pub fn maximum_uv(&self) -> [u32; 2] {
        self.vmax
    }

    /// A rung uses the smallest PMU voltage covering its clock independently
    /// on each rail, with the evaluated limit and the selected PLL point as
    /// floors. The initial idle point uses the initial PLL program.
    pub fn point(
        &self,
        mhz: u32,
        initial: bool,
        read: &mut impl FnMut(u32) -> Option<u32>,
    ) -> Option<OperatingPoint> {
        if !(self.idle()..=self.boost()).contains(&mhz) || initial && mhz != self.idle() {
            return None;
        }
        let pll = if initial {
            0
        } else if mhz == self.idle() {
            1
        } else {
            2
        };
        let mut clocks = self.min;
        clocks[0] = mhz;
        clocks[PLL] = self.pll_mhz[pll];
        if pll == 2 {
            clocks[MEMORY] = self.memory_max;
        }
        let ndiv = (mhz * FLL_NDIVS_PER_REF + self.reference / 2) / self.reference;
        for (domain, ratio) in [1, 2, 4].into_iter().zip(self.ratios) {
            let slave = ndiv * ratio / 100 * self.reference / FLL_NDIVS_PER_REF;
            clocks[domain] = self.min[domain].max(slave);
            if clocks[domain] > self.max[domain] {
                return None;
            }
        }
        let mut rails = [Rail::default(); 2];
        for (rail, target) in rails.iter_mut().enumerate() {
            let mut floor = self.vmin[rail].max(self.pll[pll].voltage(rail, clocks[PLL], read)?);
            // Stock's high request uses the nominal PLL floor. The 1080 MHz
            // program has the same voltage on the supported ROM, but check both.
            if pll == 2 {
                floor = floor.max(self.pll[1].voltage(rail, self.pll_mhz[1], read)?);
            }
            let target_uv = floor.max(self.gpc.voltage(rail, mhz, read)?);
            if target_uv > self.vmax[rail] || target_uv % STEP_UV != 0 || floor % STEP_UV != 0 {
                return None;
            }
            *target = Rail {
                target_uv,
                floor_uv: floor,
            };
        }
        Some(OperatingPoint {
            point: Point {
                rails,
                clocks: DOMAINS.map(|i| 1000 * clocks[i]),
            },
            perf_khz: clocks.map(|clock| 1000 * clock),
        })
    }
}

// Keep the independently parsed tables off each other's stack frames.
#[inline(never)]
fn pstate(rom: &Gp100Rom<'_>) -> Option<([u32; 10], [u32; 10], u32, [u32; 3])> {
    let pstates = Pstates::from_rom(rom).ok()?;
    let p0 = pstates.by_level(15)?;
    let min = p0.clocks.map(|c| u32::from(c.min_mhz));
    let max = p0.clocks.map(|c| u32::from(c.max_mhz));
    let base_clocks = BaseClocks::from_rom(rom, &pstates).ok()?;
    let row = base_clocks
        .rows()
        .nth(usize::from(*base_clocks.index_bytes().first()?))?;
    let base = u32::from_le_bytes(row.get(1..5)?.try_into().ok()?);
    let rated = base & 0x3fff;
    if row[0] != p0.level || rated != base >> 14 & 0x3fff || !(min[0]..=max[0]).contains(&rated) {
        return None;
    }

    Some((
        min,
        max,
        rated,
        [min[PLL], u32::from(p0.clocks[PLL].nominal_mhz), max[PLL]],
    ))
}

#[inline(never)]
fn programs(
    rom: &Gp100Rom<'_>,
    group: &Record<'_>,
    min: &[u32; 10],
    boost: u32,
    pll_mhz: [u32; 3],
) -> Option<(u32, [u32; 3], Curve, [Curve; 3], u32)> {
    let domains = ClockDomains::from_rom(rom).ok()?;
    let programs = ProgramRows::from_rom(rom, &domains).ok()?;
    let (reference, cutoff) = fll_reference(rom, 0).ok()?;
    let reference = u32::from(reference);
    if u32::from(cutoff) != min[0] {
        return None;
    }
    let to_curve = |index: u8| {
        let program = programs.get(index).ok()?;
        Curve::from_program(group, index, program.vf.map(|vf| vf.vfe_equation))
    };
    let (gpc_first, gpc_last) = domains.get(0)?.programs?;
    let gpc_program = programs.get(gpc_first).ok()?;
    if gpc_first != gpc_last
        || gpc_program.kind != MASTER_RATIO
        || gpc_program.source != SOURCE_FLL
        || boost > u32::from(gpc_program.max_mhz)
    {
        return None;
    }
    let mut ratios = [0; 3];
    for (ratio, domain) in ratios.iter_mut().zip([1, 2, 4]) {
        let slave = gpc_program.slaves.iter().find(|s| s.domain == domain)?;
        if !(1..=100).contains(&slave.param) {
            return None;
        }
        *ratio = u32::from(slave.param);
    }
    let pll_program = |mhz| {
        let (first, last) = domains.get(PLL as u8)?.programs?;
        (first..=last).find(|&index| {
            programs
                .get(index)
                .is_ok_and(|p| p.kind == MASTER_TABLE && u32::from(p.max_mhz) == mhz)
        })
    };
    let pll_indices = [
        pll_program(pll_mhz[0])?,
        pll_program(pll_mhz[1])?,
        pll_program(pll_mhz[2])?,
    ];
    let memory_max = u32::from(
        programs
            .get(pll_indices[2])
            .ok()?
            .slaves
            .iter()
            .find(|s| usize::from(s.domain) == MEMORY)?
            .param,
    );
    if memory_max < min[MEMORY] {
        return None;
    }

    Some((
        reference,
        ratios,
        to_curve(gpc_first)?,
        [
            to_curve(pll_indices[0])?,
            to_curve(pll_indices[1])?,
            to_curve(pll_indices[2])?,
        ],
        memory_max,
    ))
}
