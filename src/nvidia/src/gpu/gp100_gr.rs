//! GP100 graphics topology, raster setup, and context register programming.
//! Shared by the Linux adapter and bare-metal runtimes.

use super::{
    gp100_sm_order::PesMasks,
    pascal_grctx::{gp100_method_class_allowed, ChipGr, GP100_GR},
    registers::RegisterAccess,
};
use crate::rmapi::gpu::GrFloorsweeping;

fn chip_gr() -> ChipGr {
    GP100_GR
}

const MAX_GPCS: usize = 6;
const MAX_PPCS: usize = 3;
const MAX_TPCS_PER_GPC: u32 = 5;
const MAX_TPCS: usize = MAX_GPCS * MAX_TPCS_PER_GPC as usize;
pub const BUNDLE_BYTES: u32 = 0x3000;
pub const PAGEPOOL_BYTES: u32 = 0x20000;
/// Bundle + pagepool + attribute buffer. A 28-TPC P100 needs 0x48e000; the #411 size (0x610000)
/// covers a full 30-TPC GP100. The whole mapping (context area + this) must stay within the 5 leaf
/// page tables instance_image builds (10 MiB).
pub const GOLDEN_BUFFER_BYTES: usize = 0x610000;

fn gpc_register(gpc: usize, offset: u32) -> u32 {
    0x500000 + gpc as u32 * 0x8000 + offset
}

fn set_bits(
    guard: &mut impl RegisterAccess<Error = i32>,
    register: u32,
    bits: u32,
) -> Result<(), i32> {
    let value = guard.read_reg(register)?;
    guard.write_reg(register, value | bits)
}

/// Compact (~30 bytes) so it moves in registers: the kernel build forbids GOT-called memcpy/memset.
#[derive(Clone, Copy)]
pub struct Topology {
    gpcs: u8,
    tpcs: [u8; MAX_GPCS],
    ppc_masks: [[u8; MAX_PPCS]; MAX_GPCS],
    rops: u8, // gm200_gr_rops: 0x12006c (16 on a P100)
    tpc_total: u8,
    tpc_max: u8,
    ppc_tpc_min: u8,
    ppc_tpc_max: u8,
    row_offset: u8,
}

impl Topology {
    /// gf100_gr_oneinit: GPC/TPC/PPC discovery from hardware, then the screen tile map.
    pub fn read(
        guard: &mut impl RegisterAccess<Error = i32>,
        mut note: impl FnMut(u32, u32),
    ) -> Result<Self, i32> {
        let chip = chip_gr();
        let gpc_config = guard.read_reg(0x409604)?;
        let rop_config = guard.read_reg(0x12006c)?;
        let gpcs = (gpc_config & 0x1f) as usize;
        let rops = rop_config & 0xff;
        note(0x4c47_00b0, gpc_config);
        note(0x4c47_00b1, rop_config);
        // GP100 (HBM2) reports 16 ROP/FBP units in 0x12006c (0x10 on a P100). Nouveau takes
        // gm200_gr_rops as is and loops init_rop_exceptions over all of them; gp100's
        // init_rop_active_fbps writes only the low 4 bits.
        let rop_max = 16;
        // Which topology check refused (1 GPC/ROP count, 2 TPC count, 3 PPC masks vs
        // TPCs, 4 TPC total), plus every PPC mask and the TPC total.
        if !(1..=(chip.gpc_nr as usize).min(MAX_GPCS)).contains(&gpcs)
            || !(1..=rop_max).contains(&rops)
        {
            note(0x4c47_0335, 1);
            return Err(-19);
        }
        let mut t = Self {
            gpcs: gpcs as u8,
            tpcs: [0; MAX_GPCS],
            ppc_masks: [[0; MAX_PPCS]; MAX_GPCS],
            rops: rops as u8,
            tpc_total: 0,
            tpc_max: 0,
            ppc_tpc_min: 0,
            ppc_tpc_max: 0,
            row_offset: 1,
        };
        for gpc in 0..gpcs {
            let tpc_config = guard.read_reg(gpc_register(gpc, 0x2608))?;
            note(0x4c47_00b2 + gpc as u32, tpc_config);
            let tpcs = tpc_config & 0xff;
            if !(1..=chip.tpc_nr.min(MAX_TPCS_PER_GPC)).contains(&tpcs) {
                note(0x4c47_0335, 2);
                return Err(-19);
            }
            t.tpcs[gpc] = tpcs as u8;
            t.tpc_total += tpcs as u8;
            t.tpc_max = t.tpc_max.max(tpcs as u8);
            for ppc in 0..chip.ppc_nr {
                let mask = guard.read_reg(gpc_register(gpc, 0x0c30 + ppc as u32 * 4))? & 0xff;
                if mask == 0 {
                    continue;
                }
                let n = mask.count_ones() as u8;
                t.ppc_masks[gpc][ppc] = mask as u8;
                if t.ppc_tpc_min == 0 || t.ppc_tpc_min > n {
                    t.ppc_tpc_min = n;
                }
                t.ppc_tpc_max = t.ppc_tpc_max.max(n);
            }
            let [a, b, c] = t.ppc_masks[gpc];
            let packed = u32::from(a) | u32::from(b) << 8 | u32::from(c) << 16;
            note(0x4c47_0336 + gpc as u32, packed);
            if t.tpc_mask(gpc).count_ones() != tpcs {
                note(0x4c47_0335, 3);
                return Err(-19);
            }
        }
        note(0x4c47_033c, u32::from(t.tpc_total));
        if t.tpc_total as usize > MAX_TPCS || t.tpc_total > 30 {
            note(0x4c47_0335, 4);
            return Err(-19);
        }
        t.row_offset = match t.tpc_total {
            15 => 6,
            14 => 5,
            13 => 2,
            11 => 7,
            10 => 6,
            7 | 5 => 1,
            3 => 2,
            2 | 1 => 1,
            n => [3u8, 5, 7, 11, 13, 17, 19, 23, 29]
                .iter()
                .copied()
                .find(|p| n % p != 0)
                .unwrap_or(3),
        };
        t.tiles()?; // validate once
        Ok(t)
    }

    fn tpc_mask(&self, gpc: usize) -> u32 {
        self.ppc_masks[gpc]
            .iter()
            .fold(0u32, |a, &m| a | u32::from(m))
    }

    fn ppc_tpcs(&self, gpc: usize, ppc: usize) -> u32 {
        u32::from(self.ppc_masks[gpc][ppc]).count_ones()
    }

    /// gf100_gr_oneinit_tiles (the gm200 hard-coded maps cover 2/8, 4/16, 6/24 only, not our boards).
    #[inline(never)]
    fn tiles(&self) -> Result<[u8; 32], i32> {
        let gpcs = self.gpcs as usize;
        let total = self.tpc_total as usize;
        let mut tile = [0xffu8; 32];
        let mut map = [0usize; MAX_GPCS];
        for (i, m) in map.iter_mut().enumerate().take(gpcs) {
            *m = i;
        }
        let mut sorted = false;
        while !sorted {
            sorted = true;
            for i in 0..gpcs.saturating_sub(1) {
                if self.tpcs[map[i + 1]] > self.tpcs[map[i]] {
                    map.swap(i, i + 1);
                    sorted = false;
                }
            }
        }
        let gpc_nr = gpcs as i32;
        let tpc_max = i32::from(self.tpc_max);
        let mul = if (gpc_nr * tpc_max) & 1 != 0 { 2 } else { 1 };
        let denom = gpc_nr * tpc_max * mul;
        let mut frac = [0i32; MAX_GPCS];
        let mut run = [0i32; MAX_GPCS];
        for i in 0..gpcs {
            frac[i] = i32::from(self.tpcs[map[i]]) * gpc_nr * mul;
            run[i] = frac[i] + i as i32 * tpc_max * mul - denom / 2;
        }
        let mut i = 0usize;
        let mut rounds = 0u32;
        while i < total {
            rounds += 1;
            if rounds > 4096 {
                return Err(-22); // never spin in the kernel
            }
            for j in 0..gpcs {
                if run[j] * 2 >= denom && i < total {
                    tile[i] = map[j] as u8;
                    i += 1;
                    run[j] += frac[j] - denom;
                } else {
                    run[j] += frac[j];
                }
            }
        }
        Ok(tile)
    }

    pub fn num_tpc_per_gpc(&self) -> [u32; 4] {
        let mut out = [0u32; 4];
        for gpc in 0..self.gpcs as usize {
            out[gpc / 8] |= u32::from(self.tpcs[gpc]) << ((gpc % 8) * 4);
        }
        out
    }

    pub fn floorsweeping(&self) -> GrFloorsweeping {
        let mut tpc_masks = [0; 8];
        for (gpc, dst) in tpc_masks.iter_mut().enumerate().take(self.gpcs as usize) {
            *dst = core::hint::black_box(self.tpc_mask(gpc));
        }
        GrFloorsweeping {
            gpc_mask: (1 << self.gpcs) - 1,
            tpc_masks,
        }
    }

    /// gf100_gr_init: vsc stream master, zcull (gf100_gr_init_zcull), active LTCs, ROP FBPs, SWDX PES mask.
    #[inline(never)]
    pub fn program_raster(
        &self,
        guard: &mut impl RegisterAccess<Error = i32>,
        mut note: impl FnMut(u32, u32),
    ) -> Result<(), i32> {
        guard.write_reg(gpc_register(0, 0x3018), 1)?;
        let total = u32::from(self.tpc_total);
        let tile = self.tiles()?;
        let zcull_limit = 0x0080_0000u32.div_ceil(total);
        let mut bank = [0u32; MAX_GPCS];
        // ZCULL_SM_IN_GPC_NUMBER_MAP0..3: Pascal has four (<= 32 TPCs); 0x418990.. raise GPC priv errors.
        for reg in 0..4u32 {
            let mut data = 0;
            for j in 0..8u32 {
                let i = (reg * 8 + j) as usize;
                if i >= total as usize {
                    break;
                }
                let gpc = tile[i] as usize;
                data |= bank[gpc] << (j * 4);
                bank[gpc] += 1;
            }
            guard.write_reg(0x418980 + reg * 4, data)?;
        }
        let mut pes = 0;
        for gpc in 0..self.gpcs as usize {
            guard.write_reg(
                gpc_register(gpc, 0x914),
                (u32::from(self.row_offset) << 8) | u32::from(self.tpcs[gpc]),
            )?;
            guard.write_reg(gpc_register(gpc, 0x910), 0x0004_0000 | total)?;
            guard.write_reg(gpc_register(gpc, 0x918), zcull_limit)?;
            pes |= (guard.read_reg(gpc_register(gpc, 0xc50))? & 0xf) << (4 * gpc);
        }
        guard.write_reg(0x41bfd4, zcull_limit)?;
        for (source, target) in [(0x100800, 0x4188ac), (0x100804, 0x41833c)] {
            let value = guard.read_reg(source)?;
            guard.write_reg(target, value)?;
        }
        for register in [0x408850, 0x408958] {
            let value = guard.read_reg(register)?;
            guard.write_reg(register, (value & !0xf) | u32::from(self.rops & 0xf))?;
        }
        // No init_swdx_pes_mask on GP100 (0x4181d0 is gp102+); the PES words are still read as
        // the generalised GP10x code did, which the passing hardware run kept.
        let _ = pes;
        note(0x4c47_006d, u32::from(self.gpcs) | total << 8);
        Ok(())
    }

    /// gp100_grctx_generate_attrib_cb_size (attrib_nr_max, rounded with `+ 128) & ~127`).
    fn attr_bytes(&self) -> u32 {
        let c = chip_gr();
        c.attr_cb_bytes(
            u32::from(self.tpc_total),
            u32::from(self.gpcs),
            u32::from(self.ppc_tpc_max),
        )
    }

    /// pagepool (gp100) + bundle (gm107) + attrib_cb (gp100) + attrib (gp100) + unkn (gk104).
    #[inline(never)]
    pub fn program_context_buffers(
        &self,
        guard: &mut impl RegisterAccess<Error = i32>,
        base: u64,
    ) -> Result<(), i32> {
        let c = chip_gr();
        let attr_bytes = self.attr_bytes();
        let attr_offset = BUNDLE_BYTES + PAGEPOOL_BYTES;
        if base & 0xfff != 0 || (attr_offset + attr_bytes) as usize > GOLDEN_BUFFER_BYTES {
            return Err(-22);
        }
        let bundle = (base >> 8) as u32;
        let pagepool = ((base + u64::from(BUNDLE_BYTES)) >> 8) as u32;
        let attr = ((base + u64::from(attr_offset)) >> 12) as u32;
        let state_limit = 0x180u32.min(BUNDLE_BYTES / 0x20);
        for (register, value) in [
            (0x40800c, pagepool),
            (0x408010, 0x8007_d800),
            (0x419004, pagepool),
            (0x419008, 0),
            (0x408004, bundle),
            (0x408008, 0x8000_0000 | BUNDLE_BYTES >> 8),
            (0x418e24, bundle),
            (0x418e28, 0x8000_0000 | BUNDLE_BYTES >> 8),
            (0x4064c8, state_limit << 16 | c.token_limit),
            (0x418810, 0x8000_0000 | attr),
            (0x419848, 0x1000_0000 | attr),
            (0x419c2c, 0x1000_0000 | attr),
            (0x419b00, attr),
            (0x419b04, 0x8000_0000 | attr_bytes >> 7),
            (0x405830, c.beta),
            (0x40585c, c.alpha),
            (0x4064c4, (c.alpha / 4) << 16 | 0xffff),
        ] {
            guard.write_reg(register, value)?;
        }
        let bs = c.beta * u32::from(self.ppc_tpc_max);
        let gs = c.beta_max * u32::from(self.ppc_tpc_max);
        let mut ao = 0u32;
        let mut bo = c.alpha_max * u32::from(self.tpc_total);
        let mut n = 0u32;
        for gpc in 0..self.gpcs as usize {
            for ppc in 0..c.ppc_nr {
                let slot = n;
                n += 1;
                if self.ppc_masks[gpc][ppc] == 0 {
                    continue;
                }
                let o = gpc_register(gpc, 0x3000 + ppc as u32 * 0x200);
                // gp100_grctx_generate_attrib: no GPC 0xc44 write, PPC +0xc0 = attrib size.
                guard.write_reg(o + 0xc0, bs)?;
                guard.write_reg(o + 0xf4, bo)?;
                guard.write_reg(o + 0xf0, bs)?;
                bo += gs;
                guard.write_reg(o + 0xe4, c.alpha * self.ppc_tpcs(gpc, ppc))?;
                guard.write_reg(o + 0xf8, ao)?;
                ao += c.alpha_max * self.ppc_tpcs(gpc, ppc);
                guard.write_reg(0x418ea0 + slot * 4, bs)?;
            }
        }
        guard.write_reg(0x418eec, 0)?;
        guard.write_reg(0x41befc, 0)?;
        for (register, bits) in [
            (0x418c6c, 1),
            (0x41980c, 0x10),
            (0x41be08, 4),
            (0x4064c0, 0x8000_0000),
            (0x405800, 0x0800_0000),
            (0x419c00, 8),
        ] {
            set_bits(guard, register, bits)?;
        }
        Ok(())
    }

    /// The PES masks as `gp100_sm_order` takes them (GP100 has two PES per GPC).
    pub fn pes_masks(&self) -> PesMasks {
        let mut masks = [[0u8; 2]; MAX_GPCS];
        for (gpc, dst) in masks.iter_mut().enumerate().take(self.gpcs as usize) {
            *dst = [self.ppc_masks[gpc][0], self.ppc_masks[gpc][1]];
        }
        PesMasks {
            gpcs: self.gpcs,
            masks,
        }
    }

    /// gf100_grctx_generate_floorsweep with gm107 sm_id, gf117 rop_mapping, gm200 dist_skip_table / r406500 /
    /// tpc_mask, gk104 gpc_tpc_nr, gp100 smid_config.
    ///
    /// SM ids follow `gp100_sm_order` (nouveau gv100_gr_oneinit_sm_id), as NVIDIA's driver numbers
    /// them. The per-TPC SM id registers (TPC 0x698, GPC 0xc10, TPC 0x088) are addressed by the
    /// non-PES-aware register index (nouveau gv100_grctx_generate_sm_id); the work distributor
    /// tables 0x405b60 / 0x405ba0 take the PES-aware TPC number (nvgpu gr_gv11b_load_smid_config,
    /// nouveau tu102_gr_init_fs).
    #[inline(never)]
    pub fn program_context_topology(
        &self,
        guard: &mut impl RegisterAccess<Error = i32>,
    ) -> Result<(), i32> {
        let c = chip_gr();
        let mut dist = [0u32; MAX_TPCS / 4 + 1];
        let mut gpc_ids = [0u32; 16];
        let pes = self.pes_masks();
        let order = pes.sm_order().ok_or(-19)?;
        if order.len() != usize::from(self.tpc_total) {
            return Err(-19);
        }
        for index in 0..order.len() {
            let slot = order.get(index).ok_or(-19)?;
            let gpc = usize::from(slot.gpc);
            let pes_tpc = u32::from(slot.pes_tpc);
            let tpc = pes.logical_tpc(gpc, pes_tpc).ok_or(-19)?;
            if gpc >= self.gpcs as usize || tpc >= u32::from(self.tpcs[gpc]) {
                return Err(-19);
            }
            let sm = index as u32;
            let tpc_base = gpc_register(gpc, 0x4000 + tpc * 0x800);
            guard.write_reg(tpc_base + 0x698, sm)?;
            guard.write_reg(gpc_register(gpc, 0xc10 + tpc * 4), sm)?;
            guard.write_reg(tpc_base + 0x088, sm)?;
            dist[(sm / 4) as usize] |= ((gpc as u32) << 4 | pes_tpc) << (8 * (sm % 4));
            let table = gpc + (c.gpc_nr * (pes_tpc / 4)) as usize;
            if table >= gpc_ids.len() {
                return Err(-19);
            }
            gpc_ids[table] |= sm << (8 * (pes_tpc % 4));
        }
        let counts = self.num_tpc_per_gpc();
        for index in 0..4u32 {
            guard.write_reg(0x405870 + index * 4, counts[index as usize])?;
            guard.write_reg(0x406028 + index * 4, counts[index as usize])?;
        }
        self.program_tile_mapping(guard)?;
        // gm200_grctx_generate_dist_skip_table
        let mut skip = [0u8; 32];
        for gpc in 0..self.gpcs as usize {
            for ppc in 0..c.ppc_nr {
                let mask = u32::from(self.ppc_masks[gpc][ppc]);
                let mut kept = mask;
                let mut n = self.ppc_tpcs(gpc, ppc);
                while n > u32::from(self.ppc_tpc_min) {
                    kept &= kept.wrapping_sub(1);
                    n -= 1;
                }
                skip[gpc] |= ((kept ^ mask) & 0xff) as u8;
            }
        }
        for index in 0..8usize {
            let word = u32::from_le_bytes([
                skip[index * 4],
                skip[index * 4 + 1],
                skip[index * 4 + 2],
                skip[index * 4 + 3],
            ]);
            guard.write_reg(0x4064d0 + index as u32 * 4, word)?;
        }
        guard.write_reg(0x406500, 0)?;
        guard.write_reg(
            0x405b00,
            u32::from(self.tpc_total) << 8 | u32::from(self.gpcs),
        )?;
        let mut tpc_mask = 0u32;
        for (gpc, count) in self.tpcs[..self.gpcs as usize].iter().enumerate() {
            tpc_mask |= ((1u32 << *count) - 1) << (gpc as u32 * c.tpc_nr);
        }
        guard.write_reg(0x4041c4, tpc_mask)?;
        for index in 0..u32::from(self.tpc_total).div_ceil(4) {
            guard.write_reg(0x405b60 + index * 4, dist[index as usize])?;
        }
        for (index, &value) in gpc_ids.iter().enumerate() {
            guard.write_reg(0x405ba0 + index as u32 * 4, value)?;
        }
        Ok(())
    }

    /// gf117_grctx_generate_rop_mapping
    #[inline(never)]
    fn program_tile_mapping(
        &self,
        guard: &mut impl RegisterAccess<Error = i32>,
    ) -> Result<(), i32> {
        let tpcs = u32::from(self.tpc_total);
        let tile = self.tiles()?;
        let mut packed = [0u32; 6];
        for (index, &gpc) in tile.iter().enumerate() {
            packed[index / 6] |= u32::from(gpc & 7) << ((index % 6) * 5);
        }
        let shift = tpcs.leading_zeros() - (u32::BITS - 5);
        let normalized = tpcs << shift;
        let mod_first = (32 % normalized) << 24;
        let mut mod_other = 0;
        for index in 0..6 {
            mod_other |= ((1 << (index + 6)) % normalized) << (index * 5);
        }
        let tile_config = tpcs << 8 | u32::from(self.row_offset);
        guard.write_reg(0x418bb8, tile_config)?;
        guard.write_reg(
            0x41bfd0,
            tile_config | normalized << 16 | shift << 21 | mod_first,
        )?;
        guard.write_reg(0x41bfe4, mod_other)?;
        guard.write_reg(0x4078bc, tile_config)?;
        for (index, value) in packed.into_iter().enumerate() {
            for register in [0x418b08, 0x41bf00, 0x40780c] {
                guard.write_reg(register + index as u32 * 4, value)?;
            }
        }
        Ok(())
    }

    #[inline(never)]
    pub fn initialize_exceptions(
        &self,
        guard: &mut impl RegisterAccess<Error = i32>,
    ) -> Result<(), i32> {
        for (register, value) in [
            (0x400100, u32::MAX),
            (0x40013c, u32::MAX),
            (0x400124, 2),
            (0x409c24, 0x000e_0002),
            (0x405848, 0xc000_0000),
        ] {
            guard.write_reg(register, value)?;
        }
        set_bits(guard, 0x40584c, 1)?;

        for register in [0x404000, 0x404600, 0x408030, 0x406018, 0x404490] {
            guard.write_reg(register, 0xc000_0000)?;
        }
        guard.write_reg(0x407020, 0x4000_0000)?;
        guard.write_reg(0x405840, 0xc000_0000)?;
        guard.write_reg(0x405844, 0x00ff_ffff)?;
        set_bits(guard, 0x419cc0, 8)?;
        for (gpc, count) in self.tpcs[..self.gpcs as usize].iter().enumerate() {
            for tpc in 0..u32::from(*count) {
                guard.write_reg(gpc_register(gpc, 0x448c + tpc * 0x800), 0xc000_0000)?;
            }
        }
        // gp100_gr_init_419c9c
        set_bits(guard, 0x419c9c, 0x0001_0000)?;
        set_bits(guard, 0x419c9c, 0x0002_0000)?;
        // gk104 init_ppc_exceptions: every present PPC
        for (gpc, masks) in self.ppc_masks[..self.gpcs as usize].iter().enumerate() {
            for (ppc, &mask) in masks[..chip_gr().ppc_nr].iter().enumerate() {
                if mask != 0 {
                    guard.write_reg(gpc_register(gpc, 0x3038 + ppc as u32 * 0x200), 0xc000_0000)?;
                }
            }
        }
        for (gpc, count) in self.tpcs[..self.gpcs as usize].iter().enumerate() {
            for offset in [0x420, 0x900, 0x1028, 0x824] {
                guard.write_reg(gpc_register(gpc, offset), 0xc000_0000)?;
            }
            for tpc in 0..u32::from(*count) {
                let base = gpc_register(gpc, 0x4000 + tpc * 0x800);
                for (offset, value) in [
                    (0x508, u32::MAX),
                    (0x50c, u32::MAX),
                    (0x224, 0xc000_0000),
                    (0x084, 0xc000_0000),
                    (0x430, 0xc000_0000),
                    (0x644, 0x00df_fffe),
                    (0x64c, 0x105),
                ] {
                    guard.write_reg(base + offset, value)?;
                }
            }
            guard.write_reg(gpc_register(gpc, 0x2c90), u32::MAX)?;
            guard.write_reg(gpc_register(gpc, 0x2c94), u32::MAX)?;
        }
        for rop in 0..u32::from(self.rops) {
            let base = 0x410000 + rop * 0x400;
            guard.write_reg(base + 0x144, 0x4000_0000)?;
            guard.write_reg(base + 0x070, 0x4000_0000)?;
            guard.write_reg(base + 0x204, u32::MAX)?;
            guard.write_reg(base + 0x208, u32::MAX)?;
        }
        for register in [0x400108, 0x400138, 0x400118, 0x400130, 0x40011c, 0x400134] {
            guard.write_reg(register, u32::MAX)?;
        }
        Ok(())
    }
}

const FIFO_ACCESS: u32 = 0x400500;
const FIFO_ACCESS_ENABLE: u32 = 0x0001_0001;
const GR_STATUS: u32 = 0x40060c;
const GR_ACTIVITY: u32 = 0x400700;
const IDLE_TIMEOUT: u32 = 0x404154;

/// Borrowed GP100 netlists. Construction validates every record before MMIO.
pub struct ContextInit<'a> {
    context: &'a [u8],
    bundles: &'a [u8],
    methods: &'a [u8],
}

impl<'a> ContextInit<'a> {
    pub fn new(context: &'a [u8], bundles: &'a [u8], methods: &'a [u8]) -> Result<Self, i32> {
        let (registers, remainder) = context.as_chunks::<12>();
        if registers.is_empty() || registers.len() > 4096 || !remainder.is_empty() {
            return Err(-22);
        }
        for record in registers {
            let address = word(&record[..4]);
            if !(0x400000..0x420000).contains(&address)
                || address & 3 != 0
                || word(&record[4..8]) != 0
            {
                return Err(-22);
            }
        }
        let (bundles_rows, remainder) = bundles.as_chunks::<8>();
        if bundles_rows.is_empty()
            || bundles_rows.len() > 4096
            || !remainder.is_empty()
            || bundles_rows
                .iter()
                .any(|record| word(&record[..4]) >= 0x20000)
        {
            return Err(-22);
        }
        let (method_rows, remainder) = methods.as_chunks::<8>();
        if method_rows.is_empty()
            || method_rows.len() > 4096
            || !remainder.is_empty()
            || method_rows.iter().any(|record| {
                let address = word(&record[..4]);
                address & 0xf000_0000 != 0 || !gp100_method_class_allowed(address as u16)
            })
        {
            return Err(-22);
        }
        Ok(Self {
            context,
            bundles,
            methods,
        })
    }

    #[inline(never)]
    pub fn program<I: RegisterAccess<Error = i32>>(
        &self,
        guard: &mut I,
        buffer_base: u64,
        mut wait: impl FnMut(&mut I, u32, u32) -> Result<(), i32>,
        mut note: impl FnMut(u32, u32),
    ) -> Result<(), i32> {
        let topology = Topology::read(guard, &mut note)?;
        // Starting FECS/GPCCS clears PGRAPH_FIFO access; Nouveau writes it again after the ctxsw boot,
        // before sw_ctx (mmiotrace on GP106; gf100_gr_intr ends every GR interrupt with this write,
        // engine/gr/gf100.c). Without it FE never drains the first GO_IDLE bundle: 0x40060c stays busy
        // and the golden context times out (-110).
        guard.write_reg(FIFO_ACCESS, FIFO_ACCESS_ENABLE)?;
        let (records, _) = self.context.as_chunks::<12>();
        for record in records {
            guard.write_reg(word(&record[..4]), word(&record[8..]))?;
        }
        wait(guard, GR_STATUS, 1)?;
        let saved_timeout = guard.read_reg(IDLE_TIMEOUT)?;
        guard.write_reg(IDLE_TIMEOUT, 0)?;
        let setup = topology
            .program_context_buffers(guard, buffer_base)
            .and_then(|()| topology.program_context_topology(guard))
            .and_then(|()| wait(guard, GR_STATUS, 1))
            .and_then(|()| self.program_bundles(guard, &mut wait));
        let timeout_restore = guard.write_reg(IDLE_TIMEOUT, saved_timeout);
        timeout_restore.and(setup)?;

        let (records, _) = self.methods.as_chunks::<8>();
        let mut previous = None;
        for record in records {
            let data = word(&record[4..]);
            if previous != Some(data) {
                guard.write_reg(0x40448c, data)?;
                previous = Some(data);
            }
            guard.write_reg(0x404488, 0x8000_0000 | word(&record[..4]))?;
        }
        let value = guard.read_reg(0x419a3c)?;
        guard.write_reg(0x419a3c, value & !0x14)?;
        wait(guard, GR_STATUS, 1)?;

        let pipe_count = topology.num_tpc_per_gpc()[0];
        if guard.read_reg(0x406028)? != pipe_count
            || guard.read_reg(0x408004)? != (buffer_base >> 8) as u32
            || guard.read_reg(0x408008)? != 0x8000_0030
        {
            return Err(-5);
        }
        note(0x4c47_00bd, records.len() as u32);
        Ok(())
    }

    #[inline(never)]
    fn program_bundles<I: RegisterAccess<Error = i32>>(
        &self,
        guard: &mut I,
        wait: &mut impl FnMut(&mut I, u32, u32) -> Result<(), i32>,
    ) -> Result<(), i32> {
        guard.write_reg(0x400208, 0x8000_0000)?;
        let result = (|| {
            let (records, _) = self.bundles.as_chunks::<8>();
            let mut previous = None;
            for record in records {
                let address = word(&record[..4]);
                let data = word(&record[4..]);
                if previous != Some(data) {
                    guard.write_reg(0x400204, data)?;
                    previous = Some(data);
                }
                guard.write_reg(0x400200, address)?;
                if address as u16 == 0xe100 {
                    wait(guard, GR_STATUS, 1)?;
                }
                wait(guard, GR_ACTIVITY, 4)?;
            }
            Ok(())
        })();
        guard.write_reg(0x400208, 0).and(result)
    }
}

fn word(bytes: &[u8]) -> u32 {
    u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
}
