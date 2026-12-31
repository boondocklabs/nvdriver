// SPDX-License-Identifier: MIT

//! Simulated PCI lifetime and negotiated coherent DMA mask.

use core::{alloc::Layout, cell::UnsafeCell, ffi::c_void, ptr};
use std::{
    alloc::alloc,
    sync::{
        atomic::{AtomicBool, AtomicPtr, Ordering},
        Mutex,
    },
};

use super::{bindings::device, coherent};

struct State {
    references: u32,
    dma_users: u32,
    bits: u32,
    removed: bool,
    bus_master: bool,
    dsn: u64,
}

struct Pci {
    state: Mutex<State>,
    mask: UnsafeCell<u64>,
    device: UnsafeCell<device>,
}

#[unsafe(no_mangle)]
unsafe extern "C" fn nv_rs_pci_dsn(pci: *mut c_void) -> u64 {
    // SAFETY: the test holds the PCI fixture alive through this operation.
    unsafe { pci.cast::<Pci>().as_ref() }.map_or(0, |pci| pci.state.lock().unwrap().dsn)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn fixture_pci_set_dsn(pci: *mut c_void, dsn: u64) {
    // SAFETY: the fixture owner supplies a live simulated PCI handle.
    unsafe { &(*pci.cast::<Pci>()).state }.lock().unwrap().dsn = dsn;
}

#[unsafe(no_mangle)]
unsafe extern "C" fn nv_rs_pci_upstream_identity(
    _: *mut c_void,
    bdf_key: *mut u64,
    vid_did: *mut u32,
    dsn: *mut u64,
) -> i32 {
    // SAFETY: each optional output, when provided, is writable by the fixture.
    unsafe {
        if !bdf_key.is_null() {
            bdf_key.write((1 << 63) | 0x10);
        }
        if !vid_did.is_null() {
            vid_did.write(0x8086_1234);
        }
        if !dsn.is_null() {
            dsn.write(0);
        }
    }
    0
}

#[unsafe(no_mangle)]
extern "C" fn nv_rs_pci_bridge_identity_present(vid_did: u32, _: u64) -> i32 {
    if matches!(vid_did, 0 | u32::MAX) { -22 } else { 0 }
}

static CURRENT: AtomicPtr<Pci> = AtomicPtr::new(ptr::null_mut());

#[unsafe(no_mangle)]
extern "C" fn fixture_pci_create() -> *mut c_void {
    let initial_mask = (1_u64 << 40) - 1;
    let pci = unsafe { alloc(Layout::new::<Pci>()) }.cast::<Pci>();
    if pci.is_null() {
        return ptr::null_mut();
    }
    unsafe {
        pci.write(Pci {
            state: Mutex::new(State {
                references: 1,
                dma_users: 0,
                bits: 0,
                removed: false,
                bus_master: false,
                dsn: 0,
            }),
            mask: UnsafeCell::new(initial_mask),
            device: UnsafeCell::new(device {
                dma_mask: ptr::null_mut(),
                coherent_dma_mask: initial_mask,
                refs: core::sync::atomic::AtomicU32::new(0),
            }),
        });
        (*(*pci).device.get()).dma_mask = (*pci).mask.get();
    }
    CURRENT.store(pci, Ordering::Release);
    pci.cast()
}

#[unsafe(no_mangle)]
unsafe extern "C" fn fixture_pci_close(pci: *mut c_void) -> i32 {
    if coherent::fixture_live_dma() != 0 {
        return -16;
    }
    let pci = pci.cast::<Pci>();
    {
        let state = unsafe { &(*pci).state }.lock().unwrap();
        if state.references != 1 || state.dma_users != 0 {
            return -16;
        }
    }
    let _ = CURRENT.compare_exchange(pci, ptr::null_mut(), Ordering::AcqRel, Ordering::Acquire);
    // The caller has stopped any further fixture operations on this handle.
    unsafe { drop(Box::from_raw(pci)) };
    0
}

#[unsafe(no_mangle)]
extern "C" fn fixture_fifo_restore_pci(pci: *mut c_void) {
    CURRENT.store(pci.cast(), Ordering::Release);
}

#[unsafe(no_mangle)]
unsafe extern "C" fn fixture_dma_remove_current_pci() {
    let pci = CURRENT.load(Ordering::Acquire);
    assert!(!pci.is_null());
    unsafe { fixture_dma_set_removed(pci.cast(), true) };
}

#[unsafe(no_mangle)]
unsafe extern "C" fn fixture_dma_set_removed(pci: *mut c_void, removed: bool) {
    unsafe { &(*pci.cast::<Pci>()).state }
        .lock()
        .unwrap()
        .removed = removed;
}

#[unsafe(no_mangle)]
unsafe extern "C" fn fixture_pci_remove(pci: *mut c_void) {
    unsafe { fixture_dma_set_removed(pci, true) };
}

#[unsafe(no_mangle)]
unsafe extern "C" fn fixture_pci_is_removed(pci: *const c_void) -> bool {
    unsafe { &(*pci.cast::<Pci>()).state }
        .lock()
        .unwrap()
        .removed
}

#[unsafe(no_mangle)]
unsafe extern "C" fn fixture_dma_ref_count(pci: *const c_void) -> u32 {
    unsafe { &(*pci.cast::<Pci>()).state }
        .lock()
        .unwrap()
        .references
}

#[unsafe(no_mangle)]
unsafe extern "C" fn fixture_dma_user_count(pci: *const c_void) -> u32 {
    unsafe { &(*pci.cast::<Pci>()).state }
        .lock()
        .unwrap()
        .dma_users
}

#[unsafe(no_mangle)]
unsafe extern "C" fn nv_rs_pci_get(pci: *mut c_void) -> bool {
    let Some(pci) = (unsafe { pci.cast::<Pci>().as_ref() }) else {
        return false;
    };
    let mut state = pci.state.lock().unwrap();
    if state.references == 0 {
        return false;
    }
    state.references += 1;
    true
}

#[unsafe(no_mangle)]
unsafe extern "C" fn nv_rs_pci_put(pci: *mut c_void) {
    let mut state = unsafe { &(*pci.cast::<Pci>()).state }.lock().unwrap();
    assert!(state.references > 0);
    state.references -= 1;
}

#[unsafe(no_mangle)]
unsafe extern "C" fn nv_rs_pci_device(pci: *mut c_void) -> *mut device {
    unsafe { (*pci.cast::<Pci>()).device.get() }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn nv_rs_pci_is_removed(pci: *mut c_void) -> bool {
    unsafe { fixture_pci_is_removed(pci) }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn nv_rs_pci_dma_acquire(pci: *mut c_void, bits: u32) -> i32 {
    if !(32..=64).contains(&bits) {
        return -22;
    }
    let pci = unsafe { &*pci.cast::<Pci>() };
    let mut state = pci.state.lock().unwrap();
    if state.removed {
        return -19;
    }
    if state.dma_users == 0 {
        let mask = u64::MAX >> (64 - bits);
        // No simulator DMA lease can be reading the previous mask here.
        unsafe {
            pci.mask.get().write(mask);
            (*pci.device.get()).coherent_dma_mask = mask;
        }
        state.bits = bits;
    } else if state.bits != bits {
        return -16;
    }
    state.dma_users += 1;
    0
}

#[unsafe(no_mangle)]
unsafe extern "C" fn nv_rs_pci_dma_release(pci: *mut c_void) {
    let mut state = unsafe { &(*pci.cast::<Pci>()).state }.lock().unwrap();
    assert!(state.dma_users > 0);
    state.dma_users -= 1;
}

static DMA_PENDING: AtomicBool = AtomicBool::new(false);

#[unsafe(no_mangle)]
unsafe extern "C" fn nv_rs_pci_quiesce_retained_dma(pci: *mut c_void) -> i32 {
    if pci.is_null() { return -22; }
    if unsafe { fixture_pci_is_removed(pci) } { return -19; }
    if DMA_PENDING.load(Ordering::Relaxed) { -110 } else { 0 }
}


#[unsafe(no_mangle)]
extern "C" fn fixture_set_dma_pending(pending: bool) {
    DMA_PENDING.store(pending, Ordering::Relaxed);
}

#[unsafe(no_mangle)]
unsafe extern "C" fn nv_rs_pci_retain_devinit_dma(pci: *const c_void) {
    assert!(!unsafe { fixture_pci_is_removed(pci) });
}

#[unsafe(no_mangle)]
unsafe extern "C" fn nv_rs_pci_drain_removed_dma(pci: *const c_void) -> i32 {
    if unsafe { fixture_pci_is_removed(pci) } && !DMA_PENDING.load(Ordering::Relaxed) {
        0
    } else {
        -16
    }
}

pub(super) unsafe fn command(pci: *mut c_void) -> Result<u32, i32> {
    let pci = unsafe { pci.cast::<Pci>().as_ref() }.ok_or(-19)?;
    let state = pci.state.lock().unwrap();
    if state.removed { Err(-19) } else { Ok(u32::from(state.bus_master) << 2) }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn nv_rs_pci_bus_master(pci: *mut c_void, enabled: bool) -> i32 {
    let Some(pci) = (unsafe { pci.cast::<Pci>().as_ref() }) else {
        return -19;
    };
    let mut state = pci.state.lock().unwrap();
    if state.removed {
        return -19;
    }
    state.bus_master = enabled;
    0
}

#[unsafe(no_mangle)]
unsafe extern "C" fn nv_rs_pci_bus_master_disable_for_gen(pci: *mut c_void, generation: u64) -> i32 {
    if generation != nv_rs_pci_suspend_dma_gen(pci) {
        return -116;
    }
    unsafe { nv_rs_pci_bus_master(pci, false) }
}

#[unsafe(no_mangle)]
extern "C" fn nv_rs_pci_suspend_dma_gen(_pci: *mut c_void) -> u64 {
    0
}

#[unsafe(no_mangle)]
pub(super) extern "C" fn nv_rs_pci_is_suspend_dma_revoked(_pci: *mut c_void) -> bool {
    false
}
