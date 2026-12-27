// SPDX-License-Identifier: MIT
//! GP104 SEC2, WPR and PMU register fixture for warm recovery tests.

use super::{INVALID, IO, REGISTERS};

#[derive(Default)]
pub(super) struct Gp104 {
    boot0: u32,
    devinit: u32,
    fuse_seed: u32,
    fail_uuid: bool,
    fail_devinit: bool,
    sec2_halted: bool,
    irq: u32,
    pramin: u32,
    pramin_writes: u32,
    display_fuse: u32,
    fail_pramin_at: Option<u32>,
    wpr_index: usize,
    wpr: [u32; 4],
    pdb: [u32; 2],
    unmap_pdb: [u32; 2],
    unmaps: u32,
    carve_writes: u32,
}

impl Gp104 {
    pub(super) fn read(&self, offset: u64) -> Result<u32, i32> {
        match offset {
            0 => Ok(self.boot0),
            0xa00 => Ok(0x140a_1000),
            0x2125c..=0x21274 if self.fail_uuid => Err(IO),
            0x2125c..=0x21274 => Ok(self.fuse_seed.wrapping_add(((offset - 0x2125c) / 4) as u32)),
            0x2240c if self.fail_devinit => Err(IO),
            0x2240c => Ok(self.devinit),
            0x87100 => Ok(if self.sec2_halted { 0x10 } else { 0 }),
            0x87004 => Ok(self.irq),
            0x100cbc | 0x10ac08 => Ok(0),
            0x100cd4 => Ok(self.wpr[self.wpr_index]),
            0x1700 => Ok(self.pramin),
            0x1373a0 => Ok(8),
            0x21c04 => Ok(self.display_fuse),
            0x700000..=0x7fffff | 0x12006c | 0x1221fc | 0x10a3c0
            | 0x10a480 | 0x10a484 | 0x10a4a0 | 0x10a4a4 => Ok(0),
            0x10a3c4 => Ok(0x10),
            _ => Err(INVALID),
        }
    }

    pub(super) fn write(&mut self, offset: u64, value: u32) -> Result<(), i32> {
        match offset {
            0x87004 => self.irq = value,
            0x100cb8 => self.pdb[0] = value,
            0x100cec => self.pdb[1] = value,
            0x100cbc => {
                self.unmaps += 1;
                self.unmap_pdb = self.pdb;
            }
            0x100cd4 => self.wpr_index = (value & 3) as usize,
            0x1700 => {
                if let Some(n) = self.fail_pramin_at.take() {
                    if n <= 1 {
                        return Err(IO);
                    }
                    self.fail_pramin_at = Some(n - 1);
                }
                self.pramin = value;
                self.pramin_writes += 1;
            }
            0x700000..=0x7fffff | 0x87100 | 0x87130 => self.carve_writes += 1,
            _ => (),
        }
        Ok(())
    }
}

fn with<T>(f: impl FnOnce(&mut Gp104) -> T) -> T {
    let mut regs = REGISTERS.lock().unwrap();
    f(regs
        .gp104
        .as_mut()
        .expect("GP104 register fixture is disabled"))
}

// These functions are called from a separate Rust test crate.
#[unsafe(no_mangle)]
pub fn fixture_gp104_enable(boot0: u32, devinit: u32, fuse_seed: u32, sec2_halted: bool) {
    REGISTERS.lock().unwrap().gp104 = Some(Gp104 {
        boot0,
        devinit,
        fuse_seed,
        sec2_halted,
        ..Default::default()
    });
}

#[unsafe(no_mangle)]
pub fn fixture_gp104_disable() {
    REGISTERS.lock().unwrap().gp104 = None;
}

#[unsafe(no_mangle)]
pub fn fixture_gp104_set_fail_uuid(fail: bool) {
    with(|g| g.fail_uuid = fail);
}

#[unsafe(no_mangle)]
pub fn fixture_gp104_set_fail_devinit(fail: bool) {
    with(|g| g.fail_devinit = fail);
}

#[unsafe(no_mangle)]
pub fn fixture_gp104_set_devinit(word: u32) {
    with(|g| g.devinit = word);
}

#[unsafe(no_mangle)]
pub fn fixture_gp104_set_sec2_halted(halted: bool) {
    with(|g| g.sec2_halted = halted);
}

#[unsafe(no_mangle)]
pub fn fixture_gp104_set_pramin_window(win: u32, fail: bool, at: u32) {
    with(|g| {
        g.pramin = win;
        g.fail_pramin_at = fail.then_some(at);
    });
}

#[unsafe(no_mangle)]
pub fn fixture_gp104_pramin_window() -> u32 {
    with(|g| g.pramin)
}

#[unsafe(no_mangle)]
pub fn fixture_gp104_set_wpr_words(i0: u32, i1: u32, i2: u32, i3: u32) {
    with(|g| g.wpr = [i0, i1, i2, i3]);
}

#[unsafe(no_mangle)]
pub fn fixture_gp104_reset_counters() {
    with(|g| {
        g.carve_writes = 0;
        g.pramin_writes = 0;
        g.unmaps = 0;
        g.pdb = [0; 2];
        g.unmap_pdb = [0; 2];
    });
}

#[unsafe(no_mangle)]
pub fn fixture_gp104_carve_writes_count() -> u32 {
    with(|g| g.carve_writes)
}

#[unsafe(no_mangle)]
pub fn fixture_gp104_unmaps_count() -> u32 {
    with(|g| g.unmaps)
}

#[unsafe(no_mangle)]
pub fn fixture_gp104_mmu_pdb_lo_value() -> u32 {
    with(|g| g.unmap_pdb[0])
}

#[unsafe(no_mangle)]
pub fn fixture_gp104_mmu_pdb_hi_value() -> u32 {
    with(|g| g.unmap_pdb[1])
}

#[unsafe(no_mangle)]
pub fn fixture_gp104_sec2_irq_value() -> u32 {
    with(|g| g.irq)
}

#[unsafe(no_mangle)]
pub fn fixture_gp104_set_display_fuse(word: u32) {
    with(|g| g.display_fuse = word);
}

#[unsafe(no_mangle)]
pub fn fixture_gp104_pramin_writes_count() -> u32 {
    with(|g| g.pramin_writes)
}
