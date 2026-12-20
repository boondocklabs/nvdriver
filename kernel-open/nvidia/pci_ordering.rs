// SPDX-License-Identifier: MIT
//! Only advertise relaxed ordering to GSP after DEVCTL confirms the bit.
//! Restoration ownership is separate from firmware visibility.
#[derive(Default, Debug, PartialEq)]
pub(crate) struct State {
    pub(super) active: bool,
    restore: bool,
}
fn permitted(mode: u32, forbidden: impl FnOnce() -> bool) -> bool {
    match mode {
        1 => !forbidden(),
        2 => true,
        _ => false,
    }
}
fn configure(
    pending: bool,
    mut read: impl FnMut() -> Option<bool>,
    enable: impl FnOnce() -> bool,
) -> State {
    match read() {
        None => State {
            active: false,
            restore: pending,
        },
        Some(true) => State {
            active: true,
            restore: pending,
        },
        Some(false) if enable() => {
            // A failed verification read is ambiguous. Keep the restoration obligation.
            let verified = read();
            State {
                active: verified == Some(true),
                restore: verified != Some(false),
            }
        }
        Some(false) => State::default(),
    }
}

#[cfg(nv_rs_unified)]
pub(crate) use native::{drain, open, release};
#[cfg(nv_rs_unified)]
mod native {
    use super::super::{bindings as b, disconnected, RetainedGuard};
    use super::*;
    use core::ptr;
    type Dev = *mut b::pci_dev;
    const DEVCTL: i32 = 8;
    const RELAX: u16 = 1 << 4;

    // Each pending entry owns a pci_dev reference. Reserve space *before*
    // changing config so a release under memory pressure can always defer.
    struct Entry {
        dev: Dev,
        leased: bool,
    }
    static mut SLOTS: [Entry; 32] = [const {
        Entry {
            dev: ptr::null_mut(),
            leased: false,
        }
    }; 32];
    unsafe fn forbidden(mut dev: Dev) -> bool {
        unsafe {
            for _ in 0..32 {
                if (*dev).dev_flags
                    & b::pci_dev_flags_PCI_DEV_FLAGS_NO_RELAXED_ORDERING as b::pci_dev_flags_t
                    != 0
                {
                    return true;
                }
                let bus = (*dev).bus;
                if bus.is_null() || (*bus).self_.is_null() || (*bus).self_ == dev {
                    return false;
                }
                dev = (*bus).self_;
            }
            true
        }
    }
    unsafe fn read(dev: Dev) -> Option<bool> {
        let mut word = 0u16;
        let rc = unsafe { b::pcie_capability_read_word(dev, DEVCTL, &mut word) };
        (rc == 0 && word != 0xffff).then_some(word & RELAX != 0)
    }
    unsafe fn clear(dev: Dev) -> bool {
        unsafe {
            if disconnected(dev) {
                return true;
            }
            (0..2).any(|_| {
                b::pcie_capability_clear_and_set_word_unlocked(dev, DEVCTL, RELAX, 0) == 0
                    && read(dev) == Some(false)
            })
        }
    }
    impl Entry {
        unsafe fn drop_ref(&mut self) {
            unsafe { b::pci_dev_put(self.dev) };
            self.dev = ptr::null_mut();
            self.leased = false;
        }
    }
    pub(crate) unsafe fn open(dev: Dev) -> State {
        let mode = crate::gpu_owner_native::params::ro_mode();
        if mode == 0 || unsafe { (*dev).pcie_cap } == 0 {
            return State::default();
        }
        let _guard = RetainedGuard::lock();
        unsafe {
            let slots = &mut *(&raw mut SLOTS);
            let prior = slots.iter().position(|e| e.dev == dev);
            let Some(index) = prior.or_else(|| slots.iter().position(|e| e.dev.is_null())) else {
                return State::default();
            };
            let slot = &mut slots[index];
            if slot.leased {
                return State::default();
            }
            if !permitted(mode, || forbidden(dev)) {
                if prior.is_some() && clear(dev) {
                    slot.drop_ref()
                }
                return State::default();
            }
            let state = configure(
                prior.is_some(),
                || read(dev),
                || b::pcie_capability_clear_and_set_word_unlocked(dev, DEVCTL, 0, RELAX) == 0,
            );
            if state.restore {
                if prior.is_none() {
                    slot.dev = b::pci_dev_get(dev)
                }
                slot.leased = true;
            } else if prior.is_some() {
                slot.drop_ref()
            }
            state
        }
    }
    pub(crate) unsafe fn release(dev: Dev, state: &State) {
        if !state.restore {
            return;
        }
        let _guard = RetainedGuard::lock();
        unsafe {
            if let Some(slot) = (&mut *(&raw mut SLOTS)).iter_mut().find(|e| e.dev == dev) {
                slot.leased = false;
                if clear(dev) {
                    slot.drop_ref()
                } else {
                    kernel::pr_warn!("PCIe relaxed ordering restore deferred\n")
                }
            }
        }
    }
    // Driver unregistered and owner queue drained. Never touch another driver's device.
    pub(crate) fn drain() {
        unsafe {
            for slot in &mut *(&raw mut SLOTS) {
                let dev = slot.dev;
                if dev.is_null() || slot.leased {
                    continue;
                }
                b::mutex_lock(&raw mut (*dev).dev.mutex);
                if (*dev).driver.is_null() && (*dev).pcie_cap != 0 && !clear(dev) {
                    kernel::pr_warn!("PCIe relaxed ordering restore failed\n")
                }
                b::mutex_unlock(&raw mut (*dev).dev.mutex);
                slot.drop_ref();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn policy() {
        assert!(!permitted(0, || panic!()));
        assert!(!permitted(1, || true));
        assert!(permitted(1, || false));
        assert!(permitted(2, || panic!()));
        assert!(!permitted(3, || panic!()));
    }
    #[test]
    fn firmware_and_deferred_ownership() {
        for pending in [false, true] {
            assert_eq!(
                configure(pending, || Some(true), || panic!()),
                State {
                    active: true,
                    restore: pending
                }
            );
            assert_eq!(
                configure(pending, || None, || panic!()),
                State {
                    active: false,
                    restore: pending
                }
            );
        }
    }
    #[test]
    fn verify_before_advertising() {
        for result in [Some(true), Some(false), None] {
            let mut reads = [Some(false), result].into_iter();
            let s = configure(false, || reads.next().unwrap(), || true);
            assert_eq!(s.active, result == Some(true));
            assert_eq!(s.restore, result != Some(false));
        }
        assert_eq!(configure(false, || Some(false), || false), State::default());
    }
}
