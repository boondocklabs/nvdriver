// SPDX-License-Identifier: MIT

//! Fault-driven platform BAR mappings that can be revoked before power is removed.

use super::{gpu_node, rmapi_device_state::DeviceLock, MAX_GPUS};
use core::{mem::MaybeUninit, ptr};
#[cfg(not(nv_rs_platform_host))]
use core::pin::Pin;
#[cfg(not(nv_rs_platform_host))]
use kernel::{
    alloc::{flags::GFP_KERNEL, KBox},
    bindings as b,
    sync::Mutex,
};

#[cfg(nv_rs_platform_host)]
use crate::host::{GFP_KERNEL, KBox, bindings as b};

const SIGBUS: b::vm_fault_t = b::vm_fault_reason_VM_FAULT_SIGBUS;
const PAGE: u64 = 1 << b::PAGE_SHIFT;
const MAX_PGOFF: u64 = (i64::MAX as u64) >> b::PAGE_SHIFT;

struct Mapping {
    next: *mut Mapping,
    file: *mut b::file,
    pgoff: u64,
    physical: u64,
    bytes: u64,
    minor: u32,
    generation: u32,
    vmas: usize,
    revoked: bool,
}

struct Registry {
    head: *mut Mapping,
    next_pgoff: u64,
}

// SAFETY: The registry mutex serializes all accesses and the VMA lifetime pins its record.
unsafe impl Send for Registry {}

#[cfg(not(nv_rs_platform_host))]
kernel::sync::global_lock! {
    unsafe(uninit) static MAPPINGS: Mutex<Registry> = Registry {
        head: ptr::null_mut(), next_pgoff: 1 << 20,
    };
}

#[cfg(nv_rs_platform_host)]
static MAPPINGS: std::sync::Mutex<Registry> = std::sync::Mutex::new(Registry {
    head: ptr::null_mut(),
    next_pgoff: 1 << 20,
});

fn lock_mappings() -> impl core::ops::DerefMut<Target = Registry> {
    #[cfg(not(nv_rs_platform_host))]
    return MAPPINGS.lock();
    #[cfg(nv_rs_platform_host)]
    return MAPPINGS.lock().expect("mock mapping registry");
}

#[unsafe(no_mangle)]
pub(super) extern "C" fn nv_rs_rmapi_platform_mappings_init() {
    #[cfg(not(nv_rs_platform_host))]
    unsafe { MAPPINGS.init() };
}

#[unsafe(no_mangle)]
pub(super) extern "C" fn nv_rs_rmapi_platform_node_live(minor: u32, generation: u32) -> bool {
    if minor as usize >= MAX_GPUS {
        return false;
    }
    let _guard = DeviceLock::lock();
    unsafe {
        let node = gpu_node(minor as usize);
        (*node).live
            && (*node).generation == generation
            && (*node).pdev.is_null()
            && !(*node).device.is_null()
    }
}

unsafe fn unlink(mut head: *mut *mut Mapping, target: *mut Mapping) {
    unsafe {
        while !(*head).is_null() {
            if *head == target {
                *head = (*target).next;
                return;
            }
            head = &raw mut (**head).next;
        }
    }
}

unsafe extern "C" fn open(vma: *mut b::vm_area_struct) {
    let _guard = lock_mappings();
    unsafe {
        let entry = (*vma).vm_private_data.cast::<Mapping>();
        // Linux bounds the number of VMAs well below usize::MAX.
        (*entry).vmas = (*entry).vmas.wrapping_add(1);
    }
}

unsafe extern "C" fn close(vma: *mut b::vm_area_struct) {
    let mut guard = lock_mappings();
    unsafe {
        let entry = (*vma).vm_private_data.cast::<Mapping>();
        (*entry).vmas = (*entry).vmas.wrapping_sub(1);
        if (*entry).vmas == 0 {
            unlink(&raw mut guard.head, entry);
            drop(guard);
            drop(KBox::from_raw(entry));
        }
    }
}

unsafe extern "C" fn fault(fault: *mut b::vm_fault) -> b::vm_fault_t {
    // Removal takes this mutex before invalidating the PTEs that a fault may install.
    let _guard = lock_mappings();
    unsafe {
        let input = (*fault).__bindgen_anon_1;
        let vma = input.vma;
        let entry = &*(*vma).vm_private_data.cast::<Mapping>();
        if entry.revoked || !nv_rs_rmapi_platform_node_live(entry.minor, entry.generation) {
            return SIGBUS;
        }
        let Some(page) = (input.pgoff as u64).checked_sub(entry.pgoff) else {
            return SIGBUS;
        };
        if page >= entry.bytes / PAGE {
            return SIGBUS;
        }
        let pfn = (entry.physical / PAGE).wrapping_add(page);
        b::vmf_insert_pfn_prot(vma, input.address, pfn as usize, (*vma).vm_page_prot)
    }
}

static mut OPS: b::vm_operations_struct = b::vm_operations_struct {
    open: Some(open),
    close: Some(close),
    fault: Some(fault),
    ..unsafe { MaybeUninit::zeroed().assume_init() }
};

#[unsafe(no_mangle)]
pub(super) unsafe extern "C" fn nv_rs_rmapi_platform_mmap(
    file: *mut b::file,
    vma: *mut b::vm_area_struct,
    minor: u32,
    generation: u32,
    physical: u64,
    bytes: u64,
) -> i32 {
    if bytes == 0
        || bytes % PAGE != 0
        || physical % PAGE != 0
        || physical.checked_add(bytes).is_none()
    {
        return -(b::ERANGE as i32);
    }
    let Ok(mut entry) = KBox::new(
        Mapping {
            next: ptr::null_mut(),
            file,
            minor,
            generation,
            pgoff: 0,
            physical,
            bytes,
            vmas: 1,
            revoked: false,
        },
        GFP_KERNEL,
    ) else {
        return -(b::ENOMEM as i32);
    };
    let mut guard = lock_mappings();
    if !nv_rs_rmapi_platform_node_live(minor, generation) {
        return -(b::ENODEV as i32);
    }
    let Some(next) = guard
        .next_pgoff
        .checked_add(bytes / PAGE)
        .filter(|&end| end <= MAX_PGOFF)
    else {
        return -(b::ERANGE as i32);
    };
    entry.pgoff = guard.next_pgoff;
    entry.next = guard.head;
    unsafe {
        (*vma).vm_pgoff = entry.pgoff as usize;
        (*vma).vm_ops = &raw const OPS;
        let raw = KBox::into_raw(entry);
        (*vma).vm_private_data = raw.cast();
        guard.head = raw;
    }
    guard.next_pgoff = next;
    0
}

// Backstop for files without VMAs, including an mmap that failed after the callback.
pub(super) unsafe fn release_file(file: *mut b::file) {
    let mut guard = lock_mappings();
    let mut link = &raw mut guard.head;
    unsafe {
        while !(*link).is_null() {
            let entry = *link;
            if (*entry).file == file {
                *link = (*entry).next;
                drop(KBox::from_raw(entry));
            } else {
                link = &raw mut (*entry).next;
            }
        }
    }
}

pub(super) fn revoke(minor: u32, generation: u32) {
    loop {
        let range = {
            let guard = lock_mappings();
            let mut entry = guard.head;
            let mut range = None;
            unsafe {
                while !entry.is_null() {
                    if !(*entry).revoked
                        && (*entry).minor == minor
                        && (*entry).generation == generation
                    {
                        (*entry).revoked = true;
                        let file = b::get_file_active(&raw mut (*entry).file);
                        if !file.is_null() {
                            range = Some((
                                file,
                                ((*entry).pgoff << b::PAGE_SHIFT) as i64,
                                (*entry).bytes as i64,
                            ));
                            break;
                        }
                    }
                    entry = (*entry).next;
                }
            }
            range
        };
        let Some((file, offset, bytes)) = range else {
            break;
        };
        unsafe {
            b::unmap_mapping_range((*file).f_mapping, offset, bytes, 1);
            b::fput(file);
        }
    }
}

#[cfg(nv_rs_platform_host)]
#[path = "../../tests/platform-mock/mappings.rs"]
mod host_mappings;
