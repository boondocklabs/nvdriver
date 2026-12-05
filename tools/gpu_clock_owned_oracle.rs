//! Transcription of inferred clock constructors _nv020711rm and _nv020712rm
//! and their _nv021081rm and _nv021091rm deactivation methods.

const LEVELS: usize = 8;
const OFFSETS: [u32; 6] = [0x4ef8, 0x3f58, 0xbc8, 0x3340, 0x2528, 0x1ab0];
const BASE_CRYSTAL: Table = Table {
    template: 79978177,
    methods: [
        0x1d9ae1, 0x1d9c11, 0x1d9ad1, 0x1d9b21, 0x1d9b31, 0x1d9d81, 0x1d9dc1,
    ],
};
const BASE_OBJECT: Table = Table {
    template: 79983681,
    methods: [0x1fd871, 0x1e50e1, 0x1e4f61, 0x1fdc21, 0, 0, 0],
};
const CHILD_OBJECT: Table = Table {
    template: 79983617,
    methods: [
        0x1fd871, 0x1d9cb1, 0x1fd7e1, 0x1fd931, 0x1fda71, 0x1d9e01, 0x1fd7f1,
    ],
};

#[derive(Clone, Copy)]
struct Table {
    template: u32,
    methods: [u32; 7],
}

struct Object {
    parent: Option<usize>,
    crystal: bool,
    location: u32,
    template: Table,
    methods: [u32; 7],
    frequency: u32,
    config: u32,
    state: u32,
    active: u8,
}

impl Object {
    fn new(
        crystal: bool,
        parent: Option<(usize, &Self)>,
        location: u32,
        active: u8,
        mut read_boot: impl FnMut(u32) -> u32,
    ) -> Self {
        let template = match (crystal, parent.is_some()) {
            (true, _) => BASE_CRYSTAL,
            (false, true) => CHILD_OBJECT,
            (false, false) => BASE_OBJECT,
        };
        let (frequency, config, state) = match (crystal, parent) {
            (true, Some((_, previous))) => (previous.frequency, previous.config, previous.state),
            (true, None) => {
                let frequency = if read_boot(0x101000) & 0x40 == 0 {
                    27000
                } else {
                    25000
                };
                (frequency, u32::MAX, 0)
            }
            (false, _) => (0, u32::MAX, 0),
        };
        Self {
            parent: parent.map(|(index, _)| index),
            crystal,
            location,
            template,
            methods: template.methods,
            frequency,
            config,
            state,
            active,
        }
    }

    fn deactivate(&mut self) {
        self.active = 0;
        if self.crystal {
            assert_ne!(self.frequency, 0);
        } else {
            self.methods = self.template.methods;
            if self.frequency != 0 && self.parent.is_none() && self.config & 0xf != 0 {
                self.methods[1..4].copy_from_slice(&[0x1d9cb1, 0x1fd7e1, 0x1d9b21]);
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

fn snapshot(hash: &mut u64, reads: u32, objects: &[Object]) {
    mix(hash, objects.len() as u32);
    mix(hash, reads);
    for object in objects {
        mix(hash, object.location);
        mix(hash, u32::from(!object.crystal));
        mix(hash, object.parent.map_or(0, |index| index as u32 + 1));
        mix(hash, object.template.template);
        for method in object.methods {
            mix(hash, method);
        }
        for word in [
            object.frequency,
            object.config,
            object.state,
            u32::from(object.active),
        ] {
            mix(hash, word);
        }
    }
}

fn main() {
    let mut cases = 0;
    let mut digest = 14695981039346656037;
    // The C fixture toggles an embedded parent outside the snapshotted objects.
    // Keep both iterations to preserve the reference case order and digest.
    for _ in 0..2 {
        for seed in 0u32..256 {
            let mut objects = Vec::with_capacity(LEVELS * OFFSETS.len());
            let mut reads = 0;
            let boot = seed.wrapping_mul(0x9e3779b9) ^ 0xa5a55a5a;
            for level in 0..LEVELS {
                for (slot, offset) in OFFSETS.into_iter().enumerate() {
                    let parent = level.checked_sub(1).map(|prior| {
                        let index = prior * OFFSETS.len() + slot;
                        (index, &objects[index])
                    });
                    let object = Object::new(
                        slot == 0,
                        parent,
                        (level as u32) << 16 | offset,
                        (seed + level as u32 * 13 + slot as u32 * 7) as u8,
                        |address| {
                            assert_eq!(address, 0x101000);
                            reads += 1;
                            boot
                        },
                    );
                    objects.push(object);
                }
            }
            snapshot(&mut digest, reads, &objects);
            for object in &mut objects {
                object.deactivate();
            }
            snapshot(&mut digest, reads, &objects);
            cases += 1;
        }
    }
    println!("{cases} {digest:016x}");
}
