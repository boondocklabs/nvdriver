//! Independent reproduction of the stock UVM host GPFIFO packing formulas.
#![allow(non_camel_case_types)]

include!(env!("NV_RS_GPFIFO_BINDINGS"));

type Field = (u32, u32);

struct Layout {
    get: Field,
    get_high: Field,
    length: Field,
    sync: Field,
    privilege: u32,
}

const LAYOUTS: [Layout; 3] = [
    Layout {
        get: (A16F_GET_LO, A16F_GET_HI),
        get_high: (A16F_ADDR_HIGH_LO, A16F_ADDR_HIGH_HI),
        length: (A16F_LENGTH_LO, A16F_LENGTH_HI),
        sync: (A16F_SYNC_LO, A16F_SYNC_HI),
        privilege: pack_field((A16F_PRIV_LO, A16F_PRIV_HI), A16F_PRIV_KERNEL),
    },
    Layout {
        get: (C46F_GET_LO, C46F_GET_HI),
        get_high: (C46F_ADDR_HIGH_LO, C46F_ADDR_HIGH_HI),
        length: (C46F_LENGTH_LO, C46F_LENGTH_HI),
        sync: (C46F_SYNC_LO, C46F_SYNC_HI),
        privilege: 0,
    },
    Layout {
        get: (C86F_GET_LO, C86F_GET_HI),
        get_high: (C86F_ADDR_HIGH_LO, C86F_ADDR_HIGH_HI),
        length: (C86F_LENGTH_LO, C86F_LENGTH_HI),
        sync: (C86F_SYNC_LO, C86F_SYNC_HI),
        privilege: 0,
    },
];

const fn pack_field((low, high): Field, value: u32) -> u32 {
    let mask = u32::MAX >> (31 - (high - low));
    (value & mask) << low
}

fn pack(layout: &Layout, address: u64, bytes: u32, wait: bool) -> u64 {
    let low = pack_field(layout.get, address as u32 >> 2);
    let high = pack_field(layout.get_high, (address >> 32) as u32)
        | pack_field(layout.length, bytes >> 2)
        | pack_field(layout.sync, u32::from(wait))
        | layout.privilege;
    u64::from(low) | (u64::from(high) << 32)
}

fn main() {
    for (mode, layout) in LAYOUTS.iter().enumerate() {
        for address in [0, 4, 0x1234567800, 0x100000000, 0xffff000000] {
            let address = address + if mode == 2 { 1 << 44 } else { 0 };
            for bytes in [4, 8, 4096, 65536] {
                for wait in [false, true] {
                    let entry = pack(layout, address, bytes, wait);
                    println!("({mode},0x{address:x},{bytes},{wait},0x{entry:x}),");
                }
            }
        }
    }
}
