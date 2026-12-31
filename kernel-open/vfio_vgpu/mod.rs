// SPDX-License-Identifier: GPL-2.0-only
//! VFIO variant interfaces shared with the PF mediator. No VF is registered
//! until a VFIO implementation supplies its device, callbacks and retry work.

pub mod bridge;
pub mod irqs;
pub mod retirement;
