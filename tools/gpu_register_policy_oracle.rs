//! Physical BIF policy oracle transcribed from inferred _nv030976rm and
//! its selectors. Table constants come from the checked stock RM ELF.

include!(env!("NV_RS_REGISTER_TABLES"));

const BIF_FALLBACK_KEY: u32 = 0xb33b1500;
const GROUP: u32 = 7;

struct State {
    group_input: u32,
    subtype_input: u32,
    group_output: u32,
    subtype_selected: u8,
    skip_default: bool,
    writes: u32,
    last_offset: u32,
    last_value: u32,
}

impl State {
    // _nv031034rm, limited to group 7.
    fn read_policy(&mut self, key: u32) -> u32 {
        let [group, _, shift, mask, ..] = GROUP_ROW;
        assert_eq!(group, GROUP);
        let policy = (self.group_input >> shift) & mask;
        if policy == 2 {
            if let Some(&[_, _, _, slot, shift, mask, ..]) =
                SUBTYPES.iter().find(|row| row[0] == key && row[2] == GROUP)
            {
                assert_eq!(slot, 5);
                self.subtype_selected = 1;
                return (self.subtype_input >> shift) & mask;
            }
        }
        if policy == 0 && !self.skip_default {
            return self.default_policy(GROUP);
        }
        policy
    }

    fn default_policy(&self, group: u32) -> u32 {
        assert_eq!(group, GROUP);
        0
    }

    // _nv031134rm, reached with the BIF fallback key.
    fn write_policy(&mut self, key: u32, value: u32) {
        assert_eq!(key, BIF_FALLBACK_KEY);
        let [group, slot, shift, mask, ..] = GROUP_ROW;
        assert_eq!((group, slot), (GROUP, 0));
        self.group_output = (self.group_output & !(mask << shift)) | ((value & mask) << shift);
    }

    fn program_region(&mut self, region: u32, held: bool) {
        if held {
            return;
        }
        let Some(&(_, pairs)) = BIF_REGIONS.iter().find(|&&(id, _)| id == region) else {
            return;
        };
        let key = ENGINE_KEYS
            .iter()
            .find(|&&(id, _)| id == region)
            .map_or(BIF_FALLBACK_KEY, |&(_, key)| key);
        assert!(!(0x400000..0x400004).contains(&region));
        let enabled = self.read_policy(key) != 1;
        self.write_policy(key, u32::from(enabled));
        for &(offset, value) in pairs {
            self.writes += 1;
            self.last_offset = offset;
            self.last_value = if enabled { value } else { 0 };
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
    for region in [0, 0x8b000] {
        for global in 0..16 {
            for local in 0..16 {
                for skip_default in [false, true] {
                    for hold in 0..3 {
                        let mut state = State {
                            group_input: global << 18,
                            subtype_input: local << 28 | 0x1234567,
                            group_output: 0xa5a55a5a,
                            subtype_selected: ((global + local) & 1) as u8,
                            skip_default,
                            writes: 0,
                            last_offset: 0,
                            last_value: 0,
                        };
                        state.program_region(region, hold == 2);
                        for word in [
                            state.group_output,
                            u32::from(state.subtype_selected),
                            state.writes,
                            state.last_offset,
                            state.last_value,
                        ] {
                            mix(&mut digest, word);
                        }
                        cases += 1;
                    }
                }
            }
        }
    }
    println!("{cases} {digest:016x}");
}
