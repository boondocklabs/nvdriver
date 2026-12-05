// SPDX-License-Identifier: MIT
//! Shared helpers for the source-derived GV100 binding evaluators.

mod clockmanager;
mod fuse;
mod gpu;
mod hal;
mod vbios;

#[derive(Clone, Copy)]
pub struct Input {
    pub chip: u16,
    pub chip_flags: u16,
    pub rm: u16,
}

pub type Slots = [u32; 0x8000 / 8];
pub type Selector = fn(&mut Slots, Input);

pub fn evaluate(selectors: &[Selector], input: Input) -> Slots {
    let mut slots = [0; 0x8000 / 8];
    for select in selectors {
        select(&mut slots, input);
    }
    slots
}

pub struct Report {
    pub start: usize,
    pub end: usize,
    pub functions: &'static [u32],
}

pub fn print_report(slots: &Slots, reports: &[Report]) {
    for report in reports {
        // The C oracle prints in candidate order, then by byte offset.
        let first = report.start / 8;
        let selected = &slots[first..report.end / 8];
        for function in report.functions {
            for (relative, _) in selected
                .iter()
                .enumerate()
                .filter(|(_, slot)| *slot == function)
            {
                let offset = 8 * (first + relative);
                println!("{offset:x} _nv{function:06}rm");
            }
        }
    }
}
pub(super) use clockmanager::_nv005865rm;
pub(super) use clockmanager::_nv005866rm;
pub(super) use clockmanager::_nv005867rm;
pub(super) use fuse::_nv005974rm;
pub(super) use gpu::_nv005948rm;
pub(super) use gpu::_nv005949rm;
pub(super) use gpu::_nv005950rm;
pub(super) use hal::_nv005978rm;
pub(super) use hal::_nv005980rm;
pub(super) use hal::_nv005982rm;
pub(super) use hal::_nv005984rm;
pub(super) use vbios::_nv006018rm;
