// SPDX-License-Identifier: MIT
//! Hold the sibling HDA function awake only for the ELD RM command.
use super::{
    audio::{Transport, ELD},
    pushbuffer::control,
    Display,
};
use core::{
    ptr,
    sync::atomic::{AtomicI32, Ordering},
};
use kernel::bindings as b;

struct Hda(*mut b::pci_dev);

impl Hda {
    fn sibling(display: &Display) -> Option<Self> {
        let os = display.caps.os_device_ptr.cast::<b::device>();
        // The display session pins the GPU until all audio state has been drained.
        unsafe {
            if os.is_null() || !ptr::eq((*os).bus, &raw const b::pci_bus_type) {
                return None;
            }
            let gpu = kernel::container_of!(os, b::pci_dev, dev);
            if (*gpu).bus.is_null() {
                return None;
            }
            let function = b::pci_get_slot((*gpu).bus, ((*gpu).devfn & !7) as u32 | 1);
            if function.is_null() {
                return None;
            }
            let sibling = Self(function);
            ((*function).class >> 8 == 0x0403).then_some(sibling)
        }
    }
}

impl Drop for Hda {
    fn drop(&mut self) {
        unsafe { b::pci_dev_put(self.0) }
    }
}

impl Transport for Display {
    fn stream(&self, command: u32, mut params: [u32; 3]) -> bool {
        control(self.h_client, command, &mut params) == 0
    }

    fn eld(&self, mut params: [u8; 120]) -> bool {
        let Some(hda) = Hda::sibling(self) else {
            return control(self.h_client, ELD, &mut params) == 0;
        };
        // __pm_runtime_resume with RPM_GET_PUT increments usage even on failure.
        unsafe {
            let dev = &raw mut (*hda.0).dev;
            if b::__pm_runtime_resume(dev, b::RPM_GET_PUT as i32) < 0 {
                let usage = AtomicI32::from_ptr(&raw mut (*dev).power.usage_count.counter);
                usage.fetch_sub(1, Ordering::Relaxed);
                return false;
            }
            let ok = control(self.h_client, ELD, &mut params) == 0;
            b::__pm_runtime_suspend(dev, (b::RPM_GET_PUT | b::RPM_ASYNC | b::RPM_AUTO) as i32);
            ok
        }
    }
}
