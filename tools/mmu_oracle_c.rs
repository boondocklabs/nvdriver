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

pub(super) fn pte(arch: u8, aperture: u8, address: u64, protection: u8, flags: u8) -> u64 {
    const ENCODERS: [MakePte; 5] = [
        make_pte_maxwell,
        make_pte_pascal,
        make_pte_volta,
        make_pte_turing,
        make_pte_hopper,
    ];
    unsafe {
        ENCODERS[usize::from(arch)](aperture.into(), address, protection.into(), flags.into())
    }
}

pub(super) fn unmapped(arch: u8, page_size: u64) -> u64 {
    const ENCODERS: [UnmappedPte; 5] = [
        oracle_unmapped_maxwell,
        oracle_unmapped_pascal,
        oracle_unmapped_volta,
        oracle_unmapped_turing,
        oracle_unmapped_hopper,
    ];
    unsafe { ENCODERS[usize::from(arch)](page_size) }
}

pub(super) fn pde(kind: u8, aperture: u8, address: u64, depth: u8, ats: bool) -> u64 {
    let mut alloc = PageTableAlloc {
        addr: PageAddress {
            address,
            aperture: aperture.into(),
        },
    };
    unsafe {
        match kind {
            0 => {
                g_uvm_global.ats.enabled = ats;
                single_pde_volta(&mut alloc, depth.into())
            }
            1 => big_half_pde_volta(&mut alloc),
            2 => small_half_pde_volta(&mut alloc),
            _ => panic!("invalid PDE kind {kind}"),
        }
    }
}
