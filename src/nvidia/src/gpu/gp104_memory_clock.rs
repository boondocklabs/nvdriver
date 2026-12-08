//! Read-only GP104 memory clock source and PLL state.
//!
//! The Selkirk GTX 1070 reads `0x1373f4 = 0x11` after devinit and under
//! compute load. A fresh stock driver trace reads `0x11` after firmware
//! initialization, `0x111` after its first low-rate PERF and GPC clock requests, then
//! `0x1111` at P0 and `0x12` under P2 compute load. The low
//! selector chooses one of two PLLs; the other fields must also be preserved
//! when comparing these states. Uploading the stock P-state groups and
//! replaying stock CLK_LOAD controller requests did not change Selkirk's
//! `0x11` selector. This module does not write memory clock registers or
//! infer an NVML frequency from a single PLL coefficient.

use super::registers::RegisterIo;
use nv_rs_abi::NvStatus;

pub const MEMORY_SOURCE_SELECT: u32 = 0x1373f4;
pub const MEMORY_PLL_A: u32 = 0x132020;
pub const MEMORY_PLL_B: u32 = 0x132000;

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
}
