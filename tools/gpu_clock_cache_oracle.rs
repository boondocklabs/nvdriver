//! Transcription of the inferred _nv020153rm base-level cache prefix.

const INITIAL_ADDRESSES: [u32; 74] = [
    0x9a3c90, 0x9a3c98, 0x132180, 0x132860, 0x132800, 0x132804, 0x132810, 0x132844, 0x132854,
    0x137310, 0x137300, 0x1371d0, 0x137160, 0x137140, 0x137120, 0x1372c8, 0x1371c8, 0x137270,
    0x137180, 0x137284, 0x137194, 0x13714c, 0x13712c, 0x137060, 0x137064, 0x137070, 0x137280,
    0x137190, 0x137334, 0x137324, 0x137100, 0x137110, 0x13726c, 0x13717c, 0x13715c, 0x13713c,
    0x1370e0, 0x1370e4, 0x1370f0, 0x13727c, 0x13718c, 0x1371d8, 0x137168, 0x137258, 0x137148,
    0x137128, 0x137040, 0x137044, 0x137050, 0x1372cc, 0x1371cc, 0xeac4, 0xeac0, 0xebc4, 0xe9e0,
    0xe9a0, 0xeb80, 0xeb8c, 0xeb84, 0xeb90, 0xe8c0, 0xe800, 0xe804, 0xe820, 0xe824, 0xe8d0,
    0x137478, 0x137474, 0x13743c, 0x137440, 0x137438, 0x137434, 0x8d214, 0x8d218,
];

fn apply_cache_prefix(
    records: &mut [[u32; 4]; 130],
    engine_mask: u64,
    partition_mask: Result<u32, u32>,
) -> u32 {
    for (index, address) in (0..66).chain(67..75).zip(INITIAL_ADDRESSES) {
        records[index][0] = address;
        if index < 66 {
            records[index][3] &= !0xff00;
        }
    }
    match partition_mask {
        Ok(mask) => {
            // The original bit ladder finds the first set bit, with zero for an empty mask.
            let partition = if mask == 0 { 0 } else { mask.trailing_zeros() };
            let engine = if engine_mask == 0 {
                0
            } else {
                engine_mask.trailing_zeros()
            };
            records[2][0] = 0x130080 + partition * 0x100;
            records[0][0] = 0x903c90 + engine * 0x4000;
            records[1][0] = 0x903c98 + engine * 0x4000;
            0
        }
        Err(_) => 1,
    }
}

fn mix(hash: &mut u64, value: u32) {
    for byte in value.to_le_bytes() {
        *hash ^= u64::from(byte);
        *hash = hash.wrapping_mul(1099511628211);
    }
}

fn main() {
    let mut cases = 0;
    let mut digest = 14695981039346656037;
    let engine_masks = [0u64]
        .into_iter()
        .chain((0..64).map(|bit| 1 << bit))
        .chain([u64::MAX]);
    let partition_masks = [0u32]
        .into_iter()
        .chain((0..32).map(|bit| 1 << bit))
        .chain([u32::MAX]);
    for (engine_index, engine) in engine_masks.enumerate() {
        for (partition_index, partition) in partition_masks.clone().enumerate() {
            for (failure, query) in [Ok(partition), Err(0x51)].into_iter().enumerate() {
                let seed = (engine_index * 131 + partition_index * 7 + failure) as u32;
                let mut records = core::array::from_fn(|index| {
                    let i = index as u32;
                    [
                        0x50000000 + i,
                        0x23456789 ^ seed ^ i,
                        0x87654321 ^ i,
                        0x89abcdef ^ (seed << 16) ^ i,
                    ]
                });
                mix(&mut digest, apply_cache_prefix(&mut records, engine, query));
                for record in records {
                    for word in record {
                        mix(&mut digest, word);
                    }
                }
                cases += 1;
            }
        }
    }
    println!("{cases} {digest:016x}");
}
