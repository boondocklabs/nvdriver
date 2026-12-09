//! GP100 firmware telemetry using the policy-free step 9 of the stock replay.
use super::{
    bind_pmu_instance, flush, get_word, reset_pmu, start_falcon, write_bytes, Io, Layout,
    RegisterAccess, CODE_VA, PAGE, PMU,
};
use crate::gpu::{
    firmware_pack::Pack,
    firmware_unpack::{self, Limits, Workspace},
    gp100_guard::{self, Window},
    gp100_operating_point as clocks, gp100_pmgr as power, gp100_replay as replay, gp100_rtos,
    gp107_acr::{AcrFirmware, StockLoad},
    gp107_pmu_init::{SURFACE_BYTES, SURFACE_VA},
    pmu_fbq::{self, Transport},
    pmu_irq_service as irq, pmu_level, pmu_reply,
    registers::RegisterIo,
    wpr_blob::{self, Composed, Gp100Inputs},
};
use nv_rs_abi::NvStatus;
use pmu_fbq::Io as _;

pub struct Firmware<'a> {
    pub pack: &'a [u8],
    pub replay: &'a [u8],
}

const RECORDS: [(u32, usize); 6] = [
    (0x114fb60, 0x3000),
    (0x114fb78, 0x24),
    (0x114fc50, 0x10),
    (0x114fc68, 0x10),
    (0x114fc80, 4),
    (0x114fc98, 4),
];
const RECORD_BYTES: usize = 0x304c;
const IO_ERROR: NvStatus = NvStatus(0xffff);

pub(super) fn extra_work(fw: &Firmware<'_>) -> Option<usize> {
    replay::Image::parse(fw.replay).ok()?;
    wpr_blob::gp100_scratch_bytes(&Pack::parse(fw.pack).ok()?).ok()
}

pub(super) fn compose(
    io: &mut impl Io,
    l: &Layout,
    fw: &Firmware<'_>,
    boot: &[u8],
    debug: bool,
    records: &mut [u8; RECORD_BYTES],
    work: &mut [u8],
    scratch: &mut [u8],
) -> Result<u32, i32> {
    let pack = Pack::parse(fw.pack).map_err(|_| -22)?;
    let mut workspace = Workspace::new();
    let mut remainder = records.as_mut_slice();
    for (key, size) in RECORDS {
        let rec = pack
            .descriptor(key)
            .filter(|rec| rec.header.decoded_size as usize == size)
            .ok_or(-22)?;
        let (target, tail) = remainder.split_at_mut(size);
        firmware_unpack::unpack(
            rec.header,
            rec.stored,
            target,
            &mut workspace,
            Limits {
                max_output: size,
                max_blocks: 2048,
                max_symbols: 1_000_000,
            },
        )
        .map_err(|_| -22)?;
        remainder = tail;
    }
    let mut composed = Composed::EMPTY;
    let mut loader = None;
    wpr_blob::compose_gp100_into(
        &pack,
        &Gp100Inputs {
            region_base: l.wpr,
            pmu_debug_word: u32::from(debug) << 20,
            pmu_hwcfg: io.read_reg(PMU + 0x108)?,
            lazy_graphics: true,
        },
        &mut workspace,
        scratch,
        work,
        &mut composed,
        &mut loader,
    )
    .map_err(|_| -22)?;
    let bootvec = loader.ok_or(-22)?.bootloader_imem_offset;
    if composed.count != 3
        || composed.total_bytes as u64 > l.region
        || gp100_rtos::pmu_boot_vector(work) != Some(bootvec)
    {
        return Err(-22);
    }
    write_bytes(io, l.wpr, work)?;
    write_bytes(io, l.wpr - l.region, work)?;
    let acr = acr(records, boot)?;
    if !gp100_rtos::descriptor_clear_of_signature(acr.signature_offset(), acr.dmem()) {
        return Err(-22);
    }
    let image = work.get_mut(..acr.image_size()).ok_or(-22)?;
    acr.prepare_load(l.wpr - l.region, l.wpr, l.region as u32, debug, image)
        .map_err(|_| -22)?;
    write_bytes(io, l.code, image)?;
    let table = &mut work[..8 * PAGE as usize];
    for word in table.iter_mut() {
        *word = 0;
    }
    gp100_rtos::instance_tables(
        l.acr_instance,
        &[
            (CODE_VA, l.code, 0x10000),
            (SURFACE_VA, l.surface, u64::from(SURFACE_BYTES)),
        ],
        table,
    )
    .map_err(|_| -22)?;
    write_bytes(io, l.acr_instance, table)?;
    let address = l.surface + 0x10600;
    io.write_vram(address, l.surface as u32)?;
    io.write_vram(address + 4, (l.surface >> 32) as u32)?;
    Ok(bootvec)
}

pub(super) fn acr<'a>(r: &'a [u8; RECORD_BYTES], boot: &'a [u8]) -> Result<AcrFirmware<'a>, i32> {
    AcrFirmware::parse_stock_load(
        &StockLoad {
            image: &r[..0x3000],
            layout: &r[0x3000..0x3024],
            production: &r[0x3024..0x3034],
            debug: &r[0x3034..0x3044],
            patch_location: &r[0x3044..0x3048],
            patch_index: &r[0x3048..0x304c],
        },
        boot,
    )
    .map_err(|_| -22)
}

pub(super) const RECORD_STORAGE: usize = RECORD_BYTES;

struct Registers<'a, I>(&'a mut I);
impl<I: Io> RegisterIo for Registers<'_, I> {
    fn read32(&mut self, offset: u32) -> Result<u32, NvStatus> {
        self.0.read_reg(offset).map_err(|_| IO_ERROR)
    }
    fn write32(&mut self, offset: u32, value: u32) -> Result<(), NvStatus> {
        self.0.write_reg(offset, value).map_err(|_| IO_ERROR)
    }
}

fn check_rails(io: &mut impl Io, window: &Window) -> Result<(), i32> {
    let mut now = [0; gp100_guard::MAX_WATCHED];
    let watched = window.watched();
    for (register, value) in watched.iter().zip(&mut now) {
        *value = io.read_reg(register.register)?;
    }
    if let Some(breach) = window.check(&now[..watched.len()]) {
        io.note(0x73fe, breach.code);
        return Err(-5);
    }
    Ok(())
}

pub(super) struct Guarded<'a, I> {
    io: &'a mut I,
    window: Option<&'a Window>,
    last_check: Option<u64>,
}

impl<I: Io> Guarded<'_, I> {
    fn check(&mut self) -> Result<(), i32> {
        if let Some(window) = self.window {
            let now = self.io.monotonic_ns();
            if !self
                .last_check
                .is_some_and(|last| now.wrapping_sub(last) < 1_000_000)
            {
                check_rails(self.io, window)?;
                self.last_check = Some(now);
            }
        }
        Ok(())
    }
}
impl<I: Io> RegisterAccess for Guarded<'_, I> {
    type Error = i32;
    fn read_reg(&mut self, offset: u32) -> Result<u32, i32> {
        self.check()?;
        self.io.read_reg(offset)
    }
    fn write_reg(&mut self, offset: u32, value: u32) -> Result<(), i32> {
        self.check()?;
        self.io.write_reg(offset, value)
    }
}
impl<I: Io> Io for Guarded<'_, I> {
    fn read_vram(&mut self, offset: u64) -> Result<u32, i32> {
        self.check()?;
        self.io.read_vram(offset)
    }
    fn write_vram(&mut self, offset: u64, value: u32) -> Result<(), i32> {
        self.check()?;
        self.io.write_vram(offset, value)
    }
    fn monotonic_ns(&self) -> u64 {
        self.io.monotonic_ns()
    }
    fn delay_us(&mut self, us: u32) {
        self.io.delay_us(us);
    }
    fn note(&mut self, step: u32, value: u32) {
        self.io.note(step, value);
    }
}
pub(super) fn guard<'a, I: Io>(io: &'a mut I, session: Option<&'a Session>) -> Guarded<'a, I> {
    Guarded {
        io,
        window: session.map(|session| &session.window),
        last_check: None,
    }
}

pub(super) struct Session {
    window: Window,
    transport: Transport,
}

impl Session {
    pub(super) fn arm(io: &mut impl Io) -> Result<Self, i32> {
        let mut pwm = gp100_rtos::Pwm([0; 4]);
        for (register, value) in gp100_rtos::PWM.into_iter().zip(&mut pwm.0) {
            *value = io.read_reg(register)?;
        }
        let mut vid = [0; 7];
        for (register, value) in gp100_guard::VID_LINES.into_iter().zip(&mut vid) {
            *value = io.read_reg(register)?;
        }
        let code = gp100_guard::vid_code(&vid).ok_or(-5)?;
        // The policy-free reference run used a duty cap of 64 on this board.
        // The window below tightens further to the observed boot duty.
        let cap = gp100_guard::pwm_cap(64, 0);
        io.note(0x7310, pwm.duty1());
        io.note(0x7311, code);
        let mut window = Window::default();
        let floor = gp100_guard::vid_floor(0, code);
        window.rails(&pwm, cap, &vid, floor).map_err(|_| -5)?;
        let (cap, floor) = replay::tight_limits(pwm.duty1(), cap, code, floor);
        window.set_pwm_cap(cap);
        window.set_vid_floor(floor);
        for (register, value) in gp100_rtos::noop_writes(&pwm, cap).ok_or(-5)? {
            io.write_reg(register, value)?;
        }
        Ok(Self {
            window,
            transport: Transport::for_gp107(),
        })
    }

    pub(super) fn start(&mut self, io: &mut impl Io, l: &Layout, bootvec: u32) -> Result<(), i32> {
        if io.read_reg(PMU + 0x240)? & 3 != 1 || io.read_reg(PMU + 0x100)? & 0x10 == 0 {
            return Err(-5);
        }
        if io.read_reg(PMU + 0x480)? & 0x4fff_ffff != (1 << 30) | (l.acr_instance >> 12) as u32 {
            bind_pmu_instance(io, l.acr_instance)?;
        }
        for (index, value) in [4, 0, 4, 5, 6].into_iter().enumerate() {
            let register = PMU + 0xe00 + 4 * index as u32;
            if io.read_reg(register)? != value {
                io.write_reg(register, value)?;
            }
        }
        let rate = pmu_level::clock_domain_13_khz(&mut Registers(io), false, false)
            .map_err(|_| -5)?
            .map_err(|_| -5)?;
        if rate == 0 {
            return Err(-5);
        }
        let offset = gp100_rtos::argument_offset(io.read_reg(PMU + 0x108)?);
        let args = gp100_rtos::arguments(rate, SURFACE_VA, SURFACE_BYTES, io.read_reg(0x21c04)?);
        let protected = offset + args.len() as u32 > io.read_reg(PMU + 0x268)? << 8;
        io.write_reg(
            PMU + 0x1c0,
            (offset & 0xffff) | (1 << 24) | (u32::from(protected) << 28),
        )?;
        for word in args.as_chunks::<4>().0 {
            io.write_reg(PMU + 0x1c4, u32::from_le_bytes(*word))?;
            if protected {
                io.read_reg(PMU + 0x1c0)?;
            }
        }
        io.write_reg(PMU + 0x1c0, (offset & 0xffff) | (1 << 25))?;
        for _ in args.as_chunks::<4>().0 {
            io.read_reg(PMU + 0x1c4)?;
        }
        io.write_reg(PMU + 0x104, bootvec)?;
        start_falcon(io, PMU)?;
        let mut port = Port {
            io,
            surface: l.surface,
            window: &self.window,
        };
        let started = port.io.monotonic_ns();
        let mut framing = None;
        let mut slot = [0; pmu_fbq::INIT_MESSAGE_BYTES];
        loop {
            port.check()?;
            if framing.is_none() {
                let head = port.read32(pmu_fbq::MSGQ_HEAD).map_err(|_| -5)?;
                let tail = port.read32(pmu_fbq::MSGQ_TAIL).map_err(|_| -5)?;
                port.surface_read(pmu_fbq::MSGQ_OFFSET, &mut slot)
                    .map_err(|_| -5)?;
                if head != tail || slot[..4] != [0; 4] {
                    framing = Some(gp100_rtos::classify(head, tail, &slot));
                }
            }
            if port.io.monotonic_ns().wrapping_sub(started) >= 2_000_000_000 {
                break;
            }
            port.io.delay_us(1000);
        }
        let framing = framing.unwrap_or(gp100_rtos::Framing::None);
        port.io.note(0x7314, framing.code());
        if !matches!(framing, gp100_rtos::Framing::Fbq(message) if message.status == 0) {
            return Err(-5);
        }
        if port.read32(irq::IRQSTAT).map_err(|_| -5)? & irq::BIT_MESSAGE != 0 {
            port.write32(PMU + 4, irq::BIT_MESSAGE).map_err(|_| -5)?;
        }
        status(self.transport.receive_init(&mut port))?;
        status(self.transport.register_region(&mut port, (1, 0)))?;
        for falcon in [pmu_fbq::FALCON_FECS, pmu_fbq::FALCON_GPCCS] {
            status(
                self.transport
                    .execute(&mut port, &mut pmu_fbq::bootstrap_request(falcon, true)),
            )?;
        }
        port.check()
    }

    pub(super) fn stop(&mut self, io: &mut impl Io) -> Result<(), i32> {
        self.transport.shut_down();
        reset_pmu(io)?;
        let restored = gp100_guard::restore(&mut Registers(io), &self.window);
        if !restored.back() {
            io.note(
                0x73fd,
                restored.failed | restored.verify | restored.pins_after,
            );
            return Err(-5);
        }
        Ok(())
    }

    pub(super) fn sample(
        &mut self,
        io: &mut impl Io,
        l: &Layout,
        firmware: &Firmware<'_>,
    ) -> Result<(), i32> {
        let image = replay::Image::parse(firmware.replay).map_err(|_| -22)?;
        let steps = replay::steps(9).unwrap();
        let options = power::options(power::PARAM_ON | power::PARAM_NO_POLICIES)
            .unwrap()
            .unwrap();
        let mut port = Port {
            io,
            surface: l.surface,
            window: &self.window,
        };
        let mut request = [0; replay::MAX_REQUEST];
        let mut mask = None;
        for r in replay::plan() {
            if !(steps.sends(r) || r.pmgr && options.sends(r.stock)) {
                continue;
            }
            if let Some(member) = replay::member_of(r, &image).map_err(|_| -22)? {
                port.member(&member)?;
            }
            let bytes = replay::build_request(r, &image, mask, &mut request).map_err(|_| -22)?;
            if r.stock == 40 {
                mask = Some(get_word(&bytes[replay::HEADER_BYTES..]));
            }
            let queue = if r.high {
                pmu_fbq::Queue::High
            } else {
                pmu_fbq::Queue::Low
            };
            let result = if r.flags & 3 == 2 {
                self.transport
                    .execute_short_reply(&mut port, queue, bytes, r.scratch.into())
            } else {
                self.transport
                    .execute_with_scratch(&mut port, queue, bytes, r.scratch.into())
            };
            let actual = result.map_or_else(|s| 0x10000 | s.0, |s| s.0);
            port.io.note(0x7200 + u32::from(r.stock), actual);
            port.check()?;
            if actual != pmu_reply::firmware_status(r.expect).0 {
                return Err(-5);
            }
        }
        power_request(&mut self.transport, &mut port, &power::LOAD, &mut request)?;
        let sampled = (|| {
            port.dwell(power::LOAD_SETTLE_MS)?;
            let mut samples = 0;
            for _ in 0..clocks::SAMPLE_TRIES {
                let domain = clocks::DOMAINS[0];
                let bytes = clocks::sample_request(domain, &mut request).ok_or(-22)?;
                status(self.transport.execute(&mut port, &mut request[..bytes]))?;
                let khz = clocks::sample_khz(&request[..bytes], domain);
                if khz != 0 {
                    let member = replay::member_of(&power::STATUS, &image)
                        .map_err(|_| -22)?
                        .ok_or(-22)?;
                    port.member(&member)?;
                    power_request(&mut self.transport, &mut port, &power::STATUS, &mut request)?;
                    let base = l.surface + u64::from(member.offset);
                    let mask = port.io.read_vram(base + u64::from(power::STATUS_MASK_AT))?;
                    let channel = base + u64::from(power::CHANNEL_AT);
                    let first = port.io.read_vram(channel)?;
                    let mw = port
                        .io
                        .read_vram(channel + u64::from(power::CHANNEL_POWER_AT))?;
                    let mw = power::board_mw(mask, first, mw).ok_or(-5)?;
                    port.io.note(0x7301, khz / 2);
                    port.io.note(0x7302, mw);
                    samples += 1;
                    if samples == 3 {
                        return Ok(());
                    }
                    port.dwell(1000)?;
                } else {
                    port.dwell(clocks::SAMPLE_GAP_MS)?;
                }
            }
            Err(-110)
        })();
        let unloaded = power_request(&mut self.transport, &mut port, &power::UNLOAD, &mut request);
        sampled.and(unloaded)
    }
}

fn power_request(
    transport: &mut Transport,
    port: &mut Port<'_, impl Io>,
    r: &replay::Request,
    buffer: &mut [u8; replay::MAX_REQUEST],
) -> Result<(), i32> {
    let result = transport.execute_with_scratch(
        port,
        pmu_fbq::Queue::Low,
        power::build(r, buffer),
        r.scratch.into(),
    );
    port.io.note(
        0x7200 + u32::from(r.stock),
        result.map_or_else(|s| 0x10000 | s.0, |s| s.0),
    );
    status(result)?;
    port.check()
}

fn status(value: Result<NvStatus, NvStatus>) -> Result<(), i32> {
    match value {
        Ok(NvStatus::OK) => Ok(()),
        Ok(pmu_fbq::TIMEOUT) => Err(-110),
        _ => Err(-5),
    }
}

struct Port<'a, I> {
    io: &'a mut I,
    surface: u64,
    window: &'a Window,
}
impl<I: Io> Port<'_, I> {
    fn check(&mut self) -> Result<(), i32> {
        check_rails(self.io, self.window)?;
        let cpu = self.io.read_reg(PMU + 0x100)?;
        if cpu & 0x10 != 0 {
            self.io.note(0x73ff, cpu);
            return Err(-5);
        }
        Ok(())
    }
    fn dwell(&mut self, ms: u32) -> Result<(), i32> {
        let start = self.io.monotonic_ns();
        while self.io.monotonic_ns().wrapping_sub(start) < u64::from(ms) * 1_000_000 {
            self.check()?;
            self.io.delay_us(1000);
        }
        self.check()
    }
    fn address(&self, offset: u32, len: usize) -> Result<u64, NvStatus> {
        if offset % 4 != 0
            || len % 4 != 0
            || u64::from(offset) + len as u64 > u64::from(SURFACE_BYTES)
        {
            return Err(NvStatus::INVALID_ARGUMENT);
        }
        Ok(self.surface + u64::from(offset))
    }
    fn member(&mut self, member: &replay::Member<'_>) -> Result<(), i32> {
        let base = self
            .address(member.offset, member.size as usize)
            .map_err(|_| -22)?;
        for offset in (0..member.size as usize).step_by(4) {
            self.io
                .write_vram(base + offset as u64, member.word(offset))?;
            if offset % 4096 == 0 {
                self.check()?;
            }
        }
        self.check()
    }
}

impl<I: Io> pmu_fbq::Io for Port<'_, I> {
    type Timeout = u64;
    fn read32(&mut self, offset: u32) -> Result<u32, NvStatus> {
        self.io.read_reg(offset).map_err(|_| IO_ERROR)
    }
    fn write32(&mut self, offset: u32, value: u32) -> Result<(), NvStatus> {
        self.io.write_reg(offset, value).map_err(|_| IO_ERROR)
    }
    fn surface_read(&mut self, offset: u32, out: &mut [u8]) -> Result<(), NvStatus> {
        let address = self.address(offset, out.len())?;
        for (index, word) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            *word = self
                .io
                .read_vram(address + 4 * index as u64)
                .map_err(|_| IO_ERROR)?
                .to_le_bytes();
        }
        Ok(())
    }
    fn surface_write(&mut self, offset: u32, bytes: &[u8]) -> Result<(), NvStatus> {
        let address = self.address(offset, bytes.len())?;
        write_bytes(self.io, address, bytes).map_err(|_| IO_ERROR)
    }
    fn bus_flush(&mut self) -> Result<(), NvStatus> {
        core::sync::atomic::fence(core::sync::atomic::Ordering::SeqCst);
        self.io.read_vram(self.surface).map_err(|_| IO_ERROR)?;
        flush(self.io).map_err(|_| IO_ERROR)
    }
    fn timeout_start(&mut self) -> Result<u64, NvStatus> {
        Ok(self.io.monotonic_ns())
    }
    fn timeout_check(&mut self, start: &mut u64, _: u32) -> Result<NvStatus, NvStatus> {
        self.check().map_err(|_| IO_ERROR)?;
        self.io.delay_us(10);
        Ok(
            if self.io.monotonic_ns().wrapping_sub(*start) >= 2_000_000_000 {
                pmu_fbq::TIMEOUT
            } else {
                NvStatus::OK
            },
        )
    }
    fn interrupt_pass(&mut self) -> Result<bool, NvStatus> {
        Ok(self.read32(irq::IRQSTAT)?
            & (irq::BIT_MESSAGE | irq::BIT_HALT | irq::BIT_EXTERNAL_ERROR)
            != 0)
    }
    fn init_done(&mut self) -> Result<(), NvStatus> {
        Ok(())
    }
    fn gpu_section(&mut self, _: bool) -> Result<(), NvStatus> {
        Ok(())
    }
    fn falcon_lookup(&mut self, _: u32) -> Result<Option<bool>, NvStatus> {
        Err(NvStatus::NOT_SUPPORTED)
    }
    fn event_time(&mut self) -> Result<u32, NvStatus> {
        Ok(self.io.monotonic_ns() as u32)
    }
    fn event(
        &mut self,
        _: Option<&'static crate::gpu::pmu_events::Handler>,
        _: &[u8; pmu_fbq::MESSAGE_ELEMENT as usize],
    ) -> Result<NvStatus, NvStatus> {
        Ok(NvStatus::OK)
    }
}
