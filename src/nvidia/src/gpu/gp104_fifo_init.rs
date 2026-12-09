//! GP104 host PFIFO reset before publishing the first graphics channel.

use super::registers::RegisterAccess;

const RUNLISTS: [u32; 9] = [0, 0, 0, 5, 1, 3, 2, 4, 6];
const UNBLOCK: [u32; 9] = [0, 0, 0, 5, 1, 3, 2, 4, 6];

/// Replay the stock GTX 1070 host FIFO and PBDMA setup, using a caller-owned
/// VRAM page for empty runlist submissions. Returns false if a runlist preempt
/// remains pending. `empty_page` must be 4 KiB aligned and GPU accessible.
pub fn reset_before_gr<I: RegisterAccess>(io: &mut I, empty_page: u64) -> Result<bool, I::Error> {
    if empty_page & 0xfff != 0 || empty_page >> 44 != 0 {
        return Ok(false);
    }
    for (register, value) in [
        (0x2528, 0x8000_0000),
        (0x2100, u32::MAX),
        (0x2140, 0x7fff_ffff),
    ] {
        io.write_reg(register, value)?;
    }
    for unit in 0..4 {
        let base = 0x40000 + unit * 0x2000;
        let pbdma = io.read_reg(base + 0x13c)?;
        io.write_reg(base + 0x13c, pbdma & !0x800)?;
        for (register, value) in [
            (base + 0x108, u32::MAX),
            (base + 0x10c, 0xffff_f7ff),
            (base + 0x148, u32::MAX),
            (base + 0x14c, u32::MAX),
        ] {
            io.write_reg(register, value)?;
        }
    }
    for (register, value) in [(0x2258, 0x30), (0x26a4, 0xc242), (0x26ac, 0x40)] {
        io.write_reg(register, value)?;
    }
    let mut blocked = io.read_reg(0x2630)?;
    for runlist in RUNLISTS {
        let bit = 1 << runlist;
        blocked |= bit;
        io.write_reg(0x2630, blocked)?;
        for _ in 0..2 {
            io.write_reg(0x2270, (empty_page >> 12) as u32)?;
            io.write_reg(0x2274, runlist << 20)?;
        }
        io.write_reg(0x2638, bit)?;
        let mut cleared = false;
        for _ in 0..10_000 {
            if io.read_reg(0x2638)? & bit == 0 {
                cleared = true;
                break;
            }
        }
        if !cleared {
            return Ok(false);
        }
    }
    io.write_reg(0x2a0c, 0x803f_ffff)?;
    for runlist in UNBLOCK {
        blocked &= !(1 << runlist);
        io.write_reg(0x2630, blocked)?;
    }
    io.write_reg(0x2a04, 0x800f_4240)?;
    io.write_reg(0x2a0c, u32::MAX)?;
    for unit in 0..4 {
        io.write_reg(0x4012c + unit * 0x2000, 0xffff)?;
    }
    for unit in 0..4 {
        io.write_reg(0x4012c + unit * 0x2000, 0x000f_4240)?;
    }
    Ok(true)
}

/// Acknowledge the runlist event after publishing the graphics channel.
/// Stock reads the PFIFO mask before clearing the pending runlist bits.
pub fn acknowledge_runlist_event<I: RegisterAccess>(io: &mut I) -> Result<u32, I::Error> {
    let _ = io.read_reg(0x2140)?;
    let pending = io.read_reg(0x2a00)?;
    io.write_reg(0x2a00, pending)?;
    let _ = io.read_reg(0x2100)?;
    Ok(pending)
}

/// Clear PBDMA engine-reset notifications left by runlist preemption. Other
/// PBDMA causes are left pending for the caller to diagnose.
pub fn service_pbdma_resets<I: RegisterAccess>(io: &mut I) -> Result<bool, I::Error> {
    let units = io.read_reg(0x25a0)?;
    if units >> 12 != 0 {
        return Ok(false);
    }
    for unit in 0..12 {
        let bit = 1 << unit;
        if units & bit == 0 {
            continue;
        }
        let base = 0x40000 + unit * 0x2000;
        let pending = io.read_reg(base + 0x108)?;
        if pending != 0x0100_0000 {
            return Ok(false);
        }
        io.write_reg(base + 0xc0, 0x8060_0008)?;
        io.write_reg(base + 0x108, pending)?;
        io.write_reg(0x25a0, bit)?;
    }
    Ok(true)
}
