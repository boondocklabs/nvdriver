// SPDX-License-Identifier: MIT

//! Modeset bridge exports and coherent DMA ownership for nvdriver.

use core::ffi::{c_int, c_void};
use kernel::alloc::flags::GFP_KERNEL;
use kernel::alloc::KBox;
use kernel::bindings;

#[repr(C)]
struct ModesetDmaBuf {
    cpu_va: *mut c_void,
    dma_addr: u64,
    size: u64,
    os_handle: *mut c_void,
}

#[repr(C)]
struct ModesetDmaHandle {
    #[cfg(nv_rs_unified)]
    session: u64,
    pdev: *mut bindings::pci_dev,
    cpu_va: *mut c_void,
    dma_addr: bindings::dma_addr_t,
    size: usize,
}

// Keep the ownership record in the core, where it survives modeset unload.
// The record is allocated before registering the buffer with RM, so retaining
// it after an unanswered FREE is infallible.
enum Backing {
    Coherent(ModesetDmaHandle),
    #[cfg(nv_rs_unified)]
    Video {
        token: u64,
        slot: u16,
        pending: bool,
    },
}

struct Scanout {
    next: *mut Scanout,
    gpu: u32,
    client: u32,
    // GPU generation and RM device instance. All zeros means no proof
    // of ownership for a later attempt to free the root.
    identity: (u32, u64),
    backing: Backing,
}

/// Allocate page-aligned coherent DMA memory for a modeset GPU.
///
/// # Safety
/// `out` must be null or point to a writable `ModesetDmaBuf`. A successful
/// allocation must be released exactly once with `nv_rs_modeset_dma_free`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nv_rs_modeset_dma_alloc(
    gpu_id: u32,
    size: u64,
    out: *mut c_void,
) -> c_int {
    if out.is_null() || size == 0 || size > (64u64 << 20) {
        return -(bindings::EINVAL as c_int);
    }
    let out = out.cast::<ModesetDmaBuf>();
    // SAFETY: The caller supplies a writable ABI buffer.
    unsafe {
        *out = ModesetDmaBuf {
            cpu_va: core::ptr::null_mut(),
            dma_addr: 0,
            size: 0,
            os_handle: core::ptr::null_mut(),
        }
    };

    let page_size = bindings::PAGE_SIZE as u64;
    let aligned = (size + page_size - 1) & !(page_size - 1);
    if aligned == 0 {
        return -(bindings::EINVAL as c_int);
    }
    #[cfg(nv_rs_unified)]
    let Some((session, pdev)) = crate::modeset_exports::get_active_device(gpu_id) else {
        return -(bindings::ENODEV as c_int);
    };
    #[cfg(not(nv_rs_unified))]
    let pdev = unsafe {
        bindings::pci_get_domain_bus_and_slot(
            ((gpu_id >> 16) & 0xffff) as c_int,
            (gpu_id >> 8) & 0xff,
            (gpu_id & 0x1f) << 3,
        )
    };
    if pdev.is_null() {
        return -(bindings::ENODEV as c_int);
    }
    let mut handle = match KBox::new(
        Scanout {
            next: core::ptr::null_mut(),
            gpu: gpu_id,
            client: 0,
            identity: (0, 0),
            backing: Backing::Coherent(ModesetDmaHandle {
                pdev,
                #[cfg(nv_rs_unified)]
                session,
                cpu_va: core::ptr::null_mut(),
                dma_addr: 0,
                size: aligned as usize,
            }),
        },
        GFP_KERNEL,
    ) {
        Ok(handle) => handle,
        Err(_) => {
            // SAFETY: pci_get_domain_bus_and_slot returned this held reference.
            unsafe { bindings::pci_dev_put(pdev) };
            return -(bindings::ENOMEM as c_int);
        }
    };

    let mut dma_addr: bindings::dma_addr_t = 0;
    // SAFETY: pdev is held; the DMA API writes dma_addr on success.
    let cpu_va = unsafe {
        bindings::dma_alloc_attrs(
            core::ptr::addr_of_mut!((*pdev).dev),
            aligned as usize,
            &mut dma_addr,
            bindings::GFP_KERNEL | bindings::__GFP_ZERO,
            0,
        )
    };
    if cpu_va.is_null() {
        drop(handle);
        // SAFETY: This matches the acquired PCI reference.
        unsafe { bindings::pci_dev_put(pdev) };
        return -(bindings::ENOMEM as c_int);
    }
    match &mut handle.backing {
        Backing::Coherent(dma) => {
            dma.cpu_va = cpu_va;
            dma.dma_addr = dma_addr;
        }
        #[cfg(nv_rs_unified)]
        Backing::Video { .. } => unreachable!(),
    }
    #[cfg(nv_rs_unified)]
    if crate::modeset_exports::nv_rs_modeset_dma_gpu_current_session(gpu_id) != session {
        // No GPU has seen this allocation. Release it on its original PCI device.
        if let Backing::Coherent(dma) = &handle.backing { free_coherent(dma); }
        return -(bindings::ENODEV as c_int);
    }
    // SAFETY: The caller owns `out`; the raw handle remains valid until free.
    unsafe {
        (*out).cpu_va = cpu_va;
        (*out).dma_addr = dma_addr as u64;
        (*out).size = aligned;
        (*out).os_handle = KBox::into_raw(handle).cast();
    }
    0
}

/// Free a coherent DMA buffer and its held PCI device reference.
///
/// # Safety
/// `buf` must be null or point to a buffer initialized by the matching alloc.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nv_rs_modeset_dma_free(buf: *mut c_void) {
    if buf.is_null() {
        return;
    }
    let buf = buf.cast::<ModesetDmaBuf>();
    // SAFETY: The caller owns a writable ABI buffer.
    let raw = unsafe { (*buf).os_handle.cast::<Scanout>() };
    if raw.is_null() {
        return;
    }
    // SAFETY: `raw` was produced by KBox::into_raw in the successful alloc.
    let handle = unsafe { KBox::from_raw(raw) };
    // SAFETY: The caller owns a writable ABI buffer.
    unsafe {
        (*buf).os_handle = core::ptr::null_mut();
        (*buf).cpu_va = core::ptr::null_mut();
        (*buf).dma_addr = 0;
        (*buf).size = 0;
    }
    #[cfg(nv_rs_unified)]
    if let Backing::Coherent(dma) = &handle.backing {
        if !crate::modeset_exports::may_release_dma(handle.gpu, dma.session) {
            // SAFETY: the descriptor has been consumed. Only a confirmed stop
            // can now retire this allocation, never a new client's FREE.
            unsafe { retained::nv_rs_modeset_park_dma(0, (0, 0), KBox::into_raw(handle).cast()) };
            return;
        }
    }
    match &handle.backing {
        Backing::Coherent(dma) => free_coherent(dma),
        #[cfg(nv_rs_unified)]
        Backing::Video { .. } => unreachable!(),
    }
}

fn free_coherent(handle: &ModesetDmaHandle) {
    if !handle.pdev.is_null() {
        if !handle.cpu_va.is_null() && handle.size != 0 {
            // SAFETY: This DMA allocation belongs to the held PCI device.
            unsafe {
                bindings::dma_free_attrs(
                    core::ptr::addr_of_mut!((*handle.pdev).dev),
                    handle.size,
                    handle.cpu_va,
                    handle.dma_addr,
                    0,
                )
            };
        }
        // SAFETY: This matches the PCI reference acquired during allocation.
        unsafe { bindings::pci_dev_put(handle.pdev) };
    }
}

// SAFETY: all access to this list requires the RM node lock. The standalone
// modeset module transfers ownership of a coherent handle only on failed root
// free. Video entries join before registration, but cannot be released by
// a stop or client teardown while the framebuffer itself is still live.
#[cfg(nv_rs_unified)]
#[path = "modeset_retained.rs"]
pub(crate) mod retained;
#[cfg(nv_rs_unified)]
pub(crate) use retained::release_stopped;
