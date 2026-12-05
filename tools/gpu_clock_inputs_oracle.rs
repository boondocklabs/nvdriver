//! Typed transcription of the three inferred clock dependency bodies.
//! Evidence inputs, GPU offsets and symbol names are recorded in the C
//! predecessor and the oracle report.

fn partition_mask(
    count: &mut u32,
    output: &mut u32,
    query: impl FnOnce() -> Result<u32, u32>,
    query_diagnostic: impl FnOnce(u32, u32),
    count_diagnostic: impl FnOnce(u32, &mut u32),
) -> u32 {
    let disabled = match query() {
        Ok(disabled) => disabled,
        Err(status) => {
            query_diagnostic(status, 0x3e);
            return status;
        }
    };
    if *count == 0 {
        count_diagnostic(0x45, count);
    }
    *output = !disabled & (1u32.wrapping_shl(*count) - 1);
    0
}

fn table_entry(table: &[u32; 4], index: usize, diagnostic: impl FnOnce()) -> u32 {
    let mut entry = table[index];
    if entry == 0 {
        entry = table[0];
        if entry == 0 {
            diagnostic();
        }
    }
    entry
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
    for count in (0..256).chain([256, 512, u32::MAX, 0x80000000]) {
        for disabled in [0]
            .into_iter()
            .chain((0..32).map(|bit| 1 << bit))
            .chain([u32::MAX])
        {
            for correction in [0, 1, 32] {
                for query_status in [0, 0x51] {
                    let mut count = count;
                    let mut out = 0x12345678;
                    let mut count_diagnostics = 0;
                    let mut query_diagnostics = 0;
                    let mut query_calls = 0;
                    let status = partition_mask(
                        &mut count,
                        &mut out,
                        || {
                            query_calls += 1;
                            if query_status == 0 {
                                Ok(disabled)
                            } else {
                                Err(query_status)
                            }
                        },
                        |status, site| {
                            assert_eq!((status, site), (query_status, 0x3e));
                            query_diagnostics += 1;
                        },
                        |site, count| {
                            assert_eq!(site, 0x45);
                            count_diagnostics += 1;
                            *count = correction;
                        },
                    );
                    for value in [
                        status,
                        out,
                        count,
                        count_diagnostics,
                        query_diagnostics,
                        query_calls,
                    ] {
                        mix(&mut digest, value);
                    }
                    cases += 1;
                }
            }
        }
    }
    for layout in 0..16 {
        let table = core::array::from_fn(|index| {
            if layout & (1 << index) != 0 {
                0x100 + index as u32
            } else {
                0
            }
        });
        for index in 0..4 {
            let mut diagnostics = 0;
            let entry = table_entry(&table, index, || diagnostics += 1);
            mix(&mut digest, entry);
            mix(&mut digest, diagnostics);
            cases += 1;
        }
    }
    // The inferred memory dependency returns the u32 at offset 0x4384.
    let mut memory = [0; 0x4388 / 4];
    for i in 0..512 {
        memory[0x4384 / 4] = 0xabc00000 ^ (i * 0x117);
        mix(&mut digest, memory[0x4384 / 4]);
        cases += 1;
    }
    println!("{cases} {digest:016x}");
}
