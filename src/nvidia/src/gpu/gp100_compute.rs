//! Standalone GP100 diagnostic using the Pascal PMU ACR and signed GR context path.
//! The sequence is adapted from the Linux runtime's gm200_acr and gp107_firmware.

use super::{
    gm200_wpr,
    gp100_gr::{ContextInit, Topology, GOLDEN_BUFFER_BYTES},
    gp100_live_ladder::OperatingPoint,
    gp107_acr::AcrFirmware,
    gp107_wpr::GraphicsFirmware,
    gr_golden::inst_block_word_vidmem,
    legacy_hal::{fifo, MmioOp},
    pascal_gr_init::{self, GrProfile},
    registers::RegisterAccess,
};

mod copy;
mod telemetry;
pub use telemetry::Firmware as TelemetryFirmware;

const PMU: u32 = 0x10a000;
const PMC_ENABLE: u32 = 0x200;
const PMC_ENABLE_PMU: u32 = 1 << 13;
const WPR_INDEX: u32 = 0x100cd4;
const FECS: u32 = 0x409000;
const GPCCS: u32 = 0x41a000;
const PAGE: u64 = 4096;
const COHERENT_SYSTEM_PTE: u64 = (2 << 1) | (1 << 3);
const CODE_VA: u64 = 0x10000;

pub trait Io: RegisterAccess<Error = i32> {
    fn read_vram(&mut self, address: u64) -> Result<u32, i32>;
    fn write_vram(&mut self, address: u64, value: u32) -> Result<(), i32>;
    fn monotonic_ns(&self) -> u64;
    fn delay_us(&mut self, us: u32);
    fn note(&mut self, step: u32, value: u32);
}

fn masked_write(guard: &mut impl Io, register: u32, mask: u32, bits: u32) -> Result<(), i32> {
    let old = guard.read_reg(register)?;
    guard.write_reg(register, (old & !mask) | bits)
}

fn get_word(word: &[u8]) -> u32 {
    u32::from_le_bytes([word[0], word[1], word[2], word[3]])
}

fn reset_pmu(guard: &mut impl Io) -> Result<(), i32> {
    masked_write(guard, PMU + 0x048, 3, 0)?;
    guard.write_reg(PMU + 0x014, u32::MAX)?;
    masked_write(guard, PMC_ENABLE, PMC_ENABLE_PMU, 0)?;
    let _ = guard.read_reg(PMC_ENABLE)?;
    masked_write(guard, PMC_ENABLE, PMC_ENABLE_PMU, PMC_ENABLE_PMU)?;
    let _ = guard.read_reg(PMC_ENABLE)?;
    // gm200_flcn_reset_wait_mem_scrubbing: a no-op mask of MAILBOX0, then 10 ms for DMACTL[2:1].
    masked_write(guard, PMU + 0x040, 0, 0)?;
    let mut scrubbed = false;
    for _ in 0..1000 {
        if guard.read_reg(PMU + 0x10c)? & 6 == 0 {
            scrubbed = true;
            break;
        }
        guard.delay_us(10);
    }
    if !scrubbed {
        return Err(-110);
    }
    let boot0 = guard.read_reg(0)?;
    guard.write_reg(PMU + 0x084, boot0)
}

fn bind_state(guard: &mut impl Io) -> Result<u32, i32> {
    guard.write_reg(PMU + 0x200, 0x0000_030e)?;
    Ok((guard.read_reg(PMU + 0x20c)? >> 12) & 7)
}

fn wait_bind(guard: &mut impl Io, state: u32) -> Result<(), i32> {
    for _ in 0..1000 {
        if bind_state(guard)? == state {
            return Ok(());
        }
        guard.delay_us(10);
    }
    Err(-110)
}

fn bind_pmu_instance(guard: &mut impl Io, instance: u64) -> Result<(), i32> {
    masked_write(guard, PMU + 0x048, 1, 1)?;
    for (offset, value) in [(0xe00, 4), (0xe04, 0), (0xe08, 4), (0xe0c, 5), (0xe10, 6)] {
        guard.write_reg(PMU + offset, value)?;
    }
    masked_write(guard, PMU + 0x090, 1 << 16, 1 << 16)?;
    guard.write_reg(PMU + 0x480, (1 << 30) | (instance >> 12) as u32)?;
    wait_bind(guard, 5)?;
    masked_write(guard, PMU + 0x004, 8, 8)?;
    masked_write(guard, PMU + 0x058, 2, 2)?;
    wait_bind(guard, 0)
}

fn stage_falcon_bootloader(
    guard: &mut impl Io,
    base: u32,
    acr: &AcrFirmware<'_>,
) -> Result<(), i32> {
    let code_capacity = (guard.read_reg(base + 0x108)? & 0x1ff) << 8;
    let boot_len = u32::try_from(acr.bootloader.len()).map_err(|_| -22)?;
    if boot_len == 0 || boot_len & 0xff != 0 {
        return Err(-22);
    }
    let boot_offset = code_capacity.checked_sub(boot_len).ok_or(-22)?;
    guard.write_reg(base + 0x180, (1 << 24) | boot_offset)?;
    for (index, block) in acr.bootloader.as_chunks::<0x100>().0.iter().enumerate() {
        guard.write_reg(base + 0x188, (acr.boot_address >> 8) + index as u32)?;
        for word in block.as_chunks::<4>().0 {
            guard.write_reg(base + 0x184, get_word(word))?;
        }
    }

    let mut storage = [0; 0x54];
    let descriptor = &mut storage[..acr.boot_descriptor_bytes()];
    acr.boot_descriptor(CODE_VA, descriptor).map_err(|_| -22)?;
    guard.write_reg(base + 0x1c0, 1 << 24)?;
    for word in descriptor.as_chunks::<4>().0 {
        guard.write_reg(base + 0x1c4, get_word(word))?;
    }
    guard.write_reg(base + 0x1c0, 1 << 25)?;
    for word in descriptor.as_chunks::<4>().0 {
        if guard.read_reg(base + 0x1c4)? != get_word(word) {
            return Err(-5);
        }
    }
    Ok(())
}

fn instance_image(
    instance: u64,
    data: u64,
    virtual_base: u64,
    bytes: usize,
    engine_pointer: u64,
    image: &mut [u8],
) -> Result<(), i32> {
    const REGION: u64 = 0x200000;
    let offset = virtual_base % REGION;
    let leaves = (offset + bytes as u64).div_ceil(REGION);
    if (instance | data | virtual_base) & (PAGE - 1) != 0
        || virtual_base >= 0x20000000
        || bytes == 0
        || leaves > GRAPHICS_LEAVES
        || virtual_base / REGION + leaves > 256
        || image.len() != (5 + leaves as usize) * PAGE as usize
    {
        return Err(-22);
    }
    let store = |image: &mut [u8], offset: usize, value: u64| {
        image[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
    };
    let root = instance + PAGE;
    store(image, 0x200, root | (1 << 10) | (1 << 11));
    store(image, 0x208, (1u64 << 49) - 1);
    store(image, 0x210, engine_pointer);
    for page in 1..=3 {
        let next = instance + (page + 1) * PAGE;
        store(image, (page * PAGE) as usize, (next >> 4) | 2);
    }
    for leaf in 0..leaves {
        let entry = (virtual_base / REGION + leaf) * 16 + 8;
        let next = instance + (5 + leaf) * PAGE;
        store(image, (4 * PAGE + entry) as usize, (next >> 4) | 2);
    }
    for page in 0..bytes.div_ceil(PAGE as usize) {
        let address = data + page as u64 * PAGE;
        let index = (offset / PAGE) as usize + page;
        store(image, (5 * PAGE) as usize + index * 8, (address >> 4) | 1);
    }
    Ok(())
}

fn run_falcon_bootloader(
    guard: &mut impl Io,
    base: u32,
    boot: u32,
    expected: u32,
) -> Result<(), i32> {
    guard.write_reg(base + 0x040, 0xcafe_beef)?;
    guard.write_reg(base + 0x104, boot)?;
    guard.write_reg(base + 0x100, 2)?;
    let start = guard.monotonic_ns();
    while guard.monotonic_ns().wrapping_sub(start) < 2_000_000_000 {
        if guard.read_reg(base + 0x100)? & 0x10 != 0 {
            let mailbox = guard.read_reg(base + 0x040)?;
            guard.note(0x4c47_0032 + u32::from(base == PMU), mailbox);
            guard.write_reg(base + 0x004, 0x10)?;
            return if mailbox == expected { Ok(()) } else { Err(-5) };
        }
        guard.delay_us(10);
    }
    Err(-110)
}

fn wpr_bounds(guard: &mut impl Io) -> Result<[(u64, u64); 2], i32> {
    let original = guard.read_reg(WPR_INDEX)? & 0xf;
    let result = (|| {
        let mut bounds = [(0, 0); 2];
        for (offset, (lo, hi)) in bounds.iter_mut().enumerate() {
            let selector = 2 + 2 * offset as u32;
            guard.write_reg(WPR_INDEX, selector)?;
            *lo = u64::from(guard.read_reg(WPR_INDEX)? & 0xffff_ff00) << 8;
            guard.write_reg(WPR_INDEX, selector + 1)?;
            *hi = u64::from(guard.read_reg(WPR_INDEX)? & 0xffff_ff00) << 8;
        }
        Ok(bounds)
    })();
    guard.write_reg(WPR_INDEX, original)?;
    result
}

fn start_falcon(guard: &mut impl Io, base: u32) -> Result<(), i32> {
    // The staged secure Falcon advertises that it requires the alternate start
    // doorbell via CPUCTL bit 6. Nouveau nvkm_falcon_v1_start uses this test.
    let doorbell = if guard.read_reg(base + 0x100)? & 0x40 != 0 {
        0x130
    } else {
        0x100
    };
    guard.write_reg(base + doorbell, 2)
}

fn start_graphics_falcons(guard: &mut impl Io) -> Result<usize, i32> {
    let mailbox = FECS + 0x800;
    guard.write_reg(mailbox, 0)?;
    guard.write_reg(GPCCS + 0x10c, 0)?;
    guard.write_reg(FECS + 0x10c, 0)?;
    start_falcon(guard, GPCCS)?;
    start_falcon(guard, FECS)?;
    let start = guard.monotonic_ns();
    while guard.monotonic_ns().wrapping_sub(start) < 2_000_000_000 {
        let value = guard.read_reg(mailbox)?;
        if value & 1 != 0 {
            guard.note(0x4c47_0046, value);
            return verify_context_sizes(guard);
        }
        guard.delay_us(10);
    }
    let value = guard.read_reg(mailbox)?;
    guard.note(0x4c47_0047, value);
    let value = guard.read_reg(FECS + 0x100)?;
    guard.note(0x4c47_0048, value);
    let value = guard.read_reg(GPCCS + 0x100)?;
    guard.note(0x4c47_0049, value);
    Err(-110)
}

fn verify_context_sizes(guard: &mut impl Io) -> Result<usize, i32> {
    use super::gr_golden::{FECS_MAILBOX0, FECS_METHOD_DATA, FECS_METHOD_PUSH};
    guard.write_reg(FECS_MAILBOX0, 0)?;
    guard.write_reg(FECS_METHOD_DATA, 0x7fff_ffff)?;
    guard.write_reg(FECS_METHOD_PUSH, 0x21)?;
    let mut main_bytes = 0;
    for (method, note) in [
        (0x10, 0x4c47_004a),
        (0x16, 0x4c47_004b),
        (0x25, 0x4c47_004c),
    ] {
        guard.write_reg(FECS_MAILBOX0, 0)?;
        guard.write_reg(FECS_METHOD_DATA, 0)?;
        guard.write_reg(FECS_METHOD_PUSH, method)?;
        let start = guard.monotonic_ns();
        let size = loop {
            let reply = guard.read_reg(FECS_MAILBOX0)?;
            if reply != 0 {
                break reply;
            }
            if guard.monotonic_ns().wrapping_sub(start) >= 2_000_000_000 {
                return Err(-110);
            }
            guard.delay_us(10);
        };
        guard.note(note, size);
        if method == 0x10 {
            main_bytes = size as usize;
        }
    }
    Ok(main_bytes)
}

fn context_method(
    guard: &mut impl Io,
    method: u32,
    instance_word: u32,
    done: u32,
    failed: u32,
) -> Result<(), i32> {
    use super::gr_golden::{FECS_MAILBOX0, FECS_METHOD_DATA, FECS_METHOD_PUSH};

    masked_write(guard, FECS_MAILBOX0, done | failed, 0)?;
    guard.write_reg(FECS_METHOD_DATA, instance_word)?;
    guard.write_reg(FECS_METHOD_PUSH, method)?;
    let start = guard.monotonic_ns();
    loop {
        let reply = guard.read_reg(FECS_MAILBOX0)?;
        if reply & (done | failed) != 0 || guard.monotonic_ns().wrapping_sub(start) >= 2_000_000_000
        {
            guard.note(0x4c47_0050 | method, reply);
            if reply & failed != 0 {
                return Err(-5);
            }
            return if reply & done != 0 { Ok(()) } else { Err(-110) };
        }
        guard.delay_us(10);
    }
}

fn read_pri_status(guard: &mut impl Io, register: u32) -> Result<u32, i32> {
    let value = guard.read_reg(register)?;
    if value == u32::MAX || value & 0xfff0_0000 == 0xbad0_0000 {
        return Err(-5);
    }
    Ok(value)
}

fn wait_register(
    guard: &mut impl Io,
    register: u32,
    accept: impl Fn(u32) -> bool,
) -> Result<(), i32> {
    let start = guard.monotonic_ns();
    while guard.monotonic_ns().wrapping_sub(start) < 2_000_000_000 {
        if accept(read_pri_status(guard, register)?) {
            return Ok(());
        }
        guard.delay_us(10);
    }
    Err(-110)
}

fn invalidate_context_table(guard: &mut impl Io, root: u64, hub_only: bool) -> Result<(), i32> {
    wait_register(guard, 0x100c80, |value| value & 0x00ff_0000 != 0)?;
    let pdb = root >> 8;
    guard.write_reg(0x100cb8, pdb as u32)?;
    guard.write_reg(0x100cec, (pdb >> 32) as u32)?;
    guard.write_reg(0x100cbc, 0x8000_0001 | (u32::from(hub_only) << 2))?;
    wait_register(guard, 0x100c80, |value| value & 0x8000 != 0)
}

fn reset_context_switch(guard: &mut impl Io) -> Result<(), i32> {
    const FRONT_END_POWER: u32 = 0x404170;
    const CONTEXT_RESET: u32 = FECS + 0x614;
    guard.write_reg(FRONT_END_POWER, 0x12)?;
    let reset = (|| {
        wait_register(guard, FRONT_END_POWER, |value| value & 0x10 == 0)?;
        guard.write_reg(CONTEXT_RESET, 0x70)?;
        guard.delay_us(10);
        masked_write(guard, CONTEXT_RESET, 0x700, 0x700)?;
        guard.delay_us(10);
        let readback = guard.read_reg(CONTEXT_RESET)?;
        guard.note(0x4c47_006c, readback);
        if readback & 0x770 != 0x770 {
            return Err(-5);
        }
        Ok(())
    })();
    let automatic = guard
        .write_reg(FRONT_END_POWER, 0x10)
        .and_then(|()| wait_register(guard, FRONT_END_POWER, |value| value & 0x10 == 0));
    reset.and(automatic)
}

const REGION: u64 = 0x40000;
const GRAPHICS_VA: u64 = 0x400000;
const PREFIX: u64 = 0x80000;
const RING: u64 = PREFIX + 0x2c0000;
const GOLDEN: u64 = RING + 2 * PAGE;
const LOCAL: u64 = (GOLDEN + GOLDEN_BUFFER_BYTES as u64).next_multiple_of(0x20000);
// A full GP100 has 60 SMs. Reserve the same per-SM space for both
// throttle modes, with room beyond the 64 warp call stacks.
const LOCAL_PER_SM: u64 = 0x40000;
const MAPPED: u64 = LOCAL + 60 * LOCAL_PER_SM;
const GRAPHICS_LEAVES: u64 = MAPPED.div_ceil(0x200000);
const GRAPHICS_TABLE_BYTES: u64 = (5 + GRAPHICS_LEAVES) * PAGE;
const USERD_VA: u64 = 0x0fdf0000;
const EXTRA_TABLES: u64 = 128;
const USERD_BYTES: u64 = 4096 * 0x200;
const MMU_BYTES: u64 = 0x20000;
const OUTPUT: u64 = 0x41000;
const PUSH: u64 = 0x40000;
const MARKER: u32 = 0x51c0_da42;

pub struct Firmware<'a> {
    pub fecs: GraphicsFirmware<'a>,
    pub gpccs: GraphicsFirmware<'a>,
    pub boot: &'a [u8],
    pub load: &'a [u8],
    pub unload: &'a [u8],
    pub noncontext: &'a [u8],
    pub context: ContextInit<'a>,
    pub shader: &'a [u8],
}

struct Profile;

impl<I: Io> GrProfile<I> for Profile {
    type Topology = Topology;
    fn wait_idle(&self, io: &mut I) -> Result<(), i32> {
        wait_graphics(io, 0x40060c, 1)
    }
    fn topology(&self, io: &mut I) -> Result<Topology, i32> {
        Topology::read(io, |_, _| {})
    }
    fn raster(&self, io: &mut I, topology: &Topology) -> Result<(), i32> {
        topology.program_raster(io, |_, _| {})
    }
    fn exceptions(&self, io: &mut I, topology: &Topology) -> Result<(), i32> {
        topology.initialize_exceptions(io)
    }
}

fn wait_graphics(io: &mut impl Io, register: u32, busy: u32) -> Result<(), i32> {
    let start = io.monotonic_ns();
    loop {
        io.read_reg(0x400700)?;
        if io.read_reg(register)? & busy == 0 {
            return Ok(());
        }
        if io.monotonic_ns().wrapping_sub(start) >= 2_000_000_000 {
            return Err(-110);
        }
        io.delay_us(10);
    }
}

struct Layout {
    wpr: u64,
    region: u64,
    surface: u64,
    code: u64,
    acr_instance: u64,
    instance: u64,
    data: u64,
    runlist: u64,
    bar1: u64,
    mmu_write: u64,
    mmu_read: u64,
    userd: u64,
    end: u64,
}

impl Layout {
    fn new(base: u64, telemetry: bool) -> Self {
        let region = if telemetry {
            u64::from(super::gp100_rtos::REGION_BYTES)
        } else {
            REGION
        };
        let wpr = if telemetry { base + region } else { base };
        let code = wpr + region;
        let acr_instance = code + 0x10000;
        let surface = acr_instance + if telemetry { 8 * PAGE } else { 6 * PAGE };
        let instance = surface
            + if telemetry {
                u64::from(super::gp107_pmu_init::SURFACE_BYTES).next_multiple_of(PAGE)
            } else {
                0
            };
        let data = instance + GRAPHICS_TABLE_BYTES;
        let runlist = data + MAPPED;
        let bar1 = runlist + PAGE;
        let mmu_write = bar1 + 7 * PAGE;
        let mmu_read = mmu_write + MMU_BYTES;
        let userd = mmu_read + MMU_BYTES;
        Self {
            wpr,
            region,
            surface,
            code,
            acr_instance,
            instance,
            data,
            runlist,
            bar1,
            mmu_write,
            mmu_read,
            userd,
            end: userd + USERD_BYTES + EXTRA_TABLES * PAGE + copy::SCRATCH_BYTES,
        }
    }
}

/// The proven GP100 runtime places its WPR in the last 128 MiB of usable HBM.
pub fn scratch_range(bytes: u64) -> Option<(u64, u64)> {
    scratch_layout(bytes, false).map(|(base, layout)| (base, layout.end - base))
}

fn scratch_layout(bytes: u64, telemetry: bool) -> Option<(u64, Layout)> {
    let base = bytes.checked_sub(128 << 20)?;
    let layout = Layout::new(base, telemetry);
    (base % layout.region == 0 && layout.end <= bytes).then_some((base, layout))
}

pub fn telemetry_scratch_range(
    bytes: u64,
    firmware: &TelemetryFirmware<'_>,
) -> Option<(u64, u64, usize)> {
    let (base, layout) = scratch_layout(bytes, true)?;
    let length = layout.end - base;
    let storage = length as usize
        + layout.region as usize
        + telemetry::RECORD_STORAGE
        + telemetry::extra_work(firmware)?;
    Some((base, length, storage))
}

fn write_bytes(io: &mut impl Io, address: u64, bytes: &[u8]) -> Result<(), i32> {
    if !bytes.len().is_multiple_of(4) {
        return Err(-22);
    }
    for (index, word) in bytes.as_chunks::<4>().0.iter().enumerate() {
        io.write_vram(address + 4 * index as u64, get_word(word))?;
    }
    Ok(())
}

fn flush(io: &mut impl Io) -> Result<(), i32> {
    io.write_reg(0x70000, 1)?;
    wait_register(io, 0x70000, |v| v & 2 == 0)
}

fn submit(io: &mut impl Io, runlist: u64, id: u32, entries: u16) -> Result<(), i32> {
    wait_register(io, 0x2284 + id * 8, |v| v & 0x100000 == 0)?;
    flush(io)?;
    for op in fifo::encode_runlist_submit_mmio((runlist >> 12) as u32, 0, entries, id) {
        match op {
            MmioOp::Write32 { reg, val } => io.write_reg(reg, val)?,
            MmioOp::Poll32 { reg, mask, expect } => wait_register(io, reg, |v| v & mask == expect)?,
            _ => return Err(-22),
        }
    }
    Ok(())
}

fn publish(io: &mut impl Io, runlist: u64, id: u32, chid: u32, instance: u64) -> Result<(), i32> {
    let control = 0x800000 + chid * 8;
    let entry = fifo::encode_pascal_runlist_channel([
        0,
        0,
        instance as u32 | chid,
        (instance >> 32) as u32,
    ])
    .ok_or(-22)?;
    io.write_vram(runlist + 8, entry[0])?;
    io.write_vram(runlist + 12, entry[1])?;
    masked_write(io, 0x2630, 1 << id, 0)?;
    io.read_reg(0x2630)?;
    io.write_reg(control, inst_block_word_vidmem(instance))?;
    masked_write(io, control + 4, 0x400, 0x400)?;
    submit(io, runlist, id, 2)?;
    if io.read_reg(0x2284 + id * 8)? & 0xffff != 2 {
        return Err(-5);
    }
    Ok(())
}

fn detach(io: &mut impl Io, runlist: u64, id: u32, chid: u32) -> Result<(), i32> {
    let control = 0x800000 + chid * 8;
    if io.read_reg(control)? & 0x80000000 != 0 {
        masked_write(io, control + 4, 0x800, 0x800)?;
        io.write_reg(0x2634, 0x01000000 | chid)?;
        wait_register(io, 0x2634, |v| v & 0x100000 == 0)?;
        submit(io, runlist, id, 0)?;
        io.write_reg(control, 0)?;
    }
    if io.read_reg(control)? != 0 || io.read_reg(0x2284 + id * 8)? & 0x0010ffff != 0 {
        return Err(-5);
    }
    Ok(())
}

fn prepare_graphics(io: &mut impl Io, l: &Layout, chid: u32, work: &mut [u8]) -> Result<(), i32> {
    let table = &mut work[..GRAPHICS_TABLE_BYTES as usize];
    table.fill(0);
    instance_image(
        l.instance,
        l.data,
        GRAPHICS_VA,
        MAPPED as usize,
        (GRAPHICS_VA + PREFIX) | 4,
        table,
    )?;
    let userd = l.userd + u64::from(chid) * 0x200;
    for (offset, value) in [
        (0x08, userd as u32),
        (0x0c, (userd >> 32) as u32),
        (0x10, 0xface),
        (0x30, 0xfffff902),
        (0x48, (GRAPHICS_VA + RING) as u32),
        (0x4c, 10 << 16),
        (0x84, 0x20400000),
        (0x94, 0x30000001),
        (0x9c, 0x100),
        (0xac, 0x1f),
        (0xb8, 0xf8000000),
        (0xe8, chid),
        (0xf8, 0x10003080),
        (0xfc, 0x10000010),
    ] {
        table[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    write_bytes(io, l.instance, table)?;
    let group = fifo::encode_pascal_runlist_tsg(chid, 1, 3, 128).ok_or(-22)?;
    io.write_vram(l.runlist, group[0])?;
    io.write_vram(l.runlist + 4, group[1])?;
    let table = &mut work[..7 * PAGE as usize];
    table.fill(0);
    instance_image(l.bar1, l.userd, USERD_VA, USERD_BYTES as usize, 0, table)?;
    write_bytes(io, l.bar1, table)?;
    masked_write(io, 0x100c80, 0x1800, 0x1800)?;
    io.write_reg(0x100cc8, (l.mmu_write >> 8) as u32)?;
    io.write_reg(0x100ccc, (l.mmu_read >> 8) as u32)?;
    masked_write(io, 0x100cc4, 0x60000, 0x40000)?;
    invalidate_context_table(io, l.instance + PAGE, false)?;
    io.write_reg(0x1704, 0x80000000 | (l.bar1 >> 12) as u32)?;
    wait_register(io, 0x1710, |v| v & 3 == 0)?;
    invalidate_context_table(io, l.bar1 + PAGE, true)?;
    io.write_reg(0x2254, 0x10000000 | (USERD_VA >> 12) as u32)?;
    Ok(())
}

fn boot_acr(io: &mut impl Io, l: &Layout, acr: &AcrFirmware<'_>) -> Result<(), i32> {
    flush(io)?;
    reset_pmu(io)?;
    bind_pmu_instance(io, l.acr_instance)?;
    stage_falcon_bootloader(io, PMU, acr)?;
    run_falcon_bootloader(io, PMU, acr.boot_address, 0)
}

fn run_smoke<I: Io>(
    io: &mut I,
    l: &Layout,
    id: u32,
    chid: u32,
    main: usize,
    shader: &[u8],
    load_khz: Option<u32>,
    sample: impl FnOnce(&mut I) -> Result<(), i32>,
) -> Result<u32, i32> {
    let load = load_khz.is_some();
    const LOAD_BLOCKS: u32 = 60;
    const HEADER: [(u64, u32); 9] = [
        (0x10, 0),
        (0x14, 0),
        (0x18, 0),
        (0x1c, 1),
        (0x20, 0),
        (0x28, 0),
        (0x2c, 0),
        (0xf4, 0),
        (0xf8, 0),
    ];
    let clone_offset = PREFIX + (main as u64).div_ceil(PAGE) * PAGE;
    if clone_offset + main as u64 > RING {
        return Err(-22);
    }
    detach(io, l.runlist, id, chid)?;
    for offset in (0..main as u64).step_by(4) {
        let value = io.read_vram(l.data + PREFIX + offset)?;
        io.write_vram(l.data + clone_offset + offset, value)?;
    }
    for (offset, value) in HEADER {
        io.write_vram(l.data + clone_offset + offset, value)?;
    }
    let instance = l.data + 0x20000;
    for offset in (0..PAGE).step_by(4) {
        let value = io.read_vram(l.instance + offset)?;
        io.write_vram(instance + offset, value)?;
    }
    io.write_vram(instance + 0x210, ((GRAPHICS_VA + clone_offset) | 4) as u32)?;
    io.write_vram(instance + 0x214, 0)?;
    const PROGRAM: u64 = 0x42000;
    const CONSTANTS: u64 = 0x43000;
    const QMD: u64 = 0x44000;
    const RESULT: u64 = OUTPUT + 4;
    const COMPLETION: u64 = OUTPUT + 8;
    const SHADER_RESULT: u32 = 0x60c01000;
    const RELEASE: u32 = 0x60c0d0e0;
    if shader.is_empty() || shader.len() > PAGE as usize {
        return Err(-22);
    }
    write_bytes(io, l.data + PROGRAM, shader)?;
    io.write_vram(l.data + CONSTANTS + 0x140, (GRAPHICS_VA + RESULT) as u32)?;
    let mut descriptor = [0u32; 64];
    // NVIDIA clc0c0qmd.h, QMD v02_01. One CTA, one thread, four registers.
    for (word, value) in [
        (4, (1 << 6) | (1 << 10)),
        (5, 0xfc000000),
        (11, (1 << 14) | (1 << 16) | (1 << 26)),
        (12, if load { LOAD_BLOCKS } else { 1 }),
        (13, 1),
        (14, 1),
        (18, 0x00010021),
        (19, if load { 0x00010080 } else { 0x00010001 }),
        (20, 1),
        (23, (GRAPHICS_VA + COMPLETION) as u32),
        (24, 1 << 31),
        (25, RELEASE),
        (30, (if load { 24 } else { 4 }) << 24),
        (31, 0x60000800),
        (32, (GRAPHICS_VA + CONSTANTS) as u32),
        (33, (1 << 18) | (0x15 << 19)),
    ] {
        descriptor[word] = value;
    }
    for (index, word) in descriptor.into_iter().enumerate() {
        io.write_vram(l.data + QMD + 4 * index as u64, word)?;
    }
    let header = |method: u32, count: u32| 0x20002000 | (count << 16) | (method >> 2);
    let push = [
        0x20012000,
        0xc0c0,
        0x20012040,
        0,
        0x20052060,
        4,
        1,
        0,
        (GRAPHICS_VA + OUTPUT) as u32,
        4,
        0x2002206c,
        0x11,
        MARKER,
        0x20012044,
        0,
        header(0x138, 1),
        1,
        header(0x1558, 1),
        1,
        header(0x1944, 1),
        1,
        header(0x1608, 2),
        0,
        (GRAPHICS_VA + PROGRAM) as u32,
        header(0x2a0, 2),
        0,
        0xfe000000,
        header(0x790, 2),
        0,
        (GRAPHICS_VA + LOCAL) as u32,
        header(0x2e4, 3),
        0,
        LOCAL_PER_SM as u32,
        0xff,
        header(0x2f0, 3),
        0,
        LOCAL_PER_SM as u32,
        0xff,
        header(0x310, 1),
        0x400,
        header(0x7b0, 2),
        0,
        0xff000000,
        header(0x2b4, 1),
        ((GRAPHICS_VA + QMD) >> 8) as u32,
        header(0x2bc, 1),
        3,
    ];
    for (index, word) in push.into_iter().enumerate() {
        io.write_vram(l.data + PUSH + index as u64 * 4, word)?;
    }
    io.write_vram(l.data + RING, (GRAPHICS_VA + PUSH) as u32)?;
    io.write_vram(l.data + RING + 4, (push.len() as u32) << 10)?;
    let userd = l.userd + u64::from(chid) * 0x200;
    io.write_vram(userd + 0x8c, 1)?;
    io.note(0x10, chid);
    publish(io, l.runlist, id, chid, instance)?;
    io.note(0x11, 0);
    if load {
        let start = io.monotonic_ns();
        while io.read_vram(l.data + RESULT)? != 0x60c01001 {
            if io.read_vram(l.data + COMPLETION)? == RELEASE
                || io.monotonic_ns().wrapping_sub(start) >= 100_000_000
            {
                smoke_state(io, l, userd)?;
                return Err(-110);
            }
            io.delay_us(10);
        }
    }
    let sampled = sample(io).and_then(|()| {
        if load && io.read_vram(l.data + COMPLETION)? == RELEASE {
            return Err(-5);
        }
        Ok(())
    });
    let start = io.monotonic_ns();
    loop {
        let output = io.read_vram(l.data + OUTPUT)?;
        if output == MARKER && io.read_vram(l.data + COMPLETION)? == RELEASE {
            let shader_output = io.read_vram(l.data + RESULT)?;
            if shader_output == SHADER_RESULT {
                // The release semaphore is ordered after the shader store.
                // PFIFO may write its consumed index back to USERD later.
                if let Some(expected) = load_khz {
                    let (mut min, mut max, mut total) = (u32::MAX, 0, 0u64);
                    for index in 0..LOAD_BLOCKS {
                        let at = l.data + RESULT + 0x100 + u64::from(index) * 8;
                        let cycles = io.read_vram(at)?;
                        let ns = io.read_vram(at + 4)?;
                        if cycles == 0 || !(100_000_000..=200_000_000).contains(&ns) {
                            return Err(-5);
                        }
                        let khz = (1_000_000 * u64::from(cycles) / u64::from(ns)) as u32;
                        min = min.min(khz);
                        max = max.max(khz);
                        total += u64::from(khz);
                    }
                    let mean = (total / u64::from(LOAD_BLOCKS)) as u32;
                    io.note(0x7360, mean);
                    io.note(0x7367, min);
                    io.note(0x7368, max);
                    if mean.abs_diff(expected) > expected / 25 {
                        return Err(-5);
                    }
                }
                return sampled.map(|()| shader_output);
            }
        }
        if io.read_reg(0x400100)? != 0 || io.read_reg(0x25a0)? != 0 || io.read_reg(0x259c)? != 0 {
            smoke_state(io, l, userd)?;
            return Err(-5);
        }
        if io.monotonic_ns().wrapping_sub(start) >= 750_000_000 {
            smoke_state(io, l, userd)?;
            return Err(-110);
        }
        io.delay_us(10);
    }
}

fn smoke_state(io: &mut impl Io, l: &Layout, userd: u64) -> Result<(), i32> {
    for register in [
        0x2100, 0x252c, 0x25a0, 0x259c, 0x400100, 0x400108, 0x400110, 0x400118, 0x400700, 0x407020,
        0x409b00, 0x100c80, 0x100e50,
    ] {
        let value = io.read_reg(register)?;
        io.note(register, value);
    }
    for offset in [OUTPUT, OUTPUT + 4, OUTPUT + 8] {
        let value = io.read_vram(l.data + offset)?;
        io.note(offset as u32, value);
    }
    let get = io.read_vram(userd + 0x88)?;
    io.note(0x88, get);
    Ok(())
}

/// A borrowed running channel. Extra mappings and the GPFIFO remain owned by
/// the compute transaction and are retired before its HBM scratch is restored.
pub struct ResidentChannel<'a> {
    layout: &'a Layout,
    chid: u32,
    put: u32,
    tables: u64,
    pmu: Option<LivePower<'a>>,
    copy: &'a mut Option<copy::Channel>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Performance {
    Idle,
    Rated,
    Boost,
}

struct LivePower<'a> {
    session: &'a mut telemetry::Session,
    idle: &'a OperatingPoint,
    rated: &'a OperatingPoint,
    boost: &'a OperatingPoint,
    current: Performance,
}

impl LivePower<'_> {
    fn point(&self, performance: Performance) -> &OperatingPoint {
        match performance {
            Performance::Idle => self.idle,
            Performance::Rated => self.rated,
            Performance::Boost => self.boost,
        }
    }
}

impl ResidentChannel<'_> {
    pub const COMPLETION_OFFSET: u64 = OUTPUT + 8;
    pub const COMPLETION_VA: u64 = GRAPHICS_VA + Self::COMPLETION_OFFSET;
    pub const LOCAL_VA: u64 = GRAPHICS_VA + LOCAL;
    pub const LOCAL_BYTES_PER_SM: u32 = LOCAL_PER_SM as u32;

    /// Map a disjoint, contiguous HBM range into the existing GP100 VMM.
    /// Complete aligned 2 MiB spans use direct PDEs. Any partial or unaligned
    /// span uses 4 KiB PTEs. The caller owns the range for the channel lifetime.
    pub fn map_vram(
        &mut self,
        io: &mut impl Io,
        va: u64,
        physical: u64,
        bytes: u64,
    ) -> Result<(), i32> {
        self.map_pages(io, va, physical, bytes, 0)
    }

    /// Map private coherent DMA pages into the GP100 address space.
    /// The caller keeps the IOMMU mapping and backing pages pinned until the
    /// graphics channel is quiesced and its address space retired.
    pub fn map_descriptor_pages(
        &mut self,
        io: &mut impl Io,
        va: u64,
        iova: u64,
        bytes: u64,
    ) -> Result<(), i32> {
        self.map_pages(io, va, iova, bytes, COHERENT_SYSTEM_PTE)
    }

    fn map_pages(
        &mut self,
        io: &mut impl Io,
        va: u64,
        physical: u64,
        bytes: u64,
        aperture: u64,
    ) -> Result<(), i32> {
        const LEAF_BYTES: u64 = 2 << 20;
        if va < GRAPHICS_VA + MAPPED
            || !va.is_multiple_of(LEAF_BYTES)
            || !physical.is_multiple_of(PAGE)
            || bytes == 0
            || !bytes.is_multiple_of(PAGE)
            || va.checked_add(bytes).is_none_or(|end| end > 512 << 20)
            || physical.checked_add(bytes).is_none_or(|end| end > 1 << 40)
        {
            return Err(-22);
        }
        let leaves = bytes.div_ceil(LEAF_BYTES);
        let direct_leaves = if aperture == 0 && physical.is_multiple_of(LEAF_BYTES) {
            bytes / LEAF_BYTES
        } else {
            0
        };
        let small_leaves = leaves - direct_leaves;
        if self.tables + small_leaves > EXTRA_TABLES {
            return Err(-28);
        }
        let directory = self.layout.instance + 4 * PAGE + (va / LEAF_BYTES) * 16;
        for leaf in 0..leaves {
            let slot = directory + leaf * 16;
            for offset in [0, 4, 8, 12] {
                if io.read_vram(slot + offset)? != 0 {
                    return Err(-16);
                }
            }
        }
        let table_base = self.layout.userd + USERD_BYTES + self.tables * PAGE;
        // Reserve the small tables before publishing directory entries. The
        // channel teardown keeps them owned even if setup fails partway.
        self.tables += small_leaves;
        for leaf in 0..leaves {
            let slot = directory + leaf * 16;
            let physical = physical + leaf * LEAF_BYTES;
            if leaf < direct_leaves {
                // A valid PDE0 big entry maps the whole 2 MiB span.
                let pte = (physical >> 4) | 1;
                io.write_vram(slot + 4, (pte >> 32) as u32)?;
                io.write_vram(slot, pte as u32)?;
                continue;
            }
            let table = table_base + (leaf - direct_leaves) * PAGE;
            let pointer = (table >> 4) | 2;
            let span = (bytes - leaf * LEAF_BYTES).min(LEAF_BYTES);
            for offset in (0..span).step_by(PAGE as usize) {
                let pte = ((physical + offset) >> 4) | 1 | aperture;
                let address = table + offset / PAGE * 8;
                io.write_vram(address, pte as u32)?;
                io.write_vram(address + 4, (pte >> 32) as u32)?;
            }
            io.write_vram(slot + 12, (pointer >> 32) as u32)?;
            io.write_vram(slot + 8, pointer as u32)?;
        }
        flush(io)?;
        invalidate_context_table(io, self.layout.instance + PAGE, false)
    }

    /// Sample the PMU's last completed GPC clock measurement, in SM kHz.
    pub fn graphics_clock_khz(&mut self, io: &mut impl Io) -> Result<Option<u32>, i32> {
        let Some(pmu) = &mut self.pmu else {
            return Ok(None);
        };
        pmu.session.sample_sm_khz(io, self.layout)
    }

    pub fn rails_uv(&mut self, io: &mut impl Io) -> Result<Option<[u32; 2]>, i32> {
        let Some(pmu) = &mut self.pmu else {
            return Ok(None);
        };
        pmu.session.sample_rails_uv(io, self.layout).map(Some)
    }

    pub fn performance(&self) -> Option<Performance> {
        self.pmu.as_ref().map(|pmu| pmu.current)
    }

    pub fn performance_khz(&self, point: Performance) -> Option<u32> {
        self.pmu
            .as_ref()
            .map(|pmu| pmu.point(point).point.clocks[0] / 2)
    }

    /// Select a validated point at a quiescent replay boundary.
    pub fn set_performance(&mut self, io: &mut impl Io, next: Performance) -> Result<(), i32> {
        use super::gp100_operating_point::CapturedPoint::{High, Return};
        let Some(pmu) = &mut self.pmu else {
            return Err(-22);
        };
        if pmu.current == next {
            return Ok(());
        }
        let (point, stage) = match next {
            Performance::Idle => (pmu.idle, Return),
            Performance::Rated if pmu.current == Performance::Idle => (pmu.rated, High),
            Performance::Boost => (pmu.boost, High),
            Performance::Rated => return Err(-22),
        };
        pmu.session.set_live(io, self.layout, point, stage)?;
        io.delay_us(5_000);
        pmu.session
            .verify_rails(io, self.layout, point, next != Performance::Idle)?;
        pmu.current = next;
        Ok(())
    }

    fn check_power(&self, io: &mut impl Io) -> Result<(), i32> {
        if let Some(pmu) = &self.pmu {
            telemetry::check_rails(io, pmu.session.window())?;
            if io.read_reg(PMU + 0x100)? & 0x10 != 0 {
                return Err(-5);
            }
        }
        Ok(())
    }

    pub fn stage_replay(
        &mut self,
        io: &mut impl Io,
        entries: &[u64],
        lane: u32,
    ) -> Result<(u64, u32), i32> {
        if entries.is_empty() || entries.len() > 4 || lane >= 4 {
            return Err(-22);
        }
        self.check_power(io)?;
        let completion = self.layout.data + Self::COMPLETION_OFFSET + u64::from(lane) * 4;
        io.write_vram(completion, 0)?;
        for &entry in entries {
            let slot = self.layout.data + RING + u64::from(self.put) * 8;
            io.write_vram(slot, entry as u32)?;
            io.write_vram(slot + 4, (entry >> 32) as u32)?;
            self.put = (self.put + 1) % 1024;
        }
        flush(io)?;
        Ok((USERD_VA + u64::from(self.chid) * 0x200 + 0x8c, self.put))
    }

    /// Verify the release after the resident worker has acknowledged its IRQ.
    pub fn check_replay(&self, io: &mut impl Io, lane: u32, marker: u32) -> Result<(), i32> {
        if lane >= 4 {
            return Err(-22);
        }
        let completion = self.layout.data + Self::COMPLETION_OFFSET + u64::from(lane) * 4;
        if io.read_vram(completion)? != marker {
            return Err(-5);
        }
        self.check_power(io)
    }

    /// Inspect faults and the rail guard on a timer wake without polling the release.
    pub fn check_replay_health(&self, io: &mut impl Io) -> Result<(), i32> {
        if io.read_reg(0x400100)? != 0 || io.read_reg(0x259c)? != 0 {
            return Err(-5);
        }
        self.check_power(io)
    }

    pub fn report_replay(&self, io: &mut impl Io) -> Result<(), i32> {
        for register in [0x100, 0x104, 0x140, 0x144, 0x2140] {
            let value = io.read_reg(register)?;
            io.note(register, value);
        }
        smoke_state(
            io,
            self.layout,
            self.layout.userd + u64::from(self.chid) * 0x200,
        )
    }
}

/// Run a single diagnostic on an exclusive P100. No system-memory BAR or bus mastering
/// is needed: all GPU addresses, including page tables, refer to the reserved HBM range.
/// The caller supplies a CPU-only backup and workspace, and keeps the device leased
/// until this returns. On failed teardown the HBM range must remain reserved until reset.
pub fn probe<I: Io>(
    io: &mut I,
    bytes: u64,
    firmware: Firmware<'_>,
    storage: &mut [u8],
) -> Result<u32, i32> {
    probe_with(io, bytes, firmware, storage, |_, _| Ok(()))
}

pub fn probe_with<I: Io>(
    io: &mut I,
    bytes: u64,
    firmware: Firmware<'_>,
    storage: &mut [u8],
    service: impl FnOnce(&mut I, &mut ResidentChannel<'_>) -> Result<(), i32>,
) -> Result<u32, i32> {
    probe_inner(io, bytes, firmware, storage, None, None, service)
}

/// Run the policy-free PMU probe and retire the runtime after three samples.
pub fn probe_telemetry<I: Io>(
    io: &mut I,
    bytes: u64,
    firmware: Firmware<'_>,
    power: TelemetryFirmware<'_>,
    storage: &mut [u8],
) -> Result<u32, i32> {
    probe_inner(io, bytes, firmware, storage, Some(power), None, |_, _| {
        Ok(())
    })
}

/// Derive the PMU operating points from this board's ROM, validate the two
/// rail readbacks during compute, and return to idle before stopping the PMU.
pub fn probe_live_ladder<I: Io>(
    io: &mut I,
    bytes: u64,
    firmware: Firmware<'_>,
    power: TelemetryFirmware<'_>,
    rom: &[u8],
    storage: &mut [u8],
) -> Result<u32, i32> {
    probe_live_ladder_with(io, bytes, firmware, power, rom, storage, |_, _| Ok(()))
}

/// Start the resident channel at the VBIOS/PMU-derived rated point and allow
/// the service to select validated points. Submissions and waits check the rail
/// envelope. Returning retires the channel and returns the PMU to idle.
pub fn probe_live_ladder_with<I: Io>(
    io: &mut I,
    bytes: u64,
    firmware: Firmware<'_>,
    power: TelemetryFirmware<'_>,
    rom: &[u8],
    storage: &mut [u8],
    service: impl FnOnce(&mut I, &mut ResidentChannel<'_>) -> Result<(), i32>,
) -> Result<u32, i32> {
    probe_inner(
        io,
        bytes,
        firmware,
        storage,
        Some(power),
        Some(rom),
        service,
    )
}

fn probe_inner<I: Io>(
    io: &mut I,
    bytes: u64,
    firmware: Firmware<'_>,
    storage: &mut [u8],
    power: Option<TelemetryFirmware<'_>>,
    live: Option<&[u8]>,
    service: impl FnOnce(&mut I, &mut ResidentChannel<'_>) -> Result<(), i32>,
) -> Result<u32, i32> {
    let (base, l) = scratch_layout(bytes, power.is_some()).ok_or(-22)?;
    let length = (l.end - base) as usize;
    let need = if let Some(power) = &power {
        telemetry_scratch_range(bytes, power).ok_or(-22)?.2
    } else {
        length + l.region as usize
    };
    if need > storage.len() || !pascal_gr_init::validate(firmware.noncontext) {
        return Err(-22);
    }
    let (backup, work) = storage.split_at_mut(length);
    let (work, extra) = work.split_at_mut(l.region as usize);
    let acr = AcrFirmware::parse(firmware.load, firmware.boot).map_err(|_| -22)?;
    let unload = AcrFirmware::parse(firmware.unload, firmware.boot).map_err(|_| -22)?;
    if acr.image_size() > 0x10000 || unload.image_size() > 0x10000 {
        return Err(-22);
    }
    if wpr_bounds(io)?.iter().any(|&(lo, hi)| hi >= lo && hi != 0)
        || io.read_reg(0x1704)? & 0x80000000 != 0
        || io.read_reg(0x2254)? & 0x10000000 != 0
    {
        return Err(-16);
    }
    let mut id = None;
    let mut pending = None;
    let mut engine = None;
    for index in 0..64 {
        let entry = io.read_reg(0x22700 + index * 4)?;
        match entry & 3 {
            0 => continue,
            2 if entry & 0x10 != 0 => pending = Some((entry >> 21) & 15),
            3 => engine = Some((entry >> 2) & 0x1fff_ffff),
            _ => (),
        }
        if entry & 0x80000000 == 0 {
            if let Some(runlist) = pending.take() {
                if io.read_reg(0x2284 + runlist * 8)? & 0x0010ffff != 0 {
                    return Err(-16);
                }
                if engine == Some(0) {
                    id = Some(runlist);
                }
            }
            engine = None;
        }
    }
    let id = id.ok_or(-19)?;
    let mut chid = None;
    for slot in 1..128 {
        if io.read_reg(0x800000 + slot * 8)? == 0 && io.read_reg(0x800004 + slot * 8)? & 1 == 0 {
            chid = Some(slot);
            break;
        }
    }
    let chid = chid.ok_or(-16)?;
    let regs = [
        PMC_ENABLE, 0x1704, 0x2254, 0x2270, 0x2630, 0x100c80, 0x100cc4, 0x100cc8, 0x100ccc,
    ];
    let mut saved = [0; 9];
    for (value, register) in saved.iter_mut().zip(regs) {
        *value = io.read_reg(register)?;
    }
    let debug = io.read_reg(PMU + 0xc08)? & (1 << 20) != 0;
    for (index, word) in backup.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        word.copy_from_slice(&io.read_vram(base + index as u64 * 4)?.to_le_bytes());
    }
    let mut acr_started = false;
    let mut channel = false;
    let mut copy_channel = None;
    let mut pmu = None;
    let result = (|| {
        io.note(1, id);
        for address in (base..l.end).step_by(4) {
            io.write_vram(address, 0)?;
        }
        let (records, bootvec) = if let Some(power) = &power {
            let (records, scratch) = extra.split_at_mut(telemetry::RECORD_STORAGE);
            let records = records.as_mut_array().ok_or(-22)?;
            let bootvec =
                telemetry::compose(io, &l, power, firmware.boot, debug, records, work, scratch)?;
            (Some(&*records), bootvec)
        } else {
            gm200_wpr::compose(firmware.fecs, firmware.gpccs, l.wpr, work).map_err(|_| -22)?;
            write_bytes(io, l.wpr, work)?;
            acr.prepare_load_gm200(l.wpr, REGION as u32, debug, &mut work[..acr.image_size()])
                .map_err(|_| -22)?;
            write_bytes(io, l.code, &work[..acr.image_size()])?;
            let table = &mut work[..6 * PAGE as usize];
            table.fill(0);
            instance_image(l.acr_instance, l.code, CODE_VA, 0x10000, 0, table)?;
            write_bytes(io, l.acr_instance, table)?;
            (None, 0)
        };
        flush(io)?;
        reset_pmu(io)?;
        bind_pmu_instance(io, l.acr_instance)?;
        stage_falcon_bootloader(io, PMU, &unload)?;
        reset_pmu(io)?;
        io.note(2, 0);
        masked_write(io, PMC_ENABLE, (1 << 8) | (1 << 12), 0)?;
        io.read_reg(PMC_ENABLE)?;
        io.delay_us(2);
        masked_write(io, PMC_ENABLE, (1 << 8) | (1 << 12), (1 << 8) | (1 << 12))?;
        io.read_reg(PMC_ENABLE)?;
        io.delay_us(2);
        io.write_reg(PMC_ENABLE, u32::MAX)?;
        io.read_reg(PMC_ENABLE)?;
        prepare_graphics(io, &l, chid, work)?;
        channel = true;
        publish(io, l.runlist, id, chid, l.instance)?;
        io.note(3, 0);
        pascal_gr_init::initialize(io, firmware.noncontext, &Profile, -22)?;
        io.note(4, 0);
        let firmware_acr = if let Some(records) = records {
            pmu = Some(telemetry::Session::arm(io)?);
            io.note(0x7312, 0);
            telemetry::acr(records, firmware.boot)?
        } else {
            acr
        };
        acr_started = true;
        boot_acr(&mut telemetry::guard(io, pmu.as_ref()), &l, &firmware_acr)?;
        let (lo, hi) = wpr_bounds(io)?[0];
        if power.is_some() {
            io.note(0x7313, (lo >> 16) as u32);
            io.note(0x7313, (hi >> 16) as u32);
        }
        if lo != l.wpr || hi + 0x20000 != l.wpr + l.region {
            return Err(-5);
        }
        io.note(5, 0);
        if let Some(pmu) = &mut pmu {
            pmu.start(io, &l, bootvec)?;
            io.note(0x7300, 0);
        }
        let main = {
            let io = &mut telemetry::guard(io, pmu.as_ref());
            let main = start_graphics_falcons(io)?;
            if !(0x1000..=0x160000).contains(&main) || main % 4 != 0 {
                return Err(-22);
            }
            io.note(6, main as u32);
            flush(io)?;
            reset_context_switch(io)?;
            io.write_reg(0x40802c, 1)?;
            let instance = inst_block_word_vidmem(l.instance);
            context_method(io, 3, instance, 0x10, 0x20)?;
            io.write_vram(l.data + 0x1c, 1)?;
            firmware
                .context
                .program(io, GRAPHICS_VA + GOLDEN, wait_graphics, |_, _| {})?;
            context_method(io, 9, instance, 1, 2)?;
            masked_write(io, FECS + 0xb00, 0x80000000, 0)?;
            if io.read_vram(l.data + PREFIX + 0x100)? == 0
                && io.read_vram(l.data + PREFIX + 0x104)? == 0
                && !(0..main as u64)
                    .step_by(4)
                    .any(|offset| io.read_vram(l.data + PREFIX + offset).is_ok_and(|v| v != 0))
            {
                return Err(-5);
            }
            io.note(7, 0);
            main
        };
        if let (Some(session), Some(power), Some(rom)) = (&mut pmu, &power, live) {
            use super::gp100_operating_point::CapturedPoint::{First, High, Return};
            let [idle, load, cooldown, boost] = session.prepare_live(io, &l, power, rom)?;
            session.set_live(io, &l, &idle, First)?;
            session.read_live(io, &l, &idle, false)?;
            let output = (|| {
                session.set_live(io, &l, &load, High)?;
                let output = run_smoke(
                    io,
                    &l,
                    id,
                    chid,
                    main,
                    firmware.shader,
                    Some(load.point.clocks[0] / 2),
                    |io| {
                        io.delay_us(5_000);
                        session.read_live(io, &l, &load, true)
                    },
                )?;
                service(
                    io,
                    &mut ResidentChannel {
                        layout: &l,
                        chid,
                        put: 1,
                        tables: 0,
                        copy: &mut copy_channel,
                        pmu: Some(LivePower {
                            session,
                            idle: &cooldown,
                            rated: &load,
                            boost: &boost,
                            current: Performance::Rated,
                        }),
                    },
                )?;
                Ok(output)
            })();
            // Quiesce the channel before lowering its operating point, even
            // if the service returned with a failed replay.
            copy::stop(io, &mut copy_channel)?;
            detach(io, l.runlist, id, chid)?;
            channel = false;
            if output.is_err() {
                masked_write(io, PMC_ENABLE, 1 << 12, 0)?;
                io.read_reg(PMC_ENABLE)?;
            }
            let cooled = session
                .set_live(io, &l, &cooldown, Return)
                .and_then(|()| session.read_live(io, &l, &cooldown, false));
            let output = output.and_then(|value| cooled.map(|()| value))?;
            session.stop(io)?;
            pmu = None;
            Ok(output)
        } else {
            if let (Some(session), Some(power)) = (&mut pmu, &power) {
                session.sample(io, &l, power)?;
                session.stop(io)?;
                pmu = None;
            }
            let output = run_smoke(io, &l, id, chid, main, firmware.shader, None, |_| Ok(()))?;
            service(
                io,
                &mut ResidentChannel {
                    layout: &l,
                    chid,
                    put: 1,
                    tables: 0,
                    copy: &mut copy_channel,
                    pmu: None,
                },
            )?;
            Ok(output)
        }
    })();
    // Detach queues and stop GR before restoring the backing pages.
    io.note(8, result.unwrap_or_else(|e| e as u32));
    copy::stop(io, &mut copy_channel)?;
    if channel {
        detach(io, l.runlist, id, chid)?;
    }
    masked_write(io, PMC_ENABLE, 1 << 12, 0)?;
    io.read_reg(PMC_ENABLE)?;
    if let Some(pmu) = &mut pmu {
        pmu.stop(io)?;
    }
    if acr_started {
        unload
            .prepare_unload(debug, &mut work[..unload.image_size()])
            .map_err(|_| -22)?;
        write_bytes(io, l.code, &work[..unload.image_size()])?;
        boot_acr(io, &l, &unload)?;
        if wpr_bounds(io)?.iter().any(|&(lo, hi)| hi >= lo && hi != 0) {
            return Err(-5);
        }
    }
    reset_pmu(io)?;
    for (register, value) in regs.into_iter().zip(saved).skip(1) {
        io.write_reg(register, value)?;
        if register == 0x1704 {
            wait_register(io, 0x1710, |v| v & 3 == 0)?;
        }
    }
    write_bytes(io, base, backup)?;
    flush(io)?;
    io.write_reg(PMC_ENABLE, saved[0])?;
    result
}
