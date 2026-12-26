// SPDX-License-Identifier: GPL-2.0
//! Disposable guest-only producer. No PCI devices are required.
use kernel::prelude::*;

mod trace;

module! {
    type: Probe,
    name: "probe",
    authors: ["nvdriver contributors"],
    description: "nvdriver tracefs smoke test",
    license: "GPL",
}

struct Probe;

impl kernel::Module for Probe {
    fn init(_: &'static ThisModule) -> Result<Self> {
        trace::semsurf(trace::Sem::WaiterRegister, 42, 1, 1 << 48, 7, 0);
        trace::semsurf(trace::Sem::FenceTimeout, 42, 1, 1 << 48, 0, -16);
        trace::flip(trace::Flip::Commit, 2, 0x123, 1, 0);
        trace::semsurf(trace::Sem::WaitOn, (1 << 44) + 9, 2, 11, (1 << 52) + 3, 0);
        trace::failure(trace::Failure::RmFree, 64, 0);
        trace::timeout(-110, 77);
        Ok(Self)
    }
}
