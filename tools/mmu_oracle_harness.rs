// SPDX-License-Identifier: MIT

#[cfg(mmu_oracle_c)]
#[path = "mmu_oracle_c.rs"]
mod encoder;
#[cfg(not(mmu_oracle_c))]
#[path = "mmu_oracle_encoder.rs"]
mod encoder;

mod golden {
    include!("../src/nvidia/src/mmu/oracle_vectors.rs");
    include!("../src/nvidia/src/mmu/pde_oracle_vectors.rs");
}

type PteVector = (u8, u8, u8, u8, u64, u64);
type PdeVector = (u8, u8, u8, u8, u64);

fn pte_vectors(mut emit: impl FnMut(PteVector)) {
    const ADDRESSES: [u64; 4] = [0, 0x1234_5000, 0x1b_ad00_0000, 0x4000_0000_0000];
    for arch in 0..5 {
        let hopper = arch == 4;
        let apertures = if hopper { 11 } else { 10 };
        let flags_count = if hopper { 4 } else { 2 };
        let addresses = if arch < 2 {
            &ADDRESSES[..3]
        } else {
            &ADDRESSES
        };
        for ap in 0..apertures {
            for prot in 1..=3 {
                for flags in 0..flags_count {
                    for (index, &address) in addresses.iter().enumerate() {
                        // Hopper's video memory PTE cannot represent the largest address.
                        if hopper && ap == 0 && index == 3 {
                            continue;
                        }
                        let bits = encoder::pte(arch, ap, address, prot, flags);
                        emit((arch, ap, prot, flags, address, bits));
                    }
                }
            }
        }

        for page_size in [4096, 65536] {
            let bits = encoder::unmapped(arch, page_size);
            emit((arch, 255, 0, 0, page_size, bits));
        }
    }
}

fn pde_vectors(mut emit: impl FnMut(PdeVector)) {
    const ADDRESS: u64 = 0x1234_5000;
    for aperture in 0..2 {
        for depth in 0..3 {
            for ats in [false, true] {
                emit((
                    0,
                    aperture,
                    depth,
                    u8::from(ats),
                    encoder::pde(0, aperture, ADDRESS, depth, ats),
                ));
            }
        }
    }
    for aperture in 0..2 {
        for kind in [1, 2] {
            emit((
                kind,
                aperture,
                0,
                0,
                encoder::pde(kind, aperture, ADDRESS, 0, false),
            ));
        }
    }
}

fn check_vectors() {
    let mut ptes = Vec::new();
    let mut pdes = Vec::new();
    pte_vectors(|row| ptes.push(row));
    pde_vectors(|row| pdes.push(row));
    check_table("PTE", &ptes, golden::VECTORS);
    check_table("PDE", &pdes, golden::PDE_VECTORS);

    // The Turing COMPTAGLINE field is two bits wider than Volta's.
    for (address, wide_bits) in [(1 << 55, 1 << 54), (1 << 56, 1 << 55)] {
        assert_eq!(encoder::pte(2, 0, address, 3, 1), 1);
        assert_eq!(encoder::pte(3, 0, address, 3, 1), (6 << 56) | wide_bits | 1);
    }
}

fn check_table<T: std::fmt::Debug + PartialEq>(name: &str, actual: &[T], expected: &[T]) {
    assert_eq!(actual.len(), expected.len(), "{name} vector count");
    for (index, (actual, expected)) in actual.iter().zip(expected).enumerate() {
        assert_eq!(actual, expected, "{name} vector {index}");
    }
    println!("{name}: {} vectors matched", expected.len());
}

fn main() {
    match std::env::args().nth(1).as_deref() {
        None | Some("check") => check_vectors(),
        Some("pte") => pte_vectors(|(arch, ap, prot, flags, address, bits)| {
            println!("{arch} {ap} {prot} {flags} {address} {bits}");
        }),
        Some("pde") => pde_vectors(|(kind, ap, depth, ats, bits)| {
            println!("{kind} {ap} {depth} {ats} {bits}");
        }),
        _ => panic!("expected check, pte, or pde"),
    }
}
