//! GP100 board power through NVIDIA's PMU firmware (module parameter `gp100_pmgr`, report 37):
//! the kernel side of `nv_rs_core::gpu::gp100_pmgr`. Child module of `gm200::rtos`
//! (gp100_pmu.rs).
//!
//! With `gp100_pmgr=1` and the card's built-in clock plan (mode 4, step 15, `gp100_pmu_perf`):
//! the five PMGR SETs at their stock place in the plan (`replay_with`), PMGR_LOAD once the card
//! check passed and rung 0 arrived (`plan_climb`), then while the plan holds a status GET of
//! class 0x28 from the park loop's once-a-second wake (`Gp100Hold::power`), and the unload after
//! the last point (`release`). The first answer that is not status 0, or none at all, ends PMGR
//! for the module's life (one kernel line); the plan goes on.

use core::{
    ffi::c_void,
    sync::atomic::{AtomicBool, Ordering},
};

use nv_rs_core::gpu::{
    gp100_pmgr::{self as pg, Pmgr},
    gp100_replay::{self, Image, Member, Request, Source},
    pmu_fbq,
};

use super::super::super::{nv_rs_rom_buffer_alloc, nv_rs_rom_buffer_free, Aperture};
use super::{note, Posting, Rtos, Summary};

unsafe extern "C" {
    fn nv_rs_gp100_pmgr() -> u32;
    fn nv_rs_gp100_pmgr_log(pci: *mut c_void, kind: u32, a: u32, b: u32, c: u32);
}

/// Log kinds (`nv_rs_gp100_pmgr_log`).
mod log {
    /// Not started: why (1 parameter not 0 or 1, 2 stopped earlier in this module's life, 3 not
    /// the plan's settings, 4 no plan for this card), the parameter, `gp100_pmu_step`.
    pub(super) const OFF: u32 = 1;
    /// The five SETs answered 0.
    pub(super) const SETS: u32 = 2;
    /// PMGR_LOAD answered 0.
    pub(super) const LOADED: u32 = 3;
    /// The first reading: mW, the mask word, channel 0's first word.
    pub(super) const FIRST: u32 = 4;
    /// Stopped: stock index, function, status (0x1_0000 | status: the transport refused or
    /// failed; 0x2_0000: the transport stopped; 0x3_0000 | code: not built from the image).
    pub(super) const STOP: u32 = 5;
    /// The unload answered 0.
    pub(super) const UNLOADED: u32 = 6;
    /// The first reading outside the window: mW, the mask word, channel 0's first word.
    pub(super) const WINDOW: u32 = 7;
}

/// `Rtos::pmgr_noted` bits.
const NOTED_FIRST: u8 = 1;
const NOTED_WINDOW: u8 = 2;

/// Set by the first stop; read at every start (the module's life).
static STOPPED: AtomicBool = AtomicBool::new(false);

fn log(pci: *mut c_void, kind: u32, a: u32, b: u32, c: u32) {
    unsafe { nv_rs_gp100_pmgr_log(pci, kind, a, b, c) };
}

/// The state a bring-up starts in: `gp100_pmgr=1` with the plan's settings (mode 4, step 15
/// without `STEP_PMGR`) and the card's built-in plan (`has_plan`: the ladder board at an address
/// with a plan), and no stop earlier in this module's life.
pub(super) fn start(pci: *mut c_void, mode: u32, step: u32, has_plan: bool) -> Pmgr {
    let parameter = unsafe { nv_rs_gp100_pmgr() };
    if parameter == 0 {
        return Pmgr::Off;
    }
    let point = gp100_replay::steps(step).map(|steps| steps.point);
    let plan_settings = mode == 4
        && point == Some(gp100_replay::LADDER_POINT)
        && step & gp100_replay::STEP_PMGR == 0;
    let why = if parameter != pg::PARAM_ON {
        1
    } else if STOPPED.load(Ordering::Acquire) {
        2
    } else if !plan_settings {
        3
    } else if !has_plan {
        4
    } else {
        0
    };
    if why != 0 {
        log(pci, log::OFF, why, parameter, step);
        return Pmgr::Off;
    }
    Pmgr::start(true)
}

impl Rtos {
    /// One PMGR request on the low-priority queue; its answer moves `pmgr` on
    /// (`Pmgr::answered`). True when answered 0. A stop is noted, logged and kept for the
    /// module's life.
    fn pmgr_query(
        &mut self,
        aperture: &mut Aperture<'_>,
        transport: &mut pmu_fbq::Transport,
        request: &Request,
        bytes: &mut [u8],
    ) -> Result<bool, i32> {
        let mut summary = Summary::default();
        let plain = Posting {
            queue: pmu_fbq::Queue::Low,
            short: false,
            expect: 0,
        };
        let scratch = usize::from(request.scratch);
        let status = self.query_on(aperture, transport, bytes, scratch, &mut summary, plain)?;
        let status = if status == 0 && summary.stopped { 0x2_0000 } else { status };
        note(self.pci, note::PMGR, u32::from(request.stock) << 24 | status & 0xff_ffff);
        self.pmgr_answered(request, status);
        Ok(status == 0)
    }

    fn pmgr_answered(&mut self, request: &Request, status: u32) {
        self.pmgr = self.pmgr.answered(request.stock, status);
        if self.pmgr == Pmgr::Stopped {
            STOPPED.store(true, Ordering::Release);
            self.pmgr_last_mw = None;
            let (stock, function) = (u32::from(request.stock), u32::from(request.function));
            log(self.pci, log::STOP, stock, function, status);
        }
    }

    /// A PMGR SET of the plan (`Pmgr::wants`), member and request from the image. Before the
    /// first, the status GET's header is taken from SET #8's record.
    pub(super) fn pmgr_set(
        &mut self,
        aperture: &mut Aperture<'_>,
        transport: &mut pmu_fbq::Transport,
        request: &Request,
        image: &Image<'_>,
        buffer: &mut [u8; gp100_replay::MAX_REQUEST],
    ) -> Result<(), i32> {
        if request.stock == pg::FIRST_SET {
            if let Err(code) = self.pmgr_status_head(image) {
                self.pmgr_answered(request, 0x3_0000 | code);
                return Ok(());
            }
        }
        let member = match gp100_replay::member_of(request, image) {
            Ok(Some(member)) => member,
            other => {
                let code = other.err().map_or(0, |error| error.code());
                self.pmgr_answered(request, 0x3_0000 | code);
                return Ok(());
            }
        };
        self.write_member(aperture, &member)?;
        note(self.pci, note::REPLAY_MEMBER_CRC, member.offset);
        note(self.pci, note::REPLAY_MEMBER_CRC, member.crc32());
        let built = match gp100_replay::build_request(request, image, None, buffer) {
            Ok(built) => built,
            Err(error) => {
                self.pmgr_answered(request, 0x3_0000 | error.code());
                return Ok(());
            }
        };
        if self.pmgr_query(aperture, transport, request, built)? && self.pmgr == Pmgr::Set {
            log(self.pci, log::SETS, 0, 0, 0);
        }
        Ok(())
    }

    /// The status GET's region header: the E32 group header of SET #8 (`gp100_pmgr::STATUS`).
    fn pmgr_status_head(&mut self, image: &Image<'_>) -> Result<(), u32> {
        let member = gp100_replay::member_of(&pg::STATUS, image).map_err(|error| error.code())?;
        let head = member.map(|member| member.head).unwrap_or(&[]);
        if head.len() != pg::STATUS_HEAD_BYTES {
            return Err(0xff);
        }
        for (byte, &value) in self.pmgr_head.iter_mut().zip(head) {
            *byte = core::hint::black_box(value);
        }
        Ok(())
    }

    /// PMGR_LOAD, when every SET was answered 0 (stock's #137, after its first point).
    pub(super) fn pmgr_load(
        &mut self,
        aperture: &mut Aperture<'_>,
        transport: &mut pmu_fbq::Transport,
        buffer: &mut [u8; gp100_replay::MAX_REQUEST],
    ) -> Result<(), i32> {
        if !self.pmgr.wants(pg::LOAD.stock) {
            return Ok(());
        }
        let request = pg::build(&pg::LOAD, buffer);
        if self.pmgr_query(aperture, transport, &pg::LOAD, request)? {
            log(self.pci, log::LOADED, 0, 0, 0);
        }
        Ok(())
    }

    /// The PMGR unload after the last point (stock's #168), when PMGR_LOAD was answered.
    pub(super) fn pmgr_unload(
        &mut self,
        aperture: &mut Aperture<'_>,
        transport: &mut pmu_fbq::Transport,
        buffer: &mut [u8; gp100_replay::MAX_REQUEST],
    ) -> Result<(), i32> {
        self.pmgr_last_mw = None;
        if !self.pmgr.loaded() || !transport.is_ready() || transport.has_failed() {
            return Ok(());
        }
        let request = pg::build(&pg::UNLOAD, buffer);
        if self.pmgr_query(aperture, transport, &pg::UNLOAD, request)? {
            log(self.pci, log::UNLOADED, 0, 0, 0);
        }
        Ok(())
    }

    /// Board power (mW) from a status GET, while the plan holds with PMGR loaded (None
    /// otherwise, or for a reading outside 0..=300 W). A limit move in its watch keeps the
    /// last reading and sends nothing. Called from `Gp100Hold::power` under the register lock
    /// and the PRAMIN window.
    pub(crate) fn pmgr_power(&mut self, aperture: &mut Aperture<'_>) -> Option<u32> {
        if !self.holding || !self.pmgr.loaded() || self.transport.is_null() || self.tripped() {
            return None;
        }
        if self.watching() {
            return self.pmgr_last_mw;
        }
        let transport = unsafe { &mut *self.transport };
        if !transport.is_ready() || transport.has_failed() {
            return None;
        }
        let raw = unsafe { nv_rs_rom_buffer_alloc(gp100_replay::MAX_REQUEST) }.cast::<u8>();
        if raw.is_null() {
            return None;
        }
        let buffer = unsafe { &mut *raw.cast::<[u8; gp100_replay::MAX_REQUEST]>() };
        let read = self.pmgr_read(aperture, transport, buffer);
        unsafe { nv_rs_rom_buffer_free(raw.cast()) };
        self.pmgr_last_mw = read.ok().flatten();
        self.pmgr_last_mw
    }

    fn pmgr_read(
        &mut self,
        aperture: &mut Aperture<'_>,
        transport: &mut pmu_fbq::Transport,
        buffer: &mut [u8; gp100_replay::MAX_REQUEST],
    ) -> Result<Option<u32>, i32> {
        let Source::Get { offset, size, .. } = pg::STATUS.source else {
            return Ok(None);
        };
        let head = self.pmgr_head;
        let member = Member {
            offset,
            size,
            head: &head,
        };
        self.write_member(aperture, &member)?;
        let request = pg::build(&pg::STATUS, buffer);
        if !self.pmgr_query(aperture, transport, &pg::STATUS, request)? {
            return Ok(None);
        }
        let base = self.surface + u64::from(offset);
        let mask = aperture.read(base + u64::from(pg::STATUS_MASK_AT))?;
        let channel = base + u64::from(pg::CHANNEL_AT);
        let first = aperture.read(channel)?;
        let power = aperture.read(channel + u64::from(pg::CHANNEL_POWER_AT))?;
        let reading = pg::board_mw(mask, first, power);
        let kind = match reading {
            Some(_) => (NOTED_FIRST, log::FIRST),
            None => (NOTED_WINDOW, log::WINDOW),
        };
        if self.pmgr_noted & kind.0 == 0 {
            self.pmgr_noted |= kind.0;
            note(self.pci, note::PMGR_READING, power);
            log(self.pci, kind.1, power, mask, first);
        }
        Ok(reading)
    }
}
