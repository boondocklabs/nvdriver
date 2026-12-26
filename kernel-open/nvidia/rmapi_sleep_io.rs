// SPDX-License-Identifier: MIT

//! Pause user access to BARs across system sleep without losing the VMA.
//! The file pins its immutable mapping record until release. USERD's fault
//! lock protects the list and cookie cursor. Never take the RM API lock from
//! a fault under mmap_lock, or wait for the device to resume there.

use core::{mem, ptr};
use kernel::bindings as b;
use super::{
    gpu_node, rmapi_device_state::DeviceLock, rmapi_file::FileMapping,
    rmapi_mmap::PAGE_SIZE, rmapi_userd::UserdLock, FileContext, MAX_GPUS,
};

#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum State {
    Active = 0,
    Paused,
    Gone,
}

impl State {
    pub(super) fn fault(self) -> Option<b::vm_fault_t> {
        match self {
            Self::Active => None,
            Self::Paused => Some(b::vm_fault_reason_VM_FAULT_NOPAGE),
            Self::Gone => Some(b::vm_fault_reason_VM_FAULT_SIGBUS),
        }
    }
}

pub(super) fn state(minor: u32, generation: u32) -> State {
    if minor as usize >= MAX_GPUS {
        return State::Gone;
    }
    let _device = DeviceLock::lock();
    // SAFETY: the device lock protects slot identity and its current state.
    unsafe {
        let node = gpu_node(minor as usize);
        if (*node).live && (*node).generation == generation {
            (*node).mapping_state
        } else {
            State::Gone
        }
    }
}

// Keep fixed BAR offsets separate from the dynamic BAR1 registry. Offset
// zero remains the request convention for the initial mmap.
pub(super) const FIRST_PAGE: u64 = 1 << 44;
static mut NEXT_PAGE: u64 = FIRST_PAGE;
static mut HEAD: *mut FileContext = ptr::null_mut();

fn allocate_range(first: u64, bytes: u64) -> Option<(usize, u64)> {
    if bytes == 0 || bytes & (PAGE_SIZE as u64 - 1) != 0 {
        return None;
    }
    let next = first.checked_add(bytes >> b::PAGE_SHIFT)?;
    if next > (i64::MAX as u64 >> b::PAGE_SHIFT) || next > usize::MAX as u64 {
        return None;
    }
    Some((first as usize, next))
}

/// The caller owns the file reference and holds the fault lock.
pub(super) unsafe fn track(
    _guard: &UserdLock, context: *mut FileContext, bytes: u64,
) -> Option<usize> {
    // SAFETY: file release unlinks before freeing, under the same lock.
    unsafe {
        if (*context).io_pgoff == 0 {
            let (first, next) = allocate_range(NEXT_PAGE, bytes)?;
            NEXT_PAGE = next;
            (*context).io_pgoff = first;
            (*context).io_bytes = bytes;
            (*context).io_next = HEAD;
            HEAD = context;
        }
        ((*context).io_bytes == bytes).then_some((*context).io_pgoff)
    }
}

/// The caller holds the fault lock and releases the file after this call.
pub(super) unsafe fn unlink(_guard: &UserdLock, context: *mut FileContext) {
    // SAFETY: the current context is still allocated. All list access is serialized.
    unsafe {
        if (*context).io_pgoff == 0 { return; }
        let mut link = &raw mut HEAD;
        while !(*link).is_null() {
            if *link == context {
                *link = (*context).io_next;
                (*context).io_next = ptr::null_mut();
                (*context).io_pgoff = 0;
                return;
            }
            link = &raw mut (**link).io_next;
        }
    }
}

fn set_state(_guard: &UserdLock, gpu: u32, next: State) -> Option<(u32, u32)> {
    let device = DeviceLock::lock();
    let target = device.node(gpu)?;
    // SAFETY: DeviceLock::node returned a live member of the GPU slot array.
    unsafe {
        let minor = target.offset_from(gpu_node(0)) as u32;
        (*target).mapping_state = next;
        Some((minor, (*target).generation))
    }
}

pub(crate) fn fail_user_mappings(gpu: u32) {
    let guard = UserdLock::lock();
    let _ = set_state(&guard, gpu, State::Gone);
}

pub(crate) fn pause_user_mappings(gpu: u32, pause: bool) {
    let revoke = super::rmapi_userd::RevokeLock::lock();
    let mut guard = UserdLock::lock();
    let next = if pause { State::Paused } else { State::Active };
    let Some((minor, generation)) = set_state(&guard, gpu, next) else { return };
    if !pause { return; }
    // SAFETY: RevokeLock keeps the file and context alive across each zap.
    // Release the fault lock before taking i_mmap_lock_write. Concurrent
    // mmap sees Paused and cannot populate a new VMA until we resume.
    unsafe {
        let mut entry = HEAD;
        while !entry.is_null() {
            if (*entry).gpu == minor as i32 && (*entry).generation == generation {
                let mapping = (*(*entry).file).f_mapping;
                let offset = ((*entry).io_pgoff as i64) << b::PAGE_SHIFT;
                let bytes = (*entry).io_bytes as i64;
                drop(guard);
                b::unmap_mapping_range(mapping, offset, bytes, 1);
                guard = UserdLock::lock();
            }
            entry = (*entry).io_next;
        }
    }
    drop(guard);
    drop(revoke);
    super::rmapi_bar1_dynamic::pause(minor, generation);
}

fn relative_offset(page: usize, first: usize, bytes: u64) -> Option<u64> {
    let offset = (page.checked_sub(first)? as u64).checked_mul(PAGE_SIZE as u64)?;
    (offset < bytes).then_some(offset)
}

unsafe fn physical(mapping: &FileMapping, offset: u64) -> Option<u64> {
    if !mapping.is_io || offset >= mapping.io_bytes { return None; }
    if mapping.allocation.is_null() {
        return mapping.io_phys.checked_add(offset);
    }
    // SAFETY: the faulting VMA pins the file and hence its scatter record.
    unsafe { super::rmapi_mmio::scatter_physical(mapping.allocation.cast(), offset) }
}

unsafe extern "C" fn fault(fault: *mut b::vm_fault) -> b::vm_fault_t {
    const SIGBUS: b::vm_fault_t = b::vm_fault_reason_VM_FAULT_SIGBUS;
    let guard = UserdLock::lock();
    // SAFETY: Linux holds the VMA and file alive throughout this callback.
    unsafe {
        let input = (*fault).__bindgen_anon_1;
        let vma = input.vma;
        let context = (*(*vma).vm_file).private_data.cast::<FileContext>();
        if let Some(result) = state((*context).gpu as u32, (*context).generation).fault() {
            return result;
        }
        let Some(offset) = relative_offset(input.pgoff, (*context).io_pgoff, (*context).io_bytes)
            else { return SIGBUS };
        let Some(mapping) = super::rmapi_mmap::lookup(&guard, (*context).owner)
            else { return SIGBUS };
        let Some(phys) = physical(&mapping, offset) else { return SIGBUS };
        b::vmf_insert_pfn_prot(vma, input.address, (phys >> b::PAGE_SHIFT) as usize, (*vma).vm_page_prot)
    }
}

pub(super) static mut OPS: b::vm_operations_struct = b::vm_operations_struct {
    fault: Some(fault),
    ..unsafe { mem::MaybeUninit::zeroed().assume_init() }
};
