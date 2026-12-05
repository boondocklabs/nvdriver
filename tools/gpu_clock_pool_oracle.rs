//! Transcription of the inferred _nv021074rm, _nv021109rm and _nv021101rm
//! clock-pool reset bodies using synthetic pools and a replacement callback.

const LEVELS: usize = 8;
const SLOTS: usize = 37;
const NODES_PER_POOL: usize = LEVELS * SLOTS;

struct Pool {
    depth: usize,
    records: [[u32; 4]; 130],
    bookkeeping: [u64; 2],
    nodes: [Option<usize>; NODES_PER_POOL],
}

impl Pool {
    fn new(index: usize, depth: usize, seed: usize) -> Self {
        let tag = (seed * 2 + index) as u64;
        Self {
            depth: if index == 0 { depth } else { (depth + 3) % 9 },
            records: core::array::from_fn(|i| {
                let key = if i % 4 == seed & 3 { 0 } else { 0x10203040 + i };
                [
                    key as u32,
                    0x23456789 + i as u32,
                    0x87654321 ^ i as u32,
                    0x89abcdef ^ ((seed as u32) << 8) ^ i as u32,
                ]
            }),
            bookkeeping: [0x1122334400000000 | tag, 0xaabbccdd00000000 | tag],
            nodes: core::array::from_fn(|i| {
                (seed == 0 || (i * 13 + seed * 7 + index) % 5 < 2)
                    .then_some(index * NODES_PER_POOL + i)
            }),
        }
    }
}

struct Fixture {
    pools: [Pool; 2],
    flags: [u8; NODES_PER_POOL * 2],
    current: usize,
    calls: u32,
    replace: bool,
}

impl Fixture {
    fn new(replace: bool, depth: usize, seed: usize) -> Self {
        Self {
            pools: core::array::from_fn(|index| Pool::new(index, depth, seed)),
            flags: core::array::from_fn(|index| 0xa5 ^ (index * 3 + seed) as u8),
            current: 0,
            calls: 0,
            replace,
        }
    }

    fn record_callback(&mut self, node: usize, hash: &mut u64) {
        mix(hash, node as u32 + 1);
        if self.calls == 0 && self.replace {
            self.current = 1;
        }
        self.calls += 1;
    }

    fn reset(&mut self, hash: &mut u64) {
        for record in &mut self.pools[self.current].records {
            if record[0] != 0 {
                record[3] = (record[3] & !0xff) | 1;
            }
        }

        let depth = self.pools[self.current].depth;
        for level in (0..depth).rev() {
            for slot in 0..SLOTS {
                // Reload the owner after each callback. The node just visited
                // belongs to the original pool even when its callback replaced it.
                if let Some(node) = self.pools[self.current].nodes[level * SLOTS + slot] {
                    self.record_callback(node, hash);
                    self.flags[node] &= !1;
                }
            }
        }
        self.pools[self.current].depth = 1;
        self.pools[self.current].bookkeeping = [0; 2];
    }

    fn mix_state(&self, hash: &mut u64) {
        mix(hash, self.calls);
        mix(hash, self.current as u32 + 1);
        for pool in &self.pools {
            mix(hash, pool.depth as u32);
            for record in &pool.records {
                for &word in record {
                    mix(hash, word);
                }
            }
            for value in pool.bookkeeping {
                mix(hash, value as u32);
                mix(hash, (value >> 32) as u32);
            }
        }
        for flag in self.flags {
            mix(hash, u32::from(flag));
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
    let mut cases = 0;
    let mut digest = 14695981039346656037;
    for replace in [false, true] {
        for depth in 0..=LEVELS {
            for seed in 0..32 {
                let mut fixture = Fixture::new(replace, depth, seed);
                fixture.reset(&mut digest);
                fixture.mix_state(&mut digest);
                cases += 1;
            }
        }
    }
    println!("{cases} {digest:016x}");
}
