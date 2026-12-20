//! Read-only GP104 memory clock source and PLL state.
//!
//! The Selkirk GTX 1070 reads `0x1373f4 = 0x11` after devinit and under
//! compute load. A fresh stock driver trace reads `0x11` after firmware
//! initialization, `0x111` after its first low-rate PERF and GPC clock requests, then
//! `0x1111` at P0 and `0x12` under P2 compute load. The low
//! selector chooses one of two PLLs; the other fields must also be preserved
//! when comparing these states. Uploading the stock P-state groups and
//! replaying stock CLK_LOAD controller requests did not change Selkirk's
//! `0x11` selector. This module does not write memory clock registers.

use super::registers::RegisterIo;
use nv_rs_abi::NvStatus;

pub const MEMORY_SOURCE_SELECT: u32 = 0x1373f4;
pub const MEMORY_PLL_A: u32 = 0x132020;
pub const MEMORY_PLL_B: u32 = 0x132000;
const CRYSTAL_SELECT: u32 = 0x101000;
const MEMORY_PLL_A_SOURCE: u32 = 0x137320;
const INVALID_STATE: NvStatus = NvStatus(0x40);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MemoryClockState {
    pub selector: u32,
    pub selected_pll: u32,
    pub control: u32,
    pub coefficient: u32,
    pub fractional: u32,
}

/// Snapshot the active memory source. A selector other than 1 or 2 has no
/// verified PLL interpretation in the stock GTX 1070 capture.
pub fn read<S: RegisterIo>(io: &mut S) -> Result<MemoryClockState, NvStatus> {
    let selector = io.read32(MEMORY_SOURCE_SELECT)?;
    let selected_pll = match selector & 0xf {
        1 => MEMORY_PLL_A,
        2 => MEMORY_PLL_B,
        _ => return Err(NvStatus::NOT_SUPPORTED),
    };
    Ok(MemoryClockState {
        selector,
        selected_pll,
        control: io.read32(selected_pll)?,
        coefficient: io.read32(selected_pll + 4)?,
        fractional: io.read32(selected_pll + 0x10)?,
    })
}

/// Read the selected GP104 memory PLL in kHz. The parent path here is the
/// crystal source observed on the GTX 1070 in the stock and Selkirk captures.
/// Other source modes need their own verified divider interpretation.
pub fn effective_khz<S: RegisterIo>(io: &mut S) -> Result<u32, NvStatus> {
    let selected = read(io)?;
    let source = io.read32(MEMORY_PLL_A_SOURCE)?;
    if source & 3 != 0 {
        return Err(NvStatus::NOT_SUPPORTED);
    }
    let crystal = if io.read32(CRYSTAL_SELECT)? & 0x40 == 0 {
        27_000
    } else {
        25_000
    };
    let parent = if source & 0x0003_0000 == 0x0003_0000 {
        108_000
    } else {
        crystal
    };
    let (a_control, a_coefficient, a_fractional) = if selected.selected_pll == MEMORY_PLL_A {
        (selected.control, selected.coefficient, selected.fractional)
    } else {
        (
            io.read32(MEMORY_PLL_A)?,
            io.read32(MEMORY_PLL_A + 4)?,
            io.read32(MEMORY_PLL_A + 0x10)?,
        )
    };
    let a_khz = pll_khz(
        parent,
        a_control,
        a_coefficient,
        a_fractional >> 16,
        (a_coefficient >> 16) & 0x3f,
    )?;
    if selected.selected_pll == MEMORY_PLL_A {
        return Ok(a_khz);
    }
    let b_divider = if selected.coefficient & 0x1000_0000 != 0 {
        2
    } else {
        1
    };
    pll_khz(
        a_khz,
        selected.control,
        selected.coefficient,
        0xf000,
        b_divider,
    )
}

fn pll_khz(
    parent: u32,
    control: u32,
    coefficient: u32,
    fractional: u32,
    divider: u32,
) -> Result<u32, NvStatus> {
    let numerator = (coefficient >> 8) & 0xff;
    let multiplier = coefficient & 0xff;
    let divider = divider.max(1);
    if control & 1 == 0 || multiplier == 0 {
        return Err(INVALID_STATE);
    }
    // The fractional accumulator wraps at 16 bits, as in Nouveau's GP104
    // clock reader. In particular, 0xf000 + 0x1000 wraps to zero.
    let fraction = (fractional as u16).wrapping_add(0x1000);
    let khz = u64::from(parent) * u64::from(numerator)
        + ((u64::from(fraction) * u64::from(parent)) >> 13);
    Ok((khz / u64::from(multiplier * divider)) as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Registers {
        selector: u32,
        pll: u32,
        coef: u32,
        frac: u32,
    }

    impl RegisterIo for Registers {
        fn read32(&mut self, offset: u32) -> Result<u32, NvStatus> {
            Ok(match offset {
                MEMORY_SOURCE_SELECT => self.selector,
                MEMORY_PLL_A | MEMORY_PLL_B => self.pll,
                x if x == MEMORY_PLL_A + 4 || x == MEMORY_PLL_B + 4 => self.coef,
                x if x == MEMORY_PLL_A + 0x10 || x == MEMORY_PLL_B + 0x10 => self.frac,
                _ => return Err(NvStatus::INVALID_ARGUMENT),
            })
        }

        fn write32(&mut self, _: u32, _: u32) -> Result<(), NvStatus> {
            panic!("read-only clock snapshot must not write")
        }
    }

    #[test]
    fn captured_gtx1070_states_select_distinct_plls() {
        for (selector, pll, control, coef, frac) in [
            (0x11, MEMORY_PLL_A, 0x20030001, 0x00043b01, 0x10000006),
            (0x1111, MEMORY_PLL_A, 0x20030001, 0x00043b01, 0x10000006),
            (0x12, MEMORY_PLL_B, 0x98030001, 0x00010d01, 0xbadf5040),
        ] {
            let actual = read(&mut Registers {
                selector,
                pll: control,
                coef,
                frac,
            })
            .unwrap();
            assert_eq!(actual.selector, selector);
            assert_eq!(actual.selected_pll, pll);
            assert_eq!(actual.control, control);
            assert_eq!(actual.coefficient, coef);
            assert_eq!(actual.fractional, frac);
        }
    }

    #[test]
    fn unknown_source_is_not_interpreted() {
        let mut registers = Registers {
            selector: 0,
            pll: 0,
            coef: 0,
            frac: 0,
        };
        assert_eq!(read(&mut registers), Err(NvStatus::NOT_SUPPORTED));
    }

    struct CapturedClock {
        high: bool,
    }

    impl RegisterIo for CapturedClock {
        fn read32(&mut self, offset: u32) -> Result<u32, NvStatus> {
            Ok(match offset {
                MEMORY_SOURCE_SELECT => {
                    if self.high {
                        0x12
                    } else {
                        0x11
                    }
                }
                MEMORY_PLL_A => 0x2003_0001,
                x if x == MEMORY_PLL_A + 4 => {
                    if self.high {
                        0x0005_3401
                    } else {
                        0x0004_3b01
                    }
                }
                x if x == MEMORY_PLL_A + 0x10 => {
                    if self.high {
                        0x1000_0004
                    } else {
                        0x1000_0006
                    }
                }
                MEMORY_PLL_B => 0x9803_0001,
                x if x == MEMORY_PLL_B + 4 => 0x0001_0e01,
                x if x == MEMORY_PLL_B + 0x10 => 0xbadf_5040,
                MEMORY_PLL_A_SOURCE | CRYSTAL_SELECT => 0,
                _ => return Err(NvStatus::INVALID_ARGUMENT),
            })
        }

        fn write32(&mut self, _: u32, _: u32) -> Result<(), NvStatus> {
            panic!("clock measurement must not write")
        }
    }

    #[test]
    fn stock_gtx1070_low_and_p2_plls_have_distinct_effective_rates() {
        assert_eq!(
            effective_khz(&mut CapturedClock { high: false }),
            Ok(405_000)
        );
        assert_eq!(
            effective_khz(&mut CapturedClock { high: true }),
            Ok(4_006_800)
        );
    }
}
