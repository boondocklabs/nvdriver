extern crate std;

use super::*;
use std::vec;

/// The mask is the 2x domains, no 1x GPC/XBAR/SYS/HUB and no NVDCLK.
#[test]
fn the_domains_are_the_doubled_ones() {
    let bits = [
        MCLK, 0x20, GPC2CLK, LTC2CLK, XBAR2CLK, SYS2CLK, HUB2CLK, 0x4_0000, 0x8_0000, 0x20_0000,
    ];
    assert_eq!(bits.iter().fold(0, |mask, bit| mask | bit), DOMAINS_ALL);
    assert_eq!(DOMAINS_ALL & 0xf, 0);
    assert_eq!(DOMAINS_ALL & 0x10_0000, 0);
    assert_eq!(DOMAINS_PROGRAMMABLE & !DOMAINS_ALL, 0);
    assert_eq!(domains(0), Some(DOMAINS_ALL));
    assert_eq!(domains(1), Some(DOMAINS_PROGRAMMABLE));
    assert_eq!(domains(2), None);
}

#[test]
fn graphics_is_gpc2clk_at_half() {
    assert_eq!(public_domain(1), Some((GPC2CLK, 1, 50)));
    assert_eq!(public_domain(4), Some((MCLK, 1, 100)));
    assert_eq!(public_domain(8), Some((SYS2CLK, 0, 50)));
    assert_eq!(public_domain(2), None);
    // nvidia-smi's view: half of GPC2CLK.
    assert_eq!(BOOST_GPC2_KHZ * 50 / 100, 1_328_500);
    assert_eq!(BASE_GPC2_KHZ * 50 / 100, 1_189_500);
    assert_eq!(doubled(1_328_500), BOOST_GPC2_KHZ);
    assert_eq!(virtual_pstate_index(0x400), Some(2));
    assert_eq!(virtual_pstate_index(0x800), None);
}

/// The domains info carries the same masks and the recorded words.
#[test]
fn the_domains_info_is_the_recorded_answer() {
    let mut out = vec![0xa5u8; 10800];
    assert!(domains_info(&mut out));
    let word = |offset: usize| u32::from_le_bytes(out[offset..offset + 4].try_into().unwrap());
    assert_eq!(
        (word(0x10), word(0x14)),
        (DOMAINS_ALL, DOMAINS_PROGRAMMABLE)
    );
    assert_eq!(
        (word(0x34), word(0x184), word(0x574)),
        (GPC2CLK, XBAR2CLK, SYS2CLK)
    );
    let nonzero = (0..10800)
        .step_by(4)
        .filter(|&offset| word(offset) != 0)
        .count();
    assert_eq!(nonzero, DOMAINS_INFO_WORDS.len());
    assert!(DOMAINS_INFO_WORDS.iter().all(|&(offset, _)| offset < 4096));
    assert!(!domains_info(&mut vec![0u8; 10799]));
}
