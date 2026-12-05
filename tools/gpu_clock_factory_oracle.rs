//! Transcription of the inferred _nv020155rm clock factory path with
//! _nv020198rm domain selection and _nv021074rm pool reset.

const LEVELS: usize = 8;
const SLOTS: usize = 37;
// Index by registry bit to obtain the corresponding clock-domain slot.
const DOMAIN: [usize; 32] = [
    1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 21, 14, 15, 16, 17, 18, 19, 20, 26, 22, 23, 24, 25,
    31, 32, 33, 34, 35, 36,
];

struct Pool {
    present: bool,
    depth: usize,
    records: [[u32; 4]; 130],
    bookkeeping: [u64; 2],
    populated: [[bool; SLOTS]; LEVELS],
    flags: [u8; LEVELS * SLOTS],
}

impl Pool {
    fn new(seed: u32) -> Self {
        Self {
            present: false,
            depth: 0,
            records: core::array::from_fn(|index| {
                let i = index as u32;
                [
                    if i % 4 == seed & 3 { 0 } else { 0x10203040 + i },
                    0x23456789 + i,
                    0x87654321 ^ i,
                    0x89abcdef ^ (seed << 8) ^ i,
                ]
            }),
            bookkeeping: [0x1122334455667788, 0xaabbccddeeff0011],
            populated: [[false; SLOTS]; LEVELS],
            flags: core::array::from_fn(|i| 0xa5 ^ (i as u32 * 3 + seed) as u8),
        }
    }

    fn populate(&mut self, level: usize, seed: u32) {
        for (slot, populated) in self.populated[level].iter_mut().enumerate() {
            let node = (level * SLOTS + slot) as u32;
            *populated = seed == 0 || (node * 13 + seed * 7) % 5 < 2;
        }
    }

    fn reset(&mut self, digest: &mut u64) {
        for record in &mut self.records {
            if record[0] != 0 {
                record[3] = record[3] & !0xff | 1;
            }
        }
        for level in (0..self.depth).rev() {
            for (slot, &populated) in self.populated[level].iter().enumerate() {
                if populated {
                    let node = level * SLOTS + slot;
                    mix(digest, node as u32 + 1);
                    self.flags[node] &= !1;
                }
            }
        }
        self.depth = 1;
        self.bookkeeping = [0; 2];
    }

    fn build(
        &mut self,
        parent_allows_domain: bool,
        supported: u64,
        lookup: impl FnOnce(u32) -> bool,
        read_registry: impl FnOnce(&str) -> Result<u32, u32>,
        mut build_level: impl FnMut(&mut Self, usize, usize, usize),
        digest: &mut u64,
    ) {
        if !self.present {
            assert!(lookup(0x200));
            for level in 0..LEVELS {
                let base = 0x910 + level * 0x5370;
                let previous = if level == 0 { 0 } else { base - 0x5370 };
                build_level(self, level, base, previous);
            }
            let mut mask = read_registry("RmClk2Enable").unwrap_or(u32::MAX);
            if !parent_allows_domain {
                mask &= !0x40;
            }
            for (bit, &slot) in DOMAIN.iter().enumerate() {
                if mask & (1 << bit) == 0 && supported & (1 << slot) == 0 {
                    for populated in &mut self.populated {
                        populated[slot] = false;
                    }
                }
            }
            self.depth = LEVELS;
            self.present = true;
        }
        self.reset(digest);
    }

    fn mix_state(&self, digest: &mut u64) {
        mix(digest, u32::from(self.present));
        mix(digest, self.depth as u32);
        for record in self.records {
            for word in record {
                mix(digest, word);
            }
        }
        for (i, &flag) in self.flags.iter().enumerate() {
            mix(digest, u32::from(flag));
            let node = if self.populated[i / SLOTS][i % SLOTS] {
                i as u32 + 1
            } else {
                0
            };
            mix(digest, node);
        }
        for value in self.bookkeeping {
            mix(digest, value as u32);
            mix(digest, (value >> 32) as u32);
        }
    }
}

fn mix(hash: &mut u64, value: u32) {
    for byte in value.to_le_bytes() {
        *hash ^= u64::from(byte);
        *hash = hash.wrapping_mul(1099511628211);
    }
}

fn main() {
    let mut digest = 14695981039346656037;
    let mut cases = 0;
    for present in [false, true] {
        for parent_mode in 0..3 {
            for registry_fail in [false, true] {
                for seed in 0u32..128 {
                    let mut pool = Pool::new(seed);
                    if present {
                        for level in 0..LEVELS {
                            pool.populate(level, seed);
                        }
                        pool.depth = seed as usize % (LEVELS + 1);
                        pool.present = true;
                    }
                    let mut lookups = 0;
                    let mut reads = 0;
                    let mut builds = 0;
                    let supported = (u64::from(seed * 0x12345) << 17) ^ 0x0000000123456789;
                    pool.build(
                        parent_mode == 1,
                        supported,
                        |kind| {
                            lookups += 1;
                            [(1, false), (0x200, true)]
                                .into_iter()
                                .find(|&(id, _)| id == kind)
                                .is_some_and(|(_, found)| found)
                        },
                        |name| {
                            assert_eq!(name, "RmClk2Enable");
                            reads += 1;
                            if registry_fail {
                                Err(0x51)
                            } else {
                                Ok(seed.wrapping_mul(0x9e3779b9) ^ 0xa5a55a5a)
                            }
                        },
                        |pool, level, base, previous| {
                            assert_eq!(level, builds);
                            assert_eq!(base, 0x910 + level * 0x5370);
                            assert_eq!(previous, if level == 0 { 0 } else { base - 0x5370 });
                            builds += 1;
                            pool.populate(level, seed);
                        },
                        &mut digest,
                    );
                    for count in [lookups, reads, builds as u32] {
                        mix(&mut digest, count);
                    }
                    pool.mix_state(&mut digest);
                    cases += 1;
                }
            }
        }
    }
    println!("{cases} {digest:016x}");
}
