// SPDX-License-Identifier: MIT
//! Hold HDA and its bound codecs awake only for the ELD RM command.
use super::{
    audio::{Transport, ELD},
    pushbuffer::control,
    Display,
};
use core::{
    ffi::{c_void, CStr},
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

// The caller pins the device via its PCI or device reference.
unsafe fn resume(dev: *mut b::device) -> bool {
    // SAFETY: RPM_GET_PUT increments usage even on resume failure.
    unsafe {
        if b::__pm_runtime_resume(dev, b::RPM_GET_PUT as i32) < 0 {
            let usage = AtomicI32::from_ptr(&raw mut (*dev).power.usage_count.counter);
            usage.fetch_sub(1, Ordering::Relaxed);
            return false;
        }
    }
    true
}

unsafe fn autosuspend(dev: *mut b::device) {
    // SAFETY: Each caller owns one successful runtime PM reference.
    unsafe { b::__pm_runtime_suspend(dev, (b::RPM_GET_PUT | b::RPM_ASYNC | b::RPM_AUTO) as i32) };
}

struct Codecs {
    devices: [*mut b::device; 8],
    count: usize,
}

impl Codecs {
    unsafe fn wake(dev: *mut b::device) -> Self {
        let mut codecs = Self {
            devices: [ptr::null_mut(); 8],
            count: 0,
        };
        // SAFETY: The sibling is an HD Audio controller pinned and resumed
        // by Hda. Hold its device mutex only while checking the bound driver.
        unsafe {
            b::mutex_lock(&raw mut (*dev).mutex);
            let driver = (*dev).driver;
            let ready = !driver.is_null()
                && !(*driver).name.is_null()
                && CStr::from_ptr((*driver).name.cast()) == c"snd_hda_intel";
            #[cfg(CONFIG_PM_SLEEP)]
            let ready = ready && !(*dev).power.is_suspended();
            b::mutex_unlock(&raw mut (*dev).mutex);
            if ready {
                b::device_for_each_child(dev, (&raw mut codecs).cast(), Some(Self::visit));
            }
        }
        codecs
    }

    unsafe extern "C" fn visit(child: *mut b::device, data: *mut c_void) -> i32 {
        // SAFETY: Linux pins child throughout the synchronous iteration.
        // Keep an independent device reference until after the ELD command.
        unsafe {
            let bus = (*child).bus;
            if bus.is_null()
                || (*bus).name.is_null()
                || CStr::from_ptr((*bus).name.cast()) != c"hdaudio"
            {
                return 0;
            }
            let codecs = &mut *data.cast::<Self>();
            if codecs.count == codecs.devices.len() {
                return 1;
            }
            b::get_device(child);
            if resume(child) {
                codecs.devices[codecs.count] = child;
                codecs.count += 1;
            } else {
                b::put_device(child);
            }
        }
        0
    }
}

impl Drop for Codecs {
    fn drop(&mut self) {
        for &child in &self.devices[..self.count] {
            // SAFETY: The child and runtime references were acquired together.
            unsafe {
                autosuspend(child);
                b::put_device(child);
            }
        }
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
        // SAFETY: Hda pins the controller until after the last PM put.
        unsafe {
            let dev = &raw mut (*hda.0).dev;
            if !resume(dev) {
                return false;
            }
            let codecs = Codecs::wake(dev);
            let ok = control(self.h_client, ELD, &mut params) == 0;
            drop(codecs);
            autosuspend(dev);
            ok
        }
    }
}
