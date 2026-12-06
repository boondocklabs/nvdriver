// SPDX-License-Identifier: MIT

use core::ffi::c_int;

type MakePte = unsafe extern "C" fn(c_int, u64, c_int, u64) -> u64;
type UnmappedPte = unsafe extern "C" fn(u64) -> u64;

#[repr(C)]
struct PageAddress {
    address: u64,
    aperture: c_int,
}

#[repr(C)]
struct PageTableAlloc {
    addr: PageAddress,
}

#[repr(C)]
struct AtsState {
    enabled: bool,
}

#[repr(C)]
struct GlobalState {
    ats: AtsState,
}

// The original Volta PDE encoder reads this single field. The harness runs
// one case at a time and changes it before calling the reference encoder.
#[unsafe(no_mangle)]
static mut g_uvm_global: GlobalState = GlobalState {
    ats: AtsState { enabled: false },
};

unsafe extern "C" {
    fn make_pte_maxwell(aperture: c_int, address: u64, prot: c_int, flags: u64) -> u64;
    fn make_pte_pascal(aperture: c_int, address: u64, prot: c_int, flags: u64) -> u64;
    fn make_pte_volta(aperture: c_int, address: u64, prot: c_int, flags: u64) -> u64;
    fn make_pte_turing(aperture: c_int, address: u64, prot: c_int, flags: u64) -> u64;
    fn make_pte_hopper(aperture: c_int, address: u64, prot: c_int, flags: u64) -> u64;

    fn oracle_unmapped_maxwell(page_size: u64) -> u64;
    fn oracle_unmapped_pascal(page_size: u64) -> u64;
    fn oracle_unmapped_volta(page_size: u64) -> u64;
    fn oracle_unmapped_turing(page_size: u64) -> u64;
    fn oracle_unmapped_hopper(page_size: u64) -> u64;

    fn single_pde_volta(alloc: *mut PageTableAlloc, depth: u32) -> u64;
    fn big_half_pde_volta(alloc: *mut PageTableAlloc) -> u64;
    fn small_half_pde_volta(alloc: *mut PageTableAlloc) -> u64;
}

fn pte_vectors() {
    const ADDRESSES: [u64; 4] = [0, 0x1234_5000, 0x1b_ad00_0000, 0x4000_0000_0000];
    const ENCODERS: [(MakePte, UnmappedPte); 5] = [
        (make_pte_maxwell, oracle_unmapped_maxwell),
        (make_pte_pascal, oracle_unmapped_pascal),
        (make_pte_volta, oracle_unmapped_volta),
        (make_pte_turing, oracle_unmapped_turing),
        (make_pte_hopper, oracle_unmapped_hopper),
    ];

    for (arch, (make_pte, unmapped_pte)) in ENCODERS.into_iter().enumerate() {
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
                        let bits = unsafe { make_pte(ap, address, prot, flags) };
                        println!("{arch} {ap} {prot} {flags} {address} {bits}");
                    }
                }
            }
        }

        for page_size in [4096, 65536] {
            let bits = unsafe { unmapped_pte(page_size) };
            println!("{arch} 255 0 0 {page_size} {bits}");
        }
    }
}

fn page_table_alloc(aperture: c_int) -> PageTableAlloc {
    PageTableAlloc {
        addr: PageAddress {
            address: 0x1234_5000,
            aperture,
        },
    }
}

fn pde_vectors() {
    for ap in 0..2 {
        for depth in 0..3 {
            for ats in [false, true] {
                let mut alloc = page_table_alloc(ap);
                let bits = unsafe {
                    g_uvm_global.ats.enabled = ats;
                    single_pde_volta(&mut alloc, depth)
                };
                println!("0 {ap} {depth} {} {bits}", u8::from(ats));
            }
        }
    }
    for ap in 0..2 {
        let mut alloc = page_table_alloc(ap);
        let big = unsafe { big_half_pde_volta(&mut alloc) };
        let small = unsafe { small_half_pde_volta(&mut alloc) };
        println!("1 {ap} 0 0 {big}");
        println!("2 {ap} 0 0 {small}");
    }
}

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("pte") => pte_vectors(),
        Some("pde") => pde_vectors(),
        _ => panic!("expected pte or pde"),
    }
}
