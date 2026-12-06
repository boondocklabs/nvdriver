// SPDX-License-Identifier: MIT

fn field(value: u32, mask: u32, shift: u32) -> u32 {
    (value & mask) << shift
}

fn push(words: &mut Vec<u32>, methods: [u32; 4]) {
    let header = NV_RS_ABI_INC_METHOD as u32
        | field(
            NV_RS_ABI_MEM_OP_A as u32 >> 2,
            NV_RS_ABI_METHOD_ADDRESS_MASK as u32,
            NV_RS_ABI_METHOD_ADDRESS_SHIFT as u32,
        )
        | field(
            4,
            NV_RS_ABI_METHOD_COUNT_MASK as u32,
            NV_RS_ABI_METHOD_COUNT_SHIFT as u32,
        );
    words.push(header);
    words.extend(methods);
}

fn membar(words: &mut Vec<u32>, system: bool) {
    let method = if system {
        NV_RS_ABI_SYS_MEMBAR as u32
    } else {
        NV_RS_ABI_GPU_MEMBAR as u32
    };
    push(words, [0, 0, method, NV_RS_ABI_MEMBAR as u32]);
}

fn invalidate(address: u64, aperture: u32, depth: u32, barrier: u32, hshub: u32) -> Vec<u32> {
    assert_eq!(address & 0xfff, 0);
    let page = address >> 12;
    let low = field(
        page as u32,
        NV_RS_ABI_PDB_LOW_MASK as u32,
        NV_RS_ABI_PDB_LOW_SHIFT as u32,
    );
    let high = field(
        (page >> NV_RS_ABI_PDB_LOW_WIDTH) as u32,
        NV_RS_ABI_PDB_HIGH_MASK as u32,
        NV_RS_ABI_PDB_HIGH_SHIFT as u32,
    );
    let max_level = NV_RS_ABI_MAX_LEVEL as u32;
    assert!(depth < max_level);
    let level = field(
        max_level - depth,
        NV_RS_ABI_LEVEL_MASK as u32,
        NV_RS_ABI_LEVEL_SHIFT as u32,
    );
    let pdb = match aperture {
        0 => NV_RS_ABI_VIDEO_PDB as u32,
        1 => NV_RS_ABI_COHERENT_PDB as u32,
        _ => unreachable!(),
    };
    let ack = if barrier == 0 {
        0
    } else {
        NV_RS_ABI_GLOBAL_ACK as u32
    };
    let mut words = Vec::new();
    push(
        &mut words,
        [
            NV_RS_ABI_DISABLE_SYSMEMBAR as u32,
            0,
            NV_RS_ABI_ONE_PDB as u32
                | NV_RS_ABI_ENABLE_GPC as u32
                | NV_RS_ABI_NO_REPLAY as u32
                | low
                | level
                | pdb
                | ack,
            NV_RS_ABI_INVALIDATE as u32 | high,
        ],
    );

    if barrier != 0 {
        for _ in 0..hshub {
            membar(&mut words, false);
        }
        membar(&mut words, barrier == 2);
    }
    words
}

fn main() {
    for address in [0, 4096, 0x12345000, 0x12345678000, 0x7fffffffffff000] {
        for aperture in 0..2 {
            for depth in 0..5 {
                for barrier in 0..3 {
                    for hshub in 0..3 {
                        print!("{address} {aperture} {depth} {barrier} {hshub}");
                        for word in invalidate(address, aperture, depth, barrier, hshub) {
                            print!(" {word}");
                        }
                        println!();
                    }
                }
            }
        }
    }
}
