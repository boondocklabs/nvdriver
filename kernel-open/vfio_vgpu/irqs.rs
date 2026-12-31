// SPDX-License-Identifier: GPL-2.0-only
//! Decode the VFIO_DEVICE_SET_IRQS operation before modifying MSI/MSI-X state.

const DATA_NONE: u32 = 1 << 0;
const DATA_BOOL: u32 = 1 << 1;
const DATA_EVENTFD: u32 = 1 << 2;
const ACTION_MASK: u32 = 1 << 3;
const ACTION_UNMASK: u32 = 1 << 4;
const ACTION_TRIGGER: u32 = 1 << 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IrqOp {
    Unsupported,
    Disable,
    EventFds,
    Loopback,
}

impl IrqOp {
    pub const fn decode(flags: u32, count: u32) -> Self {
        if flags & (ACTION_MASK | ACTION_UNMASK | ACTION_TRIGGER) != ACTION_TRIGGER {
            return Self::Unsupported;
        }
        match flags & (DATA_NONE | DATA_BOOL | DATA_EVENTFD) {
            DATA_EVENTFD => Self::EventFds,
            DATA_NONE if count == 0 => Self::Disable,
            DATA_NONE | DATA_BOOL => Self::Loopback,
            _ => Self::Unsupported,
        }
    }
}
