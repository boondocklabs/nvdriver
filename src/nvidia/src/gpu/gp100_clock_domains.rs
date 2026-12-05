//! GP100 (Tesla P100): the clock domains as NVIDIA's 580 driver answers them on both P100s.
//!
//! NVIDIA's driver gives GP100 the doubled ("2x") clock domains, and NVML scales by them: the
//! public graphics clock maps to GPC2CLK at 50 % (`0x20809064`), so nvidia-smi shows half of
//! every GPC2CLK value and sends twice the MHz it is given (`-ac 715,1113` sends 2227 in
//! `0x2080e0a6`). Answering the 1x domains instead made NVML show 2379 for 1189 and send 1113
//! for 1113 (card test 2026-12-05).
//!
//! Domain bits: `NV2080_CTRL_CLK_DOMAIN_LEGACY_*` in NVIDIA's public nvgpu sources
//! (`include/nvgpu/pmu/clk/clk.h`): 0x10 MCLK, 0x20 HOSTCLK, 0x1000 GPC2CLK, 0x2000 LTC2CLK,
//! 0x4000 XBAR2CLK, 0x8000 SYS2CLK, 0x10000 HUB2CLK, 0x40000 UTILSCLK, 0x80000 PWRCLK,
//! 0x200000 PCIEGENCLK. The values are the parity3 recordings of NVIDIA's driver (whole
//! answers, the same on both cards and every call).

/// `NV2080_CTRL_CLK_DOMAIN_LEGACY_*`.
pub const MCLK: u32 = 0x10;
pub const GPC2CLK: u32 = 0x1000;
pub const LTC2CLK: u32 = 0x2000;
pub const XBAR2CLK: u32 = 0x4000;
pub const SYS2CLK: u32 = 0x8000;
pub const HUB2CLK: u32 = 0x1_0000;

/// `0x20809001` (clock domains), type 0 (all): MCLK, HOSTCLK, GPC2CLK, LTC2CLK, XBAR2CLK,
/// SYS2CLK, HUB2CLK, UTILSCLK, PWRCLK, PCIEGENCLK. Recorded.
pub const DOMAINS_ALL: u32 = 0x002d_f030;
/// Type 1 (programmable only): the word NVIDIA's `0x20809019` answer carries next to
/// `DOMAINS_ALL` (offset 0x14; the word at 0x10 is `DOMAINS_ALL`). `0x20809001` with type 1
/// itself was not recorded.
pub const DOMAINS_PROGRAMMABLE: u32 = 0x0029_f000;

/// `0x20809001`: the mask for a domain type (0 all, 1 programmable; None: other types).
pub const fn domains(kind: u32) -> Option<u32> {
    match kind {
        0 => Some(DOMAINS_ALL),
        1 => Some(DOMAINS_PROGRAMMABLE),
        _ => None,
    }
}

/// `0x20809064` (public domain to clock domain): (clock domain, flags, percent) for a public
/// domain (1 graphics, 4 memory, 8 video). Recorded: graphics GPC2CLK at 50 %, memory MCLK at
/// 100 %, video SYS2CLK at 50 % with flags 0.
pub const fn public_domain(public: u32) -> Option<(u32, u32, u32)> {
    match public {
        0x1 => Some((GPC2CLK, 1, 50)),
        0x4 => Some((MCLK, 1, 100)),
        0x8 => Some((SYS2CLK, 0, 50)),
        _ => None,
    }
}

/// `0x2080a026` (virtual pstate info): the index NVIDIA answers for a virtual pstate. Only
/// `0x400` (boost, index 2: vpstate 2 holds GPC2CLK 2657 in `gp100_app_clock::VPSTATE_VALUES`)
/// was recorded; None for the others (the shared answer stays).
pub const fn virtual_pstate_index(vpstate: u32) -> Option<u8> {
    match vpstate {
        0x400 => Some(2),
        _ => None,
    }
}

/// `0x2080a026`: GPC2CLK of the rated boost and base points (kHz), and the memory clock
/// (kHz) NVIDIA answers for every virtual pstate (recorded for `0x400`: 2657000 and 715000;
/// the base 2379000 is vpstate 0's GPC2CLK, nvidia-smi's default 1189 MHz).
pub const BOOST_GPC2_KHZ: u32 = 2_657_000;
pub const BASE_GPC2_KHZ: u32 = 2_379_000;
pub const VPSTATE_MCLK_KHZ: u32 = 715_000;

/// `0x20809004` (clock info) for a 2x domain: the live clock, doubled (kHz; 0 unknown, which
/// a single query answers NOT_SUPPORTED, as for the 1x domains). GPC2CLK is the rung the plan
/// holds (`live_gpc_khz` is half of it); without the plan it is unknown.
pub const fn doubled(live_khz: u32) -> u32 {
    live_khz.saturating_mul(2)
}

/// `0x20809019` (clock domains info, 10800 bytes): NVIDIA's answer, nonzero words of the
/// first 4096 bytes (the recording ends there; the rest is answered zero).
pub const DOMAINS_INFO_WORDS: [(usize, u32); 71] = [
    (0x000, 0xff),
    (0x004, 0x3ff),
    (0x008, 0x131),
    (0x00c, 0x39_f050),
    (0x010, 0x2d_f030),
    (0x014, 0x29_f000),
    (0x018, 0x101),
    (0x01c, 0x9),
    (0x024, 0x3e8),
    (0x028, 0xffff_0000),
    (0x030, 0x1_0505),
    (0x034, 0x1000),
    (0x038, 0x3f),
    (0x03c, 0x1),
    (0x048, 0x3),
    (0x04c, 0x404),
    (0x060, 0x101),
    (0x068, 0x16),
    (0x180, 0x1_0606),
    (0x184, 0x4000),
    (0x18c, 0xffff_ffff),
    (0x190, 0xff00),
    (0x198, 0x3),
    (0x19c, 0x909),
    (0x1b0, 0x202),
    (0x2d0, 0x1_0606),
    (0x2d4, 0x2000),
    (0x2dc, 0xffff_ffff),
    (0x2e0, 0xff00),
    (0x2e8, 0x3),
    (0x2ec, 0xa0a),
    (0x300, 0x303),
    (0x420, 0x303),
    (0x424, 0x10),
    (0x42c, 0x4),
    (0x430, 0x2cb_0100),
    (0x570, 0x1_0606),
    (0x574, 0x8000),
    (0x57c, 0xffff_ffff),
    (0x580, 0xff00),
    (0x588, 0x3),
    (0x58c, 0xb0b),
    (0x5a0, 0x505),
    (0x6c0, 0x606),
    (0x6c4, 0x1_0000),
    (0x6cc, 0xffff_ffff),
    (0x6d0, 0xff00),
    (0x6d8, 0x3),
    (0x6dc, 0x805),
    (0x6f0, 0xff06),
    (0x6f4, 0x800),
    (0x810, 0x303),
    (0x814, 0x10_0000),
    (0x81c, 0xffff_ffff),
    (0x820, 0x258_ff00),
    (0x960, 0x303),
    (0x964, 0x8_0000),
    (0x96c, 0xffff_ffff),
    (0x970, 0x21c_ff00),
    (0xab0, 0x505),
    (0xab4, 0x40),
    (0xabc, 0xffff_ffff),
    (0xac0, 0xff00),
    (0xac8, 0x3),
    (0xacc, 0x300),
    (0xae0, 0xff07),
    (0xae8, 0x20),
    (0xc00, 0x303),
    (0xc04, 0x20_0000),
    (0xc0c, 0xffff_ffff),
    (0xc10, 0x3_ff00),
];

/// `0x20809019` into `out` (zeroed first); false when shorter than 10800 bytes.
pub fn domains_info(out: &mut [u8]) -> bool {
    if out.len() < 10800 {
        return false;
    }
    for byte in out.iter_mut() {
        *byte = core::hint::black_box(0);
    }
    for &(offset, word) in &DOMAINS_INFO_WORDS {
        out[offset..offset + 4].copy_from_slice(&word.to_le_bytes());
    }
    true
}

#[cfg(test)]
#[path = "gp100_clock_domains_tests.rs"]
mod tests;
