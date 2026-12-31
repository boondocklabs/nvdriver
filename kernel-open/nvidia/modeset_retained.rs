// SPDX-License-Identifier: MIT
//! Ownership of scanout backings across unconfirmed RM frees (SD-73).

use super::{free_coherent, Backing, Scanout};
use crate::{modeset_ffi::LockGuard, rmapi_node::RmapiNodeLockGuard};
use core::{ffi::c_void, ptr};
use kernel::alloc::{flags::GFP_KERNEL, KBox};

static mut HEAD: *mut Scanout = ptr::null_mut();

// SAFETY: caller holds the RM node lock and transfers its unique ownership.
unsafe fn insert(mut entry: KBox<Scanout>) {
    unsafe {
        entry.next = HEAD;
        HEAD = KBox::into_raw(entry);
    }
}

// Detach before releasing a backing, without borrowing the list across
// retirement. No node in the list points into the modeset module.
unsafe fn take(mut matches: impl FnMut(&mut Scanout) -> bool) -> Option<KBox<Scanout>> {
    let mut link = &raw mut HEAD;
    // SAFETY: every link points at an owned KBox, protected by the node lock.
    unsafe {
        while let Some(entry) = (*link).as_mut() {
            if matches(entry) {
                let raw = *link;
                *link = entry.next;
                return Some(KBox::from_raw(raw));
            }
            link = &raw mut entry.next;
        }
    }
    None
}

#[unsafe(no_mangle)]
pub(crate) fn nv_rs_modeset_scanout_slot_busy(gpu: u32, client: u32, slot: u16) -> bool {
    // SAFETY: node lock serializes list mutation, including the stop path.
    unsafe {
        let _node = RmapiNodeLockGuard::acquire();
        let mut cursor = HEAD;
        while let Some(entry) = cursor.as_ref() {
            if entry.gpu == gpu
                && entry.client == client
                && matches!(entry.backing, Backing::Video { slot: id, .. } if id == slot)
            {
                return true;
            }
            cursor = entry.next;
        }
        false
    }
}

#[unsafe(no_mangle)]
pub(crate) fn nv_rs_modeset_track_vram(
    gpu: u32,
    client: u32,
    identity: (u32, u64),
    slot: u16,
    token: u64,
) -> bool {
    if identity.0 != 0 && (token >> 32) as u32 != identity.0 {
        return false;
    }
    let Ok(entry) = KBox::new(
        Scanout {
            next: ptr::null_mut(),
            gpu,
            client,
            identity,
            backing: Backing::Video {
                token,
                slot,
                pending: false,
            },
        },
        GFP_KERNEL,
    ) else {
        return false;
    };
    // SAFETY: this record owns the video allocation until the framebuffer
    // retires it and either the object, client or GPU is confirmed gone.
    unsafe {
        let _node = RmapiNodeLockGuard::acquire();
        insert(entry);
    }
    true
}

/// # Safety
/// The caller surrenders the framebuffer's token exactly once, after CPU
/// unmap. Both RM handles must have been released to report confirmation.
#[unsafe(no_mangle)]
pub(crate) unsafe fn nv_rs_modeset_retire_vram(gpu: u32, token: u64, confirmed: bool) {
    // SAFETY: API lock before node lock, as in the ordinary VRAM free.
    unsafe {
        let _api = LockGuard::acquire();
        let _node = RmapiNodeLockGuard::acquire();
        let entry = take(|entry| match &mut entry.backing {
            Backing::Video {
                token: id, pending, ..
            } if entry.gpu == gpu && *id == token && !*pending => {
                *pending = true;
                confirmed
            }
            _ => false,
        });
        if entry.is_some() {
            crate::rmapi_node::modeset_vram_free(gpu, token);
        }
    }
}

/// # Safety
/// The owner came from nv_rs_modeset_dma_alloc, is still live and will not be reused.
#[unsafe(no_mangle)]
pub(crate) unsafe fn nv_rs_modeset_park_dma(client: u32, identity: (u32, u64), owner: *mut c_void) {
    // SAFETY: consumes the descriptor without allocating or freeing the pages.
    unsafe {
        let mut entry = KBox::from_raw(owner.cast::<Scanout>());
        entry.client = client;
        entry.identity = identity;
        let _node = RmapiNodeLockGuard::acquire();
        insert(entry);
    }
}

unsafe fn release(gpu: u32, client: Option<(u32, (u32, u64))>) {
    // SAFETY: the node lock protects the list, and the caller has confirmed
    // the entire client or GPU stopped. Never retire a live video entry.
    unsafe {
        while let Some(entry) = take(|entry| {
            entry.gpu == gpu
                && client.is_none_or(|key| key == (entry.client, entry.identity))
                && match &entry.backing {
                    Backing::Coherent(dma) => crate::modeset_exports::may_release_dma(gpu, dma.session),
                    Backing::Video { .. } => true,
                }
                && !matches!(entry.backing, Backing::Video { pending: false, .. })
        }) {
            match &entry.backing {
                Backing::Coherent(dma) => free_coherent(dma),
                Backing::Video { token, .. } => crate::rmapi_node::modeset_vram_free(gpu, *token),
            }
        }
    }
}

/// # Safety
/// RM confirmed the release of this client's root on the given GPU.
#[unsafe(no_mangle)]
pub(crate) unsafe fn nv_rs_modeset_release_client(gpu: u32, client: u32, identity: (u32, u64)) {
    if identity == (0, 0) {
        return;
    }
    // SAFETY: API lock before node lock, as in the ordinary VRAM free.
    unsafe {
        let _api = LockGuard::acquire();
        let _node = RmapiNodeLockGuard::acquire();
        release(gpu, Some((client, identity)));
    }
}

/// # Safety
/// The caller holds the node lock and confirmed that GSP-RM has stopped.
pub(crate) unsafe fn release_stopped(gpu: u32) {
    // SAFETY: the stop applies to every client of this GPU.
    unsafe { release(gpu, None) };
}

#[unsafe(no_mangle)]
pub(crate) fn nv_rs_modeset_client_identity(gpu: u32, client: u32) -> (u32, u64) {
    // SAFETY: capture while the modeset adapter owns the newly created device.
    unsafe {
        let _node = RmapiNodeLockGuard::acquire();
        crate::rmapi_node::modeset_identity(gpu, client).unwrap_or_default()
    }
}

/// # Safety
/// Only during display open under OPEN_LOCK, before allocating a successor
/// client. Issue at most one FREE. A missing, removed or recycled device
/// cannot be retried by its old numeric handle.
#[unsafe(no_mangle)]
pub(crate) unsafe fn nv_rs_modeset_retry_scanout(gpu: u32) {
    // SAFETY: the same node lock protects lookup, identity check and FREE.
    // Neither a reference to the list nor to the node crosses dispatch.
    unsafe {
        let api = LockGuard::acquire();
        let node = RmapiNodeLockGuard::acquire();
        // Quiescence can arrive after the last modeset close. Reclaim only
        // old stopped bindings here, never the active generation.
        while let Some(entry) = take(|entry| {
            entry.gpu == gpu && matches!(&entry.backing, Backing::Coherent(dma)
                if crate::modeset_exports::nv_rs_modeset_dma_gpu_session_stop_confirmed(gpu, dma.session))
        }) {
            if let Backing::Coherent(dma) = &entry.backing {
                free_coherent(dma);
            }
        }
        let mut cursor = HEAD;
        let candidate = loop {
            let Some(entry) = cursor.as_ref() else { return };
            if entry.gpu == gpu
                && entry.client != 0
                && !matches!(&entry.backing, Backing::Coherent(dma)
                    if crate::modeset_exports::nv_rs_modeset_dma_gpu_current_session(gpu) != dma.session)
                && entry.identity != (0, 0)
                && !matches!(entry.backing, Backing::Video { pending: false, .. })
                && crate::rmapi_node::modeset_identity(gpu, entry.client) == Some(entry.identity)
            {
                break (entry.client, entry.identity);
            }
            cursor = entry.next;
        };
        let (client, identity) = candidate;
        if crate::modeset_ffi::retry_modeset_free(client, api, node) {
            nv_rs_modeset_release_client(gpu, client, identity);
        }
    }
}
