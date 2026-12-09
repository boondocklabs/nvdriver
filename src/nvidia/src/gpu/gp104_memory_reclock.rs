//! GP104 host-side clock-control transition around PMU memory reclocking.
//!
//! The stock GP104 MMIO trace stages the clock-control registers after the
//! low clock request, before memory training, and releases them after the PLL
//! script. Keep the transition bounded to the observed register states.

use nv_rs_abi::NvStatus;

use super::registers::RegisterIo;

pub const CONTROL: u32 = 0x137270;
pub const NORMAL: u32 = 0x8710_0003;
pub const TRAINING: u32 = 0x8710_0006;
pub const SHADOW_CONTROL: u32 = 0xeac4;
pub const SHADOW_MODE: u32 = 0xeac0;
pub const SOURCE: u32 = 0xe8c0;
pub const SWITCH: u32 = 0xeb80;
pub const GATE: u32 = 0xe9a0;
pub const SETTLE: u32 = 0xeb90;
pub const FABRIC_DIVIDERS: [u32; 2] = [0x1371d0, 0x1371d8];
pub const FABRIC_DIVIDER_LOW: u32 = 0x8710_0001;
pub const FABRIC_DIVIDER_TRAINING: u32 = 0x8710_0202;
pub const CONTROLLER_SETUP: [(u32, u32, u32); 6] = [
    (0x9a0468, 0x39c4_0040, 0x39c0_1005),
    (0x9a0420, 0x143, 0x142),
    (0x9a0400, 0x171f, 0x1707),
    (0x9a0410, 0x3001_8507, 0x3001_8707),
    (0x9a0440, 0x22e4_ff40, 0x2244_4f40),
    (0x9a0444, 0x0466_443f, 0x0466_001f),
];
/// Four FBPA partition mode registers written in the stock GP104 transition.
/// The low byte is board-specific and is preserved across the clock switch.
pub const FBPA_MODE: [u32; 4] = [0x900050, 0x904050, 0x908050, 0x90c050];
const FBPA_MODE_NORMAL: u32 = 0xff10_1000;
const FBPA_MODE_LOW: u32 = 0xff10_0400;
const INVALID_STATE: NvStatus = NvStatus(0x40);

/// Host writes in the stock primary-VGA trace before the PMU clock sequence.
/// The final write to 0x9a0160 occurs after PMU setup, before the first low
/// clock request, so it is issued separately by `prepare_before_low_clock`.
pub const EARLY_CONTROLLER_SETUP: [(u32, u32); 8] = [
    (0x9a0000, 0x43),
    (0x9a0280, 0),
    (0x9a065c, 0x10),
    (0x9a070c, 0x4848),
    (0x9a065c, 0x20),
    (0x9a070c, 0x4848),
    (0x9a065c, 0),
    (0x9a0584, 0x0400_4000),
];

/// Recorded GP104 stock host writes before the low memory script. The
/// adapter replays them after entering the low memory training mode,
/// matching the stock trace. Each record is a
/// little-endian register/value pair. This
/// captures the ordered training sweep, including repeated writes to the
/// same address; sorting or deduplicating it changes the hardware sequence.
pub const STOCK_HOST_PRETRAINING: &[u8; 12_080] =
    include_bytes!("gp104_stock_host_pretraining.bin");

pub fn prepare_early_controller<S: RegisterIo>(io: &mut S) -> Result<(), NvStatus> {
    for &(register, value) in &EARLY_CONTROLLER_SETUP {
        io.write32(register, value)?;
    }
    Ok(())
}

pub fn prepare_before_low_clock<S: RegisterIo>(io: &mut S) -> Result<(), NvStatus> {
    io.write32(0x9a0160, 0x13)
}

pub fn replay_host_pretraining<S: RegisterIo>(io: &mut S) -> Result<(), NvStatus> {
    for pair in STOCK_HOST_PRETRAINING.as_chunks::<8>().0 {
        let register = crate::le::idx::u32(pair, 0);
        let value = crate::le::idx::u32(pair, 4);
        io.write32(register, value)?;
    }
    Ok(())
}

fn transition<S: RegisterIo>(io: &mut S, from: u32, to: u32) -> Result<(), NvStatus> {
    if io.read32(CONTROL)? != from {
        return Err(INVALID_STATE);
    }
    io.write32(CONTROL, to)?;
    if io.read32(CONTROL)? != to {
        return Err(INVALID_STATE);
    }
    Ok(())
}

pub fn enter_training<S: RegisterIo>(io: &mut S) -> Result<(), NvStatus> {
    if io.read32(SHADOW_MODE)? != 0x2000_0000
        || io.read32(SHADOW_CONTROL)? != 0x8710_0001
        || io.read32(CONTROL)? != NORMAL
    {
        return Err(INVALID_STATE);
    }
    io.write32(SHADOW_CONTROL, TRAINING)?;
    io.write32(SHADOW_MODE, 0x2000_0003)?;
    io.write32(SOURCE, 1)?;
    transition(io, NORMAL, TRAINING)?;
    io.write32(SWITCH, 0x0202_0011)?;
    io.write32(SWITCH, 0x0202_0010)?;
    io.write32(SWITCH, 0x0202_0012)?;
    io.write32(GATE, 0x1000_0000)?;
    if io.read32(SHADOW_CONTROL)? != TRAINING || io.read32(SHADOW_MODE)? != 0x2000_0003 {
        return Err(INVALID_STATE);
    }
    Ok(())
}

/// Apply the six direct memory-controller writes observed before stock's
/// first staged PMU memory sequence. The caller restores the original state
/// if a later training step fails.
pub fn prepare_controller<S: RegisterIo>(io: &mut S) -> Result<(), NvStatus> {
    for &(register, before, _) in &CONTROLLER_SETUP {
        if io.read32(register)? != before {
            return Err(INVALID_STATE);
        }
    }
    for &(register, _, after) in &CONTROLLER_SETUP {
        io.write32(register, after)?;
        if io.read32(register)? != after {
            return Err(INVALID_STATE);
        }
    }
    Ok(())
}

fn write_controller_profile<S: RegisterIo>(io: &mut S, low: bool) -> Result<(), NvStatus> {
    for &(register, normal, training) in &CONTROLLER_SETUP {
        let value = if low { training } else { normal };
        io.write32(register, value)?;
        if io.read32(register)? != value {
            return Err(INVALID_STATE);
        }
    }
    Ok(())
}

/// Stock repeats this profile after the low script and around the PLL script.
pub fn repeat_low_controller<S: RegisterIo>(io: &mut S) -> Result<(), NvStatus> {
    write_controller_profile(io, true)
}

/// Stock restores the controller profile after its PLL script.
pub fn restore_normal_controller<S: RegisterIo>(io: &mut S) -> Result<(), NvStatus> {
    write_controller_profile(io, false)
}

pub fn clock_branch_ready<S: RegisterIo>(io: &mut S) -> Result<(), NvStatus> {
    io.write32(0x137300, 0x2000_0103)
}

pub fn memory_pll_ready<S: RegisterIo>(io: &mut S) -> Result<(), NvStatus> {
    io.write32(0x132000, 0x1801_0000)?;
    clock_branch_ready(io)
}

fn set_fbpa_mode<S: RegisterIo>(io: &mut S, from: u32, to: u32) -> Result<(), NvStatus> {
    let mut previous = [0u32; FBPA_MODE.len()];
    for (old, &register) in previous.iter_mut().zip(&FBPA_MODE) {
        *old = io.read32(register)?;
        if *old & !0xff != from {
            return Err(INVALID_STATE);
        }
    }
    for (&register, &old) in FBPA_MODE.iter().zip(&previous) {
        let next = to | (old & 0xff);
        io.write32(register, next)?;
        if io.read32(register)? != next {
            return Err(INVALID_STATE);
        }
    }
    Ok(())
}

/// Stock selects this mode before entering the low memory training mode.
pub fn fbpa_low_mode<S: RegisterIo>(io: &mut S) -> Result<(), NvStatus> {
    set_fbpa_mode(io, FBPA_MODE_NORMAL, FBPA_MODE_LOW)
}

/// Stock reissues the low FBPA mode after later clock and voltage requests.
pub fn fbpa_repeat_low_mode<S: RegisterIo>(io: &mut S) -> Result<(), NvStatus> {
    set_fbpa_mode(io, FBPA_MODE_LOW, FBPA_MODE_LOW)
}

/// Stock restores this mode after the first post-PLL PG command.
pub fn fbpa_normal_mode<S: RegisterIo>(io: &mut S) -> Result<(), NvStatus> {
    set_fbpa_mode(io, FBPA_MODE_LOW, FBPA_MODE_NORMAL)
}

/// Stock programs both fabric dividers after its clock SET request and before
/// the high-memory PMU sequence on this GP104 card.
pub fn prepare_fabric_dividers<S: RegisterIo>(io: &mut S) -> Result<(), NvStatus> {
    for &register in &FABRIC_DIVIDERS {
        if io.read32(register)? != FABRIC_DIVIDER_LOW {
            return Err(INVALID_STATE);
        }
    }
    for &register in &FABRIC_DIVIDERS {
        io.write32(register, FABRIC_DIVIDER_TRAINING)?;
        if io.read32(register)? != FABRIC_DIVIDER_TRAINING {
            return Err(INVALID_STATE);
        }
    }
    Ok(())
}

pub fn leave_training<S: RegisterIo>(io: &mut S) -> Result<(), NvStatus> {
    transition(io, TRAINING, NORMAL)?;
    io.write32(GATE, 0)?;
    io.write32(SWITCH, 0x0202_0010)?;
    io.write32(SETTLE, 0xf25f_0000)?;
    io.write32(0xeb84, 0x0001_3101)?;
    io.write32(SWITCH, 0x0202_0011)?;
    io.write32(SWITCH, 0x0202_0015)?;
    io.write32(SOURCE, 0x11)?;
    io.write32(SHADOW_MODE, 0x3000_0003)
}
