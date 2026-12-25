// SPDX-License-Identifier: MIT
//! Coarse-grained runtime PM. A generation identifies one probe, even across
//! an unbind/rebind of the same PCI device. Never resume under a node lock.
use super::{bindings as b, Lease, EBUSY, ENODEV};
use crate::gpu_owner_native::params;
use core::{pin::Pin, ptr};

pub(crate) fn delay() -> Option<i32> {
    if !cfg!(CONFIG_PM) || !params::rtd3_enabled() {
        return None;
    }
    i32::try_from(params::rtd3_delay()).ok()
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Binding(u64);

struct Slot {
    device: *mut b::pci_dev,
    pci: *mut Lease,
    id: Binding,
    users: u32,
    waking: u32,
    retiring: bool,
}

// The probe owns both pointers until retire drains all waking callers.
unsafe impl Send for Slot {}
impl Slot {
    const EMPTY: Self = Self {
        device: ptr::null_mut(),
        pci: ptr::null_mut(),
        id: Binding(0),
        users: 0,
        waking: 0,
        retiring: false,
    };
}

struct Registry {
    epoch: u64,
    slots: [Slot; 32],
}

impl Registry {
    fn lookup(&mut self, id: Binding) -> Option<&mut Slot> {
        self.slots.iter_mut().find(|s| s.id == id && id.0 != 0)
    }

    fn register(&mut self, device: *mut b::pci_dev, pci: *mut Lease) -> Result<(), i32> {
        let slot = self
            .slots
            .iter_mut()
            .find(|s| s.device.is_null())
            .ok_or(EBUSY)?;
        self.epoch = self.epoch.checked_add(1).ok_or(EBUSY)?;
        *slot = Slot {
            device,
            pci,
            id: Binding(self.epoch),
            ..Slot::EMPTY
        };
        Ok(())
    }
}

kernel::sync::global_lock! {
    unsafe(uninit) static TABLE: Mutex<Registry> = Registry {
        epoch: 0, slots: [const { Slot::EMPTY }; 32],
    };
}

pub(crate) unsafe fn init() {
    unsafe { TABLE.init() };
}

pub(crate) unsafe fn register(device: *mut b::pci_dev, pci: *mut Lease) -> Result<(), i32> {
    if delay().is_none() {
        return Ok(());
    }
    TABLE.lock().register(device, pci)
}

pub(crate) fn binding(device: *mut b::pci_dev) -> Result<Option<Binding>, i32> {
    if device.is_null() || delay().is_none() {
        return Ok(None);
    }
    TABLE
        .lock()
        .slots
        .iter()
        .find(|s| s.device == device && !s.retiring)
        .map(|s| Some(s.id))
        .ok_or(ENODEV)
}

#[cfg(CONFIG_PM)]
unsafe fn put(dev: *mut b::device) {
    unsafe {
        ptr::write_volatile(&raw mut (*dev).power.last_busy, b::ktime_get_mono_fast_ns());
        b::__pm_runtime_suspend(dev, (b::RPM_GET_PUT | b::RPM_AUTO | b::RPM_ASYNC) as i32);
    }
}

pub(crate) unsafe fn arm(dev: *mut b::device) {
    #[cfg(CONFIG_PM)]
    if let Some(ms) = delay() {
        unsafe {
            b::pm_runtime_set_autosuspend_delay(dev, ms);
            b::__pm_runtime_use_autosuspend(dev, true);
            b::pm_runtime_allow(dev);
            put(dev);
        }
    }
}

pub(crate) unsafe fn disarm(dev: *mut b::device) {
    #[cfg(CONFIG_PM)]
    if delay().is_some() {
        unsafe {
            // Return the usage reference expected by the PCI core at removal.
            b::__pm_runtime_resume(dev, b::RPM_GET_PUT as i32);
            b::pm_runtime_forbid(dev);
            b::__pm_runtime_use_autosuspend(dev, false);
        }
    }
}

pub(crate) fn retire(device: *mut b::pci_dev) {
    if delay().is_none() {
        return;
    }
    loop {
        let mut table = TABLE.lock();
        let Some(slot) = table.slots.iter_mut().find(|s| s.device == device) else {
            return;
        };
        slot.retiring = true;
        if slot.waking == 0 {
            #[cfg(CONFIG_PM)]
            for _ in 0..slot.users {
                super::put_noidle(unsafe { &*slot.pci });
            }
            *slot = Slot::EMPTY;
            return;
        }
        drop(table);
        unsafe { b::msleep(1) };
    }
}

pub(crate) struct Hold(Binding);
impl Drop for Hold {
    fn drop(&mut self) {
        release(self.0);
    }
}

fn release(id: Binding) {
    let mut table = TABLE.lock();
    if let Some(slot) = table.lookup(id) {
        if slot.users != 0 {
            slot.users -= 1;
            #[cfg(CONFIG_PM)]
            unsafe {
                put(&raw mut (*slot.device).dev)
            };
        }
    }
}

// Only under NodeLock after the file generation check, or for a kernel
// client whose close is drained before removal unpublishes the node.
pub(crate) fn close(device: *mut b::pci_dev) {
    if let Ok(Some(id)) = binding(device) {
        release(id);
    }
}

impl Binding {
    pub(crate) fn wake(self) -> Result<Hold, i32> {
        let pci = {
            let mut table = TABLE.lock();
            let slot = table.lookup(self).filter(|s| !s.retiring).ok_or(ENODEV)?;
            slot.waking = slot.waking.checked_add(1).ok_or(EBUSY)?;
            slot.pci
        };
        // A callback can open another GPU file. Never hold TABLE across it.
        let rc = unsafe { super::nv_rs_pci_power_get(pci.cast()) };
        let mut table = TABLE.lock();
        let slot = table.lookup(self).ok_or(ENODEV)?;
        slot.waking -= 1;
        if rc != 0 {
            return Err(rc);
        }
        if slot.retiring || slot.users == u32::MAX {
            unsafe { super::nv_rs_pci_power_put(pci.cast()) };
            return Err(ENODEV);
        }
        slot.users += 1;
        Ok(Hold(self))
    }
}

// Export runs under NodeLock. Return EAGAIN so callers can unpin, drop
// that lock, wake this binding and resolve the request once more.
pub(crate) fn active(device: *mut b::pci_dev) -> Result<Option<Hold>, i32> {
    let Some(id) = binding(device)? else {
        return Ok(None);
    };
    let mut table = TABLE.lock();
    let slot = table.lookup(id).filter(|s| !s.retiring).ok_or(ENODEV)?;
    if slot.users == u32::MAX {
        return Err(EBUSY);
    }
    #[cfg(CONFIG_PM)]
    if unsafe { b::pm_runtime_get_if_active(&raw mut (*device).dev) } <= 0 {
        return Err(-(b::EAGAIN as i32));
    }
    slot.users += 1;
    Ok(Some(Hold(id)))
}

pub(crate) unsafe fn park(pci: *mut Lease) {
    #[cfg(CONFIG_PM)]
    unsafe {
        put((*pci).dev())
    };
}

pub(crate) unsafe fn unpark(pci: *mut Lease) {
    #[cfg(CONFIG_PM)]
    super::usage_count(unsafe { &*pci }).fetch_add(1, core::sync::atomic::Ordering::Relaxed);
}
