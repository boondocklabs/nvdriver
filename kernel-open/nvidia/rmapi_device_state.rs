// SPDX-License-Identifier: MIT

//! RMAPI GPU device lookups, DMA leases and telemetry.

use core::{ffi::c_void, ptr, sync::atomic::Ordering};
use kernel::bindings as b;

use super::{gpu_node, GpuNode, PciRef, MAX_GPUS};

#[allow(improper_ctypes)]
unsafe extern "C" {
    static mut nv_rs_rmapi_gpu_dev_lock: b::spinlock_t;
    fn nv_rs_gpu_owner_pci_get(owner: *mut c_void) -> *mut c_void;
    #[cfg(not(nv_rs_unified))]
    fn nv_rs_pci_widen_dma(lease: *mut c_void, bits: u32) -> i32;
    fn nv_rs_pci_put(lease: *mut c_void);
    fn nv_rs_pci_is_suspend_dma_revoked(lease: *mut c_void) -> bool;
    fn nv_rs_uvm_dma_bits_for_boot0(boot0: u32) -> u8;
}

pub(super) struct DeviceLock {
    #[cfg(not(CONFIG_PREEMPT_RT))]
    flags: usize,
}

impl DeviceLock {
    pub(super) fn lock() -> Self {
        let lock = &raw mut nv_rs_rmapi_gpu_dev_lock;
        #[cfg(CONFIG_PREEMPT_RT)]
        unsafe {
            b::spin_lock(lock);
            Self {}
        }
        #[cfg(not(CONFIG_PREEMPT_RT))]
        Self {
            flags: unsafe { b::_raw_spin_lock_irqsave(lock.cast()) },
        }
    }

    pub(super) fn node(&self, gpu_id: u32) -> Option<*mut GpuNode> {
        (0..MAX_GPUS).find_map(|index| unsafe {
            let node = gpu_node(index);
            ((*node).live && (*node).gpu_id == gpu_id).then_some(node)
        })
    }
}

impl Drop for DeviceLock {
    fn drop(&mut self) {
        let lock = &raw mut nv_rs_rmapi_gpu_dev_lock;
        #[cfg(CONFIG_PREEMPT_RT)]
        unsafe { b::spin_unlock(lock) };
        #[cfg(not(CONFIG_PREEMPT_RT))]
        unsafe { b::_raw_spin_unlock_irqrestore(lock.cast(), self.flags) };
    }
}

pub(super) enum MappingLease {
    Owner { lease: *mut c_void },
    Device { _reference: PciRef },
}

impl Drop for MappingLease {
    fn drop(&mut self) {
        if let Self::Owner { lease } = self {
            unsafe { nv_rs_pci_put(*lease) };
        }
    }
}

pub(super) fn mapping_lease(minor: usize, generation: u32) -> Option<MappingLease> {
    if minor >= MAX_GPUS {
        return None;
    }
    let _guard = DeviceLock::lock();
    unsafe {
        let node = gpu_node(minor);
        if !(*node).live || (*node).generation != generation {
            return None;
        }
        let owner = (*node).owner;
        if !owner.is_null() {
            let lease = nv_rs_gpu_owner_pci_get(owner.cast());
            return (!lease.is_null()).then_some(MappingLease::Owner { lease });
        }
        let device = (*node).pdev;
        if device.is_null() {
            return None;
        }
        Some(MappingLease::Device { _reference: PciRef(b::pci_dev_get(device)) })
    }
}

pub(super) fn pci_device(gpu_id: u32) -> Option<PciRef> {
    let guard = DeviceLock::lock();
    let node = guard.node(gpu_id)?;
    unsafe {
        let pdev = (*node).pdev;
        if pdev.is_null() {
            return None;
        }
        Some(PciRef(b::pci_dev_get(pdev)))
    }
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_rmapi_gpu_device_get(gpu_id: u32) -> *mut b::device {
    let guard = DeviceLock::lock();
    let Some(node) = guard.node(gpu_id) else {
        return ptr::null_mut();
    };
    unsafe { b::get_device((*node).device) }
}

#[no_mangle]
pub(super) extern "C" fn nv_rs_rmapi_gpu_device_live(gpu_id: u32, device: *mut b::device) -> bool {
    let guard = DeviceLock::lock();
    !device.is_null() && guard.node(gpu_id).is_some_and(|node| unsafe { (*node).device == device })
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_rmapi_gpu_dma_bits(gpu_id: u32) -> u32 {
    let guard = DeviceLock::lock();
    guard.node(gpu_id).map_or(47, |node| unsafe {
        let bits = (*node).dma_bits;
        u32::from(if bits != 0 { bits } else { nv_rs_uvm_dma_bits_for_boot0((*node).boot0) })
    })
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_rmapi_gpu_negotiate_dma(gpu_id: u32, bits: u32) {
    negotiate_width(gpu_id, Some(bits));
}

pub(crate) fn ensure_default_dma(gpu_id: u32) {
    negotiate_width(gpu_id, None);
}

// Select the width and inspect the streaming mask under the same device lock.
// Only a slow-path mask change needs an owner lease and the PCI access lock.
fn negotiate_width(gpu_id: u32, requested: Option<u32>) {
    let (lease, bits) = {
        let guard = DeviceLock::lock();
        let Some(node) = guard.node(gpu_id) else { return };
        // SAFETY: the registration pins the device and owner until we drop guard.
        unsafe {
            let max = u32::from((*node).dma_bits);
            let bits = match requested {
                Some(bits) if max != 0 => bits.min(max),
                Some(bits) => bits,
                None if max != 0 => max,
                None => 47,
            };
            let dev = (*node).device;
            if (32..=64).contains(&bits) && !dev.is_null() && !(*dev).dma_mask.is_null()
                && ptr::read_volatile((*dev).dma_mask) >= (u64::MAX >> (64 - bits)) {
                return;
            }
            let owner = (*node).owner;
            if owner.is_null() { return; }
            #[cfg(nv_rs_unified)]
            let lease = crate::gpu_owner_native::owner_pci_get(owner.cast());
            #[cfg(not(nv_rs_unified))]
            let lease = nv_rs_gpu_owner_pci_get(owner.cast());
            (lease, bits)
        }
    };
    if !lease.is_null() {
        // SAFETY: this reference survives dropping DeviceLock, including during removal.
        unsafe {
            #[cfg(nv_rs_unified)]
            {
                let _ = crate::pci_adapter_native::widen_dma(lease, bits);
                crate::pci_adapter_native::lease_put(lease);
            }
            #[cfg(not(nv_rs_unified))]
            {
                nv_rs_pci_widen_dma(lease, bits);
                nv_rs_pci_put(lease);
            }
        }
    }
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_rmapi_gpu_is_suspend_dma_revoked(gpu_id: u32) -> bool {
    let lease = {
        let guard = DeviceLock::lock();
        let Some(node) = guard.node(gpu_id) else { return false };
        let owner = unsafe { (*node).owner };
        if owner.is_null() { return false }
        unsafe { nv_rs_gpu_owner_pci_get(owner.cast()) }
    };
    if lease.is_null() { return false }
    let revoked = unsafe { nv_rs_pci_is_suspend_dma_revoked(lease) };
    unsafe { nv_rs_pci_put(lease) };
    revoked
}

#[cfg(not(nv_rs_unified))]
#[no_mangle]
pub(crate) extern "C" fn nv_rs_rmapi_update_power_telemetry(
    gpu_id: u32,
    idle_mode: u8,
    transitions: u64,
    idle_secs: u64,
    power_cap_mw: u32,
) {
    update_power_telemetry(gpu_id, idle_mode != 0, transitions, idle_secs, power_cap_mw);
}

pub(crate) fn update_power_telemetry(
    gpu_id: u32,
    low_power: bool,
    transitions: u64,
    idle_secs: u64,
    power_cap_mw: u32,
) {
    let guard = DeviceLock::lock();
    if let Some(node) = guard.node(gpu_id) {
        unsafe {
            (*node).idle_pstate_mode.store(i32::from(low_power), Ordering::Relaxed);
            (*node).idle_pstate_transitions.store(transitions as i64, Ordering::Relaxed);
            (*node).idle_pstate_total_secs.store(idle_secs as i64, Ordering::Relaxed);
            (*node).power_cap_mw.store(i64::from(power_cap_mw), Ordering::Relaxed);
        }
    }
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_rmapi_set_power_cap_mw(gpu_id: u32, power_cap_mw: u32) {
    let guard = DeviceLock::lock();
    if let Some(node) = guard.node(gpu_id) {
        unsafe { (*node).power_cap_mw.store(i64::from(power_cap_mw), Ordering::Relaxed) };
    }
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_rmapi_set_tensor_fp32_rate(gpu_id: u32, rate: u8) {
    let guard = DeviceLock::lock();
    if let Some(node) = guard.node(gpu_id) {
        let value = if rate <= 2 { i32::from(rate) } else { 0 };
        unsafe { (*node).tensor_fp32_rate.store(value, Ordering::Relaxed) };
    }
}

pub(crate) fn nv_rs_rmapi_set_gcx_support(gpu: u32, gc6: bool, gcoff: bool) {
    let guard = DeviceLock::lock();
    if let Some(node) = guard.node(gpu) {
        unsafe { (*node).gcx.store(gc6 as usize | ((gcoff as usize) << 1), Ordering::Relaxed) };
    }
}

#[cfg(nv_rs_unified)]
pub(crate) fn publish_tgp(gpu_id: u32, status: crate::nv_rs_core::gpu::nvpcf::TgpPublication) {
    let guard = DeviceLock::lock();
    if let Some(node) = guard.node(gpu_id) {
        // SAFETY: the live node's publication is protected by DeviceLock.
        unsafe { (*node).tgp = status };
    }
}
