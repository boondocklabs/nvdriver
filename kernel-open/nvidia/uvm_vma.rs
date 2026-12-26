// SPDX-License-Identifier: MIT
//! UVM VMA callbacks. The mmap lock protects context ownership. Drop the
//! UVM mutex before invalidating PTEs, including on partial close failure.
use super::{bindings as b, Handle, KBox, UvmGuard, GFP_KERNEL_ACCOUNT};
use crate::uvm_node;
use core::{ffi::c_int, mem::MaybeUninit, ptr};

/// UVM offsets are virtual addresses. Two independent opens can map the same
/// offset, so zapping the inode mapping would also remove unrelated live PTEs.
///
/// The caller owns the newly opened file and provides uninitialized, stable
/// storage that outlives all VMAs and stays attached until file release.
pub(super) unsafe fn init_file_mapping(file: *mut b::file, mapping: *mut b::address_space) {
    unsafe {
        let original = (*file).f_mapping;
        b::address_space_init_once(mapping);
        (*mapping).host = (*original).host;
        (*mapping).a_ops = (*original).a_ops;
        (*file).f_mapping = mapping;
    }
}

type Vma = b::vm_area_struct;
struct Context {
    owner: *mut Vma,
    split: u64,
}

use uvm_node::MappingKind as Kind;

unsafe fn bounds(v: *mut Vma) -> (u64, u64) {
    let range = unsafe { &(*v).__bindgen_anon_1.__bindgen_anon_1 };
    (range.vm_start as u64, range.vm_end as u64)
}

unsafe fn handle(v: *mut Vma) -> *mut Handle {
    let file = unsafe { (*v).vm_file };
    if file.is_null() {
        ptr::null_mut()
    } else {
        unsafe { (*file).private_data.cast() }
    }
}

unsafe fn wipe_on_fork(v: *mut Vma) {
    // mmap or vm_ops.open owns this unpublished VMA exclusively.
    unsafe {
        (*v).__bindgen_anon_2.flags.__vma_flags[0] |= b::VM_WIPEONFORK;
    }
}

pub(super) unsafe fn prepare(v: *mut Vma) -> Result<(), i32> {
    let ctx = KBox::new(Context { owner: v, split: 0 }, GFP_KERNEL_ACCOUNT)
        .map_err(|_| -(b::ENOMEM as i32))?;
    unsafe {
        wipe_on_fork(v);
        (*v).vm_private_data = KBox::into_raw(ctx).cast();
        (*v).vm_ops = &raw const SEMAPHORE;
    }
    Ok(())
}

pub(super) unsafe fn finish(v: *mut Vma, result: Result<Kind, i32>) {
    unsafe {
        if result.is_err() {
            detach(v);
            (*v).vm_ops = ptr::null();
        } else if matches!(result, Ok(Kind::Eager)) {
            (*v).vm_ops = &raw const EAGER;
        }
    }
}

unsafe fn detach(v: *mut Vma) {
    unsafe {
        (*v).vm_ops = &raw const DISABLED;
        let ctx = (*v).vm_private_data.cast::<Context>();
        (*v).vm_private_data = ptr::null_mut();
        if !ctx.is_null() && (*ctx).owner == v {
            drop(KBox::from_raw(ctx));
        }
    }
}

fn file_offset(pgoff: u64, start: u64, full_start: u64) -> Option<i64> {
    let delta = start.checked_sub(full_start)?;
    let bytes = pgoff.checked_mul(1u64 << b::PAGE_SHIFT)?;
    i64::try_from(bytes.checked_sub(delta)?).ok()
}

unsafe fn zap(v: *mut Vma, (start, end): (u64, u64)) {
    unsafe {
        if start >= end || (*v).vm_file.is_null() {
            return;
        }
        let mapping = (*(*v).vm_file).f_mapping;
        if mapping.is_null() {
            return;
        }
        if let Some(offset) = file_offset((*v).vm_pgoff as u64, bounds(v).0, start) {
            b::unmap_mapping_range(mapping, offset, (end - start) as i64, 1);
        }
    }
}

unsafe fn close_range(h: *mut Handle, v: *mut Vma, exiting: bool) {
    if h.is_null() {
        return;
    }
    let (start, end) = unsafe { bounds(v) };
    let retry = {
        let _guard = UvmGuard::lock();
        unsafe { uvm_node::close_vma((*h).state.0.cast(), start, end, exiting, true) }
    };
    if let Some((lo, hi)) = retry.filter(|(lo, hi)| lo < hi) {
        unsafe { zap(v, (lo, hi)) };
        let _guard = UvmGuard::lock();
        unsafe { uvm_node::close_vma((*h).state.0.cast(), lo, hi, false, false) };
    }
}

fn split_boundary((lo, hi): (u64, u64), (start, end): (u64, u64)) -> Option<u64> {
    if start >= end || start < lo || end > hi {
        return None;
    }
    match (start == lo, end == hi) {
        (true, false) => Some(end),
        (false, true) => Some(start),
        _ => None,
    }
}

unsafe fn open(v: *mut Vma, kind: Kind) {
    unsafe {
        // Linux copies private_data. Only the original may free that allocation.
        let inherited = (*v).vm_private_data.cast::<Context>();
        (*v).vm_private_data = ptr::null_mut();
        let original = inherited.as_ref().map_or(ptr::null_mut(), |ctx| ctx.owner);
        if original.is_null() || (*original).vm_mm != (*v).vm_mm {
            wipe_on_fork(v);
            detach(v);
            return;
        }
        let h = handle(v);
        if let Kind::Eager = kind {
            let Some(split) = split_boundary(bounds(original), bounds(v)) else {
                detach(v);
                return;
            };
            if h.is_null() {
                detach(v);
                return;
            }
            if let Ok(ctx) = KBox::new(Context { owner: v, split }, GFP_KERNEL_ACCOUNT) {
                let _guard = UvmGuard::lock();
                if uvm_node::nv_rs_uvm_file_vma_split((*h).state.0.cast(), split) == 0 {
                    (*v).vm_private_data = KBox::into_raw(ctx).cast();
                    return;
                }
            }
        }
        // A semaphore pool cannot split. Failed eager splits must also
        // invalidate both mappings before freeing the backing range.
        zap(original, bounds(original));
        zap(v, bounds(v));
        detach(original);
        detach(v);
        close_range(h, original, false);
    }
}

unsafe extern "C" fn open_eager(v: *mut Vma) {
    unsafe { open(v, Kind::Eager) }
}
unsafe extern "C" fn open_semaphore(v: *mut Vma) {
    unsafe { open(v, Kind::Semaphore) }
}
unsafe extern "C" fn remap(v: *mut Vma) -> c_int {
    unsafe { zap(v, bounds(v)) };
    0
}
unsafe extern "C" fn fault(_: *mut b::vm_fault) -> b::vm_fault_t {
    b::vm_fault_reason_VM_FAULT_SIGBUS
}

unsafe extern "C" fn close(v: *mut Vma) {
    unsafe {
        let ctx = (*v).vm_private_data.cast::<Context>();
        (*v).vm_private_data = ptr::null_mut();
        if ctx.is_null() || (*ctx).owner != v {
            return;
        }
        let split = (*ctx).split;
        drop(KBox::from_raw(ctx));
        let h = handle(v);
        if h.is_null() {
            return;
        }
        let (start, end) = bounds(v);
        if start == end {
            let _guard = UvmGuard::lock();
            uvm_node::nv_rs_uvm_file_vma_unsplit((*h).state.0.cast(), split);
            return;
        }
        let mm = (*v).vm_mm;
        let exiting = b::atomic_read(&raw const (*mm).__bindgen_anon_1.mm_users) == 0;
        if !exiting {
            zap(v, (start, end));
        }
        close_range(h, v, exiting);
    }
}

// Immutable callback tables. Only Linux callbacks use the C calling convention.
static mut DISABLED: b::vm_operations_struct = b::vm_operations_struct {
    fault: Some(fault),
    ..unsafe { MaybeUninit::zeroed().assume_init() }
};
static mut SEMAPHORE: b::vm_operations_struct = b::vm_operations_struct {
    open: Some(open_semaphore),
    close: Some(close),
    fault: Some(fault),
    ..unsafe { MaybeUninit::zeroed().assume_init() }
};
static mut EAGER: b::vm_operations_struct = b::vm_operations_struct {
    open: Some(open_eager),
    close: Some(close),
    fault: Some(fault),
    mremap: Some(remap),
    ..unsafe { MaybeUninit::zeroed().assume_init() }
};
