//! Synthetic clock-object deactivation oracle transcribed from the inferred
//! _nv021079rm–_nv021096rm methods. The image keeps overlapping fields at their
//! original offsets. Pointer identities and callbacks are modeled as tokens.

const TEMPLATE: u64 = 1;
const NO_OP: u64 = 1;
const PARENT: u64 = 1;
const LIST_A: u64 = 1;
const LIST_B: u64 = 2;

struct Image([u8; 0x120]);

impl Image {
    fn read<const N: usize>(&self, offset: usize) -> [u8; N] {
        self.0[offset..offset + N].try_into().unwrap()
    }

    fn u16(&self, offset: usize) -> u16 {
        u16::from_le_bytes(self.read(offset))
    }

    fn u32(&self, offset: usize) -> u32 {
        u32::from_le_bytes(self.read(offset))
    }

    fn u64(&self, offset: usize) -> u64 {
        u64::from_le_bytes(self.read(offset))
    }

    fn put(&mut self, offset: usize, bytes: impl AsRef<[u8]>) {
        let bytes = bytes.as_ref();
        self.0[offset..offset + bytes.len()].copy_from_slice(bytes);
    }
}

#[derive(Clone, Copy)]
enum Method {
    Base,
    ReverseList,
    SingleChild,
    SingleChildClear,
    ClearState,
    ClearPll,
    ClearFrequency,
    ClearDivider,
    ClearCache,
    ClearLimits,
    BaseClearFrequency,
    Crystal,
    MarkBothCacheRecords,
    ForwardList,
    Conditional,
    MarkFirstCacheRecord,
    ReverseAlternateList,
}

const METHODS: [Method; 17] = [
    Method::Base,
    Method::ReverseList,
    Method::SingleChild,
    Method::SingleChildClear,
    Method::ClearState,
    Method::ClearPll,
    Method::ClearFrequency,
    Method::ClearDivider,
    Method::ClearCache,
    Method::ClearLimits,
    Method::BaseClearFrequency,
    Method::Crystal,
    Method::MarkBothCacheRecords,
    Method::ForwardList,
    Method::Conditional,
    Method::MarkFirstCacheRecord,
    Method::ReverseAlternateList,
];

struct Fixture {
    image: Image,
    method: Method,
    lists: [[u64; 8]; 2],
    cache: [[u32; 4]; 2],
    mutate: bool,
    calls: u32,
    asserts: u32,
}

impl Fixture {
    fn new(method: Method, count: u8, mutate: bool, seed: u32) -> Self {
        let mut image = Image([0; 0x120]);
        image.put(0, TEMPLATE.to_le_bytes());
        image.put(8, (method as u64 + 2).to_le_bytes());
        for index in 2..8 {
            image.put(index * 8, (0x300 + index as u64).to_le_bytes());
        }
        image.put(0x50, (0x123456789abcdef0 ^ u64::from(seed)).to_le_bytes());
        image.put(0x58, (0xaabbccdd ^ seed).to_le_bytes());
        image.0[0x5c] = 0xff;
        image.put(0x74, (0xbeef ^ seed as u16).to_le_bytes());
        let child = if seed % 4 == 0 {
            PARENT
        } else {
            u64::from(16 + seed % 8)
        };
        image.put(0x60, child.to_le_bytes());
        image.put(0x90, LIST_A.to_le_bytes());
        image.0[0x98] = count;
        image.0[0x80] = 0xc0 ^ seed as u8;
        if method as usize >= 4 {
            image.put(0x88, (0x1234567890abcdef ^ u64::from(seed)).to_le_bytes());
            image.put(0x90, (0x12345678 ^ seed).to_le_bytes());
            image.0[0x94] = 0x81 ^ seed as u8;
            image.put(0x95, (0xbeef ^ seed as u16).to_le_bytes());
        }
        image.put(0x68, (0x1020304050607080 ^ u64::from(seed)).to_le_bytes());
        image.put(0xa8, (0x1234 ^ seed as u16).to_le_bytes());
        image.put(0xbc, (0x5678 ^ seed as u16).to_le_bytes());
        image.put(0x10c, (0x12345678 ^ seed).to_le_bytes());
        image.put(0x110, (0x9abc ^ seed as u16).to_le_bytes());
        image.put(0xd4, (0x89abcdef ^ seed).to_le_bytes());
        image.put(0xe0, (0xfedcba9876543210 ^ u64::from(seed)).to_le_bytes());
        image.put(
            0x40,
            (if seed & 2 != 0 {
                0u64
            } else {
                0x3344556677889900
            })
            .to_le_bytes(),
        );
        match method {
            Method::Crystal | Method::Conditional => {
                let config = if seed & 4 != 0 {
                    0xaabbcc00u32
                } else {
                    0xaabbcc07
                };
                let frequency = if seed & 1 != 0 { 0u32 } else { 0x89abcdef };
                image.put(0x50, frequency.to_le_bytes());
                image.put(0x54, config.to_le_bytes());
            }
            Method::MarkBothCacheRecords | Method::MarkFirstCacheRecord => {
                image.put(0x68, 1u64.to_le_bytes());
                image.put(0x70, (if seed & 1 != 0 { 1u64 } else { 2 }).to_le_bytes());
            }
            Method::ForwardList => {
                image.put(0x68, LIST_A.to_le_bytes());
                image.0[0x70] = count;
            }
            Method::ReverseAlternateList => {
                image.put(0x70, LIST_A.to_le_bytes());
                image.0[0x78] = count;
            }
            _ => {}
        }
        let lists = core::array::from_fn(|list| {
            core::array::from_fn(|index| {
                let i = index as u32;
                if (seed + i) % 7 == 0 {
                    PARENT
                } else if list == 0 {
                    if (seed + i) % 5 == 0 {
                        0
                    } else {
                        u64::from(16 + i)
                    }
                } else if (seed + i) % 3 == 0 {
                    0
                } else {
                    u64::from(23 - i)
                }
            })
        });
        let cache = core::array::from_fn(|index| {
            let i = index as u32;
            [
                if (seed + i) & 1 == 0 { 0x12345678 } else { 0 },
                0x23456789 + i,
                0x87654321 ^ i,
                0x87654320 ^ (seed << 8) ^ i,
            ]
        });
        Self {
            image,
            method,
            lists,
            cache,
            mutate,
            calls: 0,
            asserts: 0,
        }
    }

    fn callback(&mut self, target: u64, digest: &mut u64) {
        if target == 0 {
            return;
        }
        assert_eq!(self.image.u64(8), NO_OP);
        if target == PARENT {
            return;
        }
        mix(digest, target as u32);
        if self.mutate {
            match self.method {
                Method::ReverseList | Method::SingleChild | Method::SingleChildClear
                    if self.calls == 0 =>
                {
                    self.image.put(0x90, LIST_B.to_le_bytes());
                    self.image.0[0x98] = 0;
                }
                Method::ForwardList if self.calls == 0 => {
                    self.image.put(0x68, LIST_B.to_le_bytes());
                    self.image.0[0x70] = (self.image.0[0x70] + 2) % 8;
                }
                Method::ForwardList if self.calls == 1 => {
                    self.image.put(0x68, LIST_A.to_le_bytes());
                    self.image.0[0x70] = self.image.0[0x70].saturating_sub(1);
                }
                Method::ReverseAlternateList if self.calls == 0 => {
                    self.image.put(0x70, LIST_B.to_le_bytes());
                    self.image.0[0x78] = 0;
                }
                Method::MarkBothCacheRecords | Method::MarkFirstCacheRecord if self.calls == 0 => {
                    self.cache[0][3] = 0x55ccaa77;
                    self.cache[1][3] = 0x9988aa66;
                }
                method if (4..11).contains(&(method as usize)) && self.calls == 0 => {
                    self.image.0[0x80] = 0x71;
                    self.image.put(0x88, 0xfedcba9876543210u64.to_le_bytes());
                    self.image.put(0x90, 0x89876543u32.to_le_bytes());
                    self.image.0[0x94] = 0x59;
                    self.image.put(0x95, 0x1234u16.to_le_bytes());
                    if method as usize >= 6 {
                        self.image.put(0x68, 0x1111222233334444u64.to_le_bytes());
                        self.image.put(0xa8, 0x4321u16.to_le_bytes());
                        self.image.put(0xbc, 0x8765u16.to_le_bytes());
                        self.image.put(0x10c, 0x12344321u32.to_le_bytes());
                        self.image.put(0x110, 0xabcdu16.to_le_bytes());
                        self.image.put(0xd4, 0x65433210u32.to_le_bytes());
                        self.image.put(0xe0, 0x5555666677778888u64.to_le_bytes());
                    }
                }
                _ => {}
            }
        }
        self.calls += 1;
    }

    fn restore_template(&mut self) {
        assert_eq!(self.image.u64(0), TEMPLATE);
        self.image.0[0x5c] = 0;
        self.image.put(8, NO_OP.to_le_bytes());
        for index in 2..8 {
            self.image
                .put(index * 8, (0x200 + index as u64).to_le_bytes());
        }
    }

    fn reset(&mut self) {
        self.image.put(0x50, 0xffffffff00000000u64.to_le_bytes());
        self.image.put(0x58, 0xffff02u32.to_le_bytes());
        self.restore_template();
    }

    fn list_target(&self, offset: usize, index: usize) -> u64 {
        self.lists[self.image.u64(offset) as usize - 1][index]
    }

    fn deactivate(&mut self, digest: &mut u64) {
        let current_method = self.image.u64(8);
        match self.method {
            Method::Base | Method::BaseClearFrequency => self.reset(),
            Method::Crystal => {
                self.asserts += u32::from(self.image.u32(0x50) == 0);
                self.image.0[0x5c] = 0;
            }
            Method::Conditional => {
                self.restore_template();
                if self.image.u32(0x50) != 0
                    && self.image.u64(0x40) == 0
                    && self.image.0[0x54] & 0xf != 0
                {
                    for (slot, token) in [0x401u64, 0x402, 0x403].into_iter().enumerate() {
                        self.image.put(0x10 + slot * 8, token.to_le_bytes());
                    }
                }
            }
            Method::ReverseList | Method::ReverseAlternateList => {
                self.reset();
                let (list, count) = match self.method {
                    Method::ReverseList => (0x90, 0x98),
                    _ => (0x70, 0x78),
                };
                for index in (0..usize::from(self.image.0[count])).rev() {
                    self.callback(self.list_target(list, index), digest);
                }
                self.image.put(8, current_method.to_le_bytes());
            }
            method => {
                match method {
                    Method::ClearState => self.image.0[0x80] = 0,
                    Method::ClearFrequency => self.image.put(0xbc, [0; 2]),
                    Method::ClearDivider => self.image.put(0xa8, [0; 2]),
                    Method::ClearCache => self.image.put(0x68, [0; 8]),
                    Method::ClearLimits => {
                        self.image.put(0x10c, [0; 4]);
                        self.image.put(0x110, [0; 2]);
                        self.image.put(0xd4, [0; 4]);
                        self.image.put(0xe0, [0; 8]);
                    }
                    Method::MarkBothCacheRecords | Method::MarkFirstCacheRecord => {
                        self.mark_record(0x68);
                        if matches!(method, Method::MarkBothCacheRecords) {
                            self.mark_record(0x70);
                        }
                    }
                    _ => {}
                }
                if matches!(
                    method,
                    Method::ClearPll
                        | Method::ClearFrequency
                        | Method::ClearDivider
                        | Method::ClearLimits
                ) {
                    self.image.put(0x90, [0; 4]);
                    self.image.put(0x95, [0; 2]);
                    self.image.put(0x88, [0; 8]);
                }
                self.reset();
                self.callback(self.image.u64(0x60), digest);
                if matches!(method, Method::ForwardList) {
                    let mut index = 0;
                    while index < usize::from(self.image.0[0x70]) {
                        self.callback(self.list_target(0x68, index), digest);
                        index += 1;
                    }
                }
                self.image.put(8, current_method.to_le_bytes());
                if matches!(method, Method::SingleChildClear) {
                    self.image.put(0x74, [0; 2]);
                }
            }
        }
    }

    fn mark_record(&mut self, offset: usize) {
        let record = self.image.u64(offset) as usize - 1;
        self.cache[record][3] = self.cache[record][3] & !0xff | 1;
    }

    fn snapshot(&self, digest: &mut u64) {
        let image = &self.image;
        mix(digest, self.calls);
        mix(digest, u32::from(image.u64(0) == TEMPLATE));
        mix(digest, image.u64(8) as u32);
        for i in 2..8 {
            mix(digest, image.u64(i * 8) as u32);
        }
        mix_u64(digest, image.u64(0x50));
        mix(digest, image.u32(0x58));
        mix(digest, u32::from(image.0[0x5c]));
        let aliased = matches!(
            self.method,
            Method::MarkBothCacheRecords
                | Method::MarkFirstCacheRecord
                | Method::ReverseAlternateList
        );
        mix(
            digest,
            if aliased {
                0
            } else {
                u32::from(image.u16(0x74))
            },
        );
        mix(digest, u32::from(image.0[0x98]));
        mix(
            digest,
            if (self.method as usize) < 4 && image.u64(0x90) != LIST_A {
                2
            } else {
                1
            },
        );
        if self.method as usize >= 4 {
            mix(digest, u32::from(image.0[0x80]));
            mix_u64(digest, image.u64(0x88));
            mix(digest, image.u32(0x90));
            mix(digest, u32::from(image.0[0x94]));
            mix(digest, u32::from(image.u16(0x95)));
        }
        if (6..11).contains(&(self.method as usize)) {
            mix_u64(digest, image.u64(0x68));
            mix(digest, u32::from(image.u16(0xa8)));
            mix(digest, u32::from(image.u16(0xbc)));
            mix(digest, image.u32(0x10c));
            mix(digest, u32::from(image.u16(0x110)));
            mix(digest, image.u32(0xd4));
            mix_u64(digest, image.u64(0xe0));
        }
        if self.method as usize >= 11 {
            mix(digest, self.asserts);
            mix_u64(digest, image.u64(0x40));
            for word in self.cache.into_iter().flatten() {
                mix(digest, word);
            }
            let records = match self.method {
                Method::MarkBothCacheRecords | Method::MarkFirstCacheRecord => {
                    [image.u64(0x68) as u32, image.u64(0x70) as u32]
                }
                _ => [0, 0],
            };
            let list = match self.method {
                Method::ForwardList => [u32::from(image.0[0x70]), image.u64(0x68) as u32],
                Method::ReverseAlternateList => [u32::from(image.0[0x78]), image.u64(0x70) as u32],
                _ => [0, 0],
            };
            for value in records.into_iter().chain(list) {
                mix(digest, value);
            }
        }
    }
}

fn mix(hash: &mut u64, value: u32) {
    for byte in value.to_le_bytes() {
        *hash ^= u64::from(byte);
        *hash = hash.wrapping_mul(1099511628211);
    }
}

fn mix_u64(hash: &mut u64, value: u64) {
    mix(hash, value as u32);
    mix(hash, (value >> 32) as u32);
}

fn main() {
    let mut cases = 0;
    let mut digest = 14695981039346656037;
    for method in METHODS {
        for count in 0..8 {
            for mutate in [false, true] {
                for seed in 0..32 {
                    let mut fixture = Fixture::new(method, count, mutate, seed);
                    fixture.deactivate(&mut digest);
                    fixture.snapshot(&mut digest);
                    cases += 1;
                }
            }
        }
    }
    println!("{cases} {digest:016x}");
}
