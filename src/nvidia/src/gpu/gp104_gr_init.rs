//! GP104 host setup after Pascal GR noncontext initialization.
//!
//! These ordered register/value pairs are the 441 BAR0 writes after the
//! noncontext, topology, and exception writes in the stock GTX 1070 GR load
//! trace. They include the LTC clear sweep and GR clock-gating profiles.

use super::registers::RegisterAccess;

/// The 306 ordered GP104 noncontext rows observed before topology setup in
/// the stock GTX 1070 GR load trace.
pub const STOCK_NONCONTEXT: &[u8; 306 * 8] = include_bytes!("gp104_stock_nonctx.bin");
const STOCK_POST_GR: &[u8; 441 * 8] = include_bytes!("gp104_stock_post_gr.bin");

pub fn apply_stock_post_gr<I: RegisterAccess>(io: &mut I) -> Result<(), I::Error> {
    for row in STOCK_POST_GR.as_chunks::<8>().0 {
        io.write_reg(crate::le::idx::u32(row, 0), crate::le::idx::u32(row, 4))?;
    }
    Ok(())
}

/// GP104 stock host writes immediately before FECS method 9 saves the golden context.
pub fn prepare_golden_save<I: RegisterAccess>(io: &mut I) -> Result<(), I::Error> {
    io.write_reg(0x408804, 0x0400_0040)?;
    io.write_reg(0x409840, 3)
}

/// Units enabled in the stock GTX 1070 PMC readback immediately before the
/// first graphics-channel runlist, beyond the units present after Devinit.
pub fn enable_stock_pmc_units<I: RegisterAccess>(io: &mut I) -> Result<(), I::Error> {
    const STOCK_ADDITIONAL_UNITS: u32 = 0x1c6c_80c0;
    let enabled = io.read_reg(0x200)?;
    io.write_reg(0x200, enabled | STOCK_ADDITIONAL_UNITS)
}

pub fn gpc_register(gpc: usize, offset: u32) -> u32 {
    0x500000 + gpc as u32 * 0x8000 + offset
}

pub fn set_bits<I: RegisterAccess>(io: &mut I, register: u32, bits: u32) -> Result<(), I::Error> {
    let value = io.read_reg(register)?;
    io.write_reg(register, value | bits)
}

/// GP104 GR exception setup. The broadcast register order and repeated
/// per-GPC TPC exception register match the stock GTX 1070 GR load trace.
pub fn initialize_exceptions<I: RegisterAccess>(
    io: &mut I,
    gpcs: u8,
    tpcs: &[u8; 6],
    ppc_masks: &[[u8; 3]; 6],
    rops: u8,
) -> Result<(), I::Error> {
    for (register, value) in [
        (0x400100, u32::MAX),
        (0x40013c, u32::MAX),
        (0x400124, 2),
        (0x409c24, 0x000e_0002),
    ] {
        io.write_reg(register, value)?;
    }
    set_bits(io, 0x40584c, 1)?;

    for register in [0x404000, 0x404600, 0x408030, 0x406018, 0x404490] {
        io.write_reg(register, 0xc000_0000)?;
    }
    io.write_reg(0x407020, 0x4000_0000)?;
    io.write_reg(0x405840, 0xc000_0000)?;
    io.write_reg(0x405844, 0x00ff_ffff)?;
    set_bits(io, 0x419cc0, 8)?;
    for (gpc, count) in tpcs[..gpcs as usize].iter().enumerate() {
        for tpc in 0..u32::from(*count) {
            io.write_reg(gpc_register(gpc, 0x448c + tpc * 0x800), 0xc000_0000)?;
        }
    }
    for (gpc, masks) in ppc_masks[..gpcs as usize].iter().enumerate() {
        for (ppc, &mask) in masks[..3].iter().enumerate() {
            if mask != 0 {
                io.write_reg(gpc_register(gpc, 0x3038 + ppc as u32 * 0x200), 0xc000_0000)?;
            }
        }
    }
    for (gpc, count) in tpcs[..gpcs as usize].iter().enumerate() {
        for offset in [0x420, 0x900, 0x824, 0x1028] {
            io.write_reg(gpc_register(gpc, offset), 0xc000_0000)?;
        }
        for tpc in 0..u32::from(*count) {
            let base = gpc_register(gpc, 0x4000 + tpc * 0x800);
            for (register, value) in [
                (base + 0x508, u32::MAX),
                (base + 0x50c, u32::MAX),
                (base + 0x224, 0xc000_0000),
                (gpc_register(gpc, 0x084), 0xc000_0000),
                (base + 0x430, 0xc000_0000),
                (base + 0x64c, 0x105),
            ] {
                io.write_reg(register, value)?;
            }
        }
        io.write_reg(gpc_register(gpc, 0x2c90), u32::MAX)?;
        io.write_reg(gpc_register(gpc, 0x2c94), u32::MAX)?;
    }
    for rop in 0..u32::from(rops) {
        let base = 0x410000 + rop * 0x400;
        for (register, value) in [
            (base + 0x144, 0x4000_0000),
            (base + 0x070, 0x4000_0000),
            (base + 0x204, u32::MAX),
            (base + 0x208, u32::MAX),
        ] {
            io.write_reg(register, value)?;
        }
    }
    for register in [0x400108, 0x400138, 0x400118, 0x400130, 0x40011c, 0x400134] {
        io.write_reg(register, u32::MAX)?;
    }
    Ok(())
}
