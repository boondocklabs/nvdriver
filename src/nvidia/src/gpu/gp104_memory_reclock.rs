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
const INVALID_STATE: NvStatus = NvStatus(0x40);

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
    io.write32(SOURCE, 0)?;
    transition(io, NORMAL, TRAINING)?;
    io.write32(SWITCH, 0x0202_0011)?;
    io.write32(SWITCH, 0x0202_0010)?;
    io.write32(SWITCH, 0x0202_0012)?;
    io.write32(GATE, 0x1000_0000)?;
    if io.read32(SHADOW_CONTROL)? != TRAINING
        || io.read32(SHADOW_MODE)? != 0x2000_0003
    {
        return Err(INVALID_STATE);
    }
    Ok(())
}

pub fn leave_training<S: RegisterIo>(io: &mut S) -> Result<(), NvStatus> {
    transition(io, TRAINING, NORMAL)?;
    io.write32(GATE, 0)?;
    io.write32(SWITCH, 0x0202_0010)?;
    io.write32(SETTLE, 0xf25f_0000)
}
