// SPDX-License-Identifier: MIT

fn pack(value: u32, mask: u32, shift: u32) -> u32 {
    assert_eq!(value & mask, value);
    value << shift
}

macro_rules! field {
    ($value:expr, $mask:ident, $shift:ident) => {
        pack($value, $mask as u32, $shift as u32)
    };
}

fn maxwell_setter(address: u64, length: u32, wait: bool) -> u64 {
    assert_eq!(address % 4, 0);
    assert_eq!(length % 4, 0);

    let sync = if wait {
        NV_RS_ABI_A16F_WAIT as u32
    } else {
        NV_RS_ABI_A16F_PROCEED as u32
    };
    let lo = field!(
        address as u32 >> 2,
        NV_RS_ABI_A16F_GET_MASK,
        NV_RS_ABI_A16F_GET_SHIFT
    );
    let hi = field!(
        (address >> 32) as u32,
        NV_RS_ABI_A16F_GET_HI_MASK,
        NV_RS_ABI_A16F_GET_HI_SHIFT
    ) | field!(
        length >> 2,
        NV_RS_ABI_A16F_LENGTH_MASK,
        NV_RS_ABI_A16F_LENGTH_SHIFT
    ) | (NV_RS_ABI_A16F_KERNEL as u32)
        | sync;
    u64::from(lo) | (u64::from(hi) << 32)
}

fn volta_class_entry(address: u64, length: u32, wait: bool) -> u64 {
    let lo = field!(
        address as u32 >> 2,
        NV_RS_ABI_C36F_GET_MASK,
        NV_RS_ABI_C36F_GET_SHIFT
    );
    let hi = field!(
        (address >> 32) as u32,
        NV_RS_ABI_C36F_GET_HI_MASK,
        NV_RS_ABI_C36F_GET_HI_SHIFT
    ) | field!(
        length >> 2,
        NV_RS_ABI_C36F_LENGTH_MASK,
        NV_RS_ABI_C36F_LENGTH_SHIFT
    ) | (NV_RS_ABI_C36F_KERNEL as u32)
        | field!(
            u32::from(wait),
            NV_RS_ABI_C36F_SYNC_MASK,
            NV_RS_ABI_C36F_SYNC_SHIFT
        );
    u64::from(lo) | (u64::from(hi) << 32)
}

fn main() {
    assert_eq!(NV_RS_ABI_C36F_KERNEL, 1 << 8);
    for address in [0, 4, 0x105000, 0x1234567800, 0xffff000000] {
        for length in [4, 8, 48, 4096, 65536] {
            for wait in [false, true] {
                let result = maxwell_setter(address, length, wait);
                assert_eq!(result, volta_class_entry(address, length, wait));
                println!("({address},{length},{wait},{result}),");
            }
        }
    }
}
