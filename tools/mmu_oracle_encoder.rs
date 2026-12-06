// SPDX-License-Identifier: MIT
/*******************************************************************************
    Copyright (c) 2015-2025 NVIDIA Corporation
    Copyright (c) 2016-2023 NVIDIA Corporation
    Copyright (c) 2017-2024 NVIDIA Corporation
    Copyright (c) 2020-2024 NVIDIA Corporation

    Permission is hereby granted, free of charge, to any person obtaining a copy
    of this software and associated documentation files (the "Software"), to
    deal in the Software without restriction, including without limitation the
    rights to use, copy, modify, merge, publish, distribute, sublicense, and/or
    sell copies of the Software, and to permit persons to whom the Software is
    furnished to do so, subject to the following conditions:

        The above copyright notice and this permission notice shall be
        included in all copies or substantial portions of the Software.

    THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
    IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
    FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL
    THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
    LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING
    FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
    DEALINGS IN THE SOFTWARE.

*******************************************************************************/
//! Reference encoders from the pinned C functions and field definitions in abi/mmu.

const VIDEO: u8 = 0;
const SYSTEM: u8 = 1;
const READ_ONLY: u8 = 1;
const READ_WRITE_ATOMIC: u8 = 3;
const CACHED: u8 = 1;
const ACCESS_COUNTERS_DISABLED: u8 = 2;

fn field(value: u64, low: u32, width: u32) -> u64 {
    (value & ((1 << width) - 1)) << low
}

fn aperture_bits(aperture: u8) -> u64 {
    match aperture {
        VIDEO => 0,
        SYSTEM => 2,
        2..=9 => 1,
        10 => 3,
        _ => panic!("invalid aperture {aperture}"),
    }
}

pub(super) fn pte(arch: u8, aperture: u8, address: u64, protection: u8, flags: u8) -> u64 {
    assert!((1..=3).contains(&protection));
    assert_eq!(flags & !(CACHED | ACCESS_COUNTERS_DISABLED), 0);
    assert!(aperture <= if arch == 4 { 10 } else { 9 });

    let address = address >> 12;
    let uncached = u64::from(flags & CACHED == 0);
    let read_only = u64::from(protection == READ_ONLY);
    let aperture_field = aperture_bits(aperture);
    let peer = u64::from(aperture.saturating_sub(2));

    match arch {
        // Maxwell separates the address and the aperture with the VOL bit.
        0 => {
            let address_bits = match aperture {
                SYSTEM => field(address, 4, 28),
                VIDEO => field(address, 4, 25),
                _ => field(address, 4, 25) | field(peer, 29, 3),
            };
            1 | (read_only << 2)
                | address_bits
                | (uncached << 32)
                | (aperture_field << 33)
                | (read_only << 63)
        }
        // Volta and Turing use COMPTAGLINE for the high video/peer address bits.
        1..=3 => {
            let address_bits = match aperture {
                SYSTEM => field(address, 8, 46),
                _ => {
                    let comptagline = if arch == 1 { 0 } else { address >> 25 };
                    let comptagline_width = if arch == 3 { 20 } else { 18 };
                    field(address, 8, 25)
                        | field(peer, 33, 3)
                        | field(comptagline, 36, comptagline_width)
                }
            };
            let atomic_disable = u64::from(protection != READ_WRITE_ATOMIC);
            let kind = if arch == 3 { 6 } else { 0 };
            1 | (aperture_field << 1)
                | (uncached << 3)
                | (read_only << 6)
                | (atomic_disable << 7)
                | address_bits
                | (kind << 56)
        }
        4 => {
            let counters_disabled = u64::from(flags & ACCESS_COUNTERS_DISABLED != 0);
            let permission = match protection {
                READ_ONLY => 12,
                READ_WRITE_ATOMIC => 0,
                _ => 8,
            };
            let pcf = permission | (counters_disabled << 4) | uncached;
            let address_bits = if aperture == VIDEO {
                field(address, 12, 28)
            } else {
                field(address, 12, 40)
            };
            let peer_bits = if (2..=9).contains(&aperture) {
                peer << 61
            } else {
                0
            };
            1 | (aperture_field << 1) | (pcf << 3) | (6 << 8) | address_bits | peer_bits
        }
        _ => panic!("invalid architecture {arch}"),
    }
}

pub(super) fn unmapped(arch: u8, page_size: u64) -> u64 {
    match arch {
        0 if page_size != 4096 => 1 << 1,
        1..=3 if page_size == 65536 => 1 << 5,
        4 if page_size == 65536 => 3 << 3,
        _ => 0,
    }
}

pub(super) fn pde(kind: u8, aperture: u8, address: u64, depth: u8, ats: bool) -> u64 {
    let (aperture_bits, address_width) = match aperture {
        VIDEO => (1, 25),
        SYSTEM => (2, 46),
        _ => panic!("invalid page-table aperture {aperture}"),
    };
    let (address_shift, address_low, address_width) = match kind {
        0 | 2 => (12, 8, address_width),
        1 => (8, 4, address_width + 4),
        _ => panic!("invalid PDE kind {kind}"),
    };
    let no_ats = u64::from(kind == 0 && depth == 2 && ats);
    (aperture_bits << 1)
        | (1 << 3)
        | (no_ats << 5)
        | field(address >> address_shift, address_low, address_width)
}
