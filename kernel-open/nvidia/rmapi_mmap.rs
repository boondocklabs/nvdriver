// SPDX-License-Identifier: MIT

//! RMAPI file mappings for I/O apertures, system pages and the USERD fault path.

use core::mem;
use kernel::bindings as b;

use super::{
    rmapi_device_state::mapping_lease,
    rmapi_file::FileMapping,
    rmapi_mmio::{ScatterHeader, Segment},
    rmapi_platform_mmap::{nv_rs_rmapi_platform_mmap, nv_rs_rmapi_platform_node_live},
    rmapi_system_view::{AllocLock, Allocation},
    rmapi_userd::{nv_rs_rmapi_userd_live_locked, UserdLock},
    FileContext,
};

const EINVAL: i32 = -(b::EINVAL as i32);
const ENODEV: i32 = -(b::ENODEV as i32);
const ERANGE: i32 = -(b::ERANGE as i32);
const EOPNOTSUPP: i32 = -(b::EOPNOTSUPP as i32);
const EAGAIN: i32 = -(b::EAGAIN as i32);
const SIGBUS: b::vm_fault_t = b::vm_fault_reason_VM_FAULT_SIGBUS;

pub(super) const PAGE_SIZE: usize = 1 << b::PAGE_SHIFT;
pub(super) const IO_FLAGS: b::vm_flags_t = b::VM_IO | b::VM_PFNMAP | b::VM_DONTEXPAND | b::VM_DONTDUMP;

#[cfg(not(nv_rs_unified))]
unsafe extern "C" {
    fn nv_rs_file_map_get(owner: u64, out: *mut FileMapping) -> bool;
}

pub(super) fn lookup(_fault_lock: &UserdLock, owner: u64) -> Option<FileMapping> {
    let _alloc = AllocLock::lock();
    #[cfg(nv_rs_unified)]
    {
        // SAFETY: AllocLock excludes any mutation of the mapping ledger.
        let m = unsafe { crate::rmapi_node::memory_os::file_mapping(owner) }?;
        Some(FileMapping {
            owner: m.owner, allocation: core::ptr::with_exposed_provenance_mut(m.alloc_ptr),
            page_index: m.page_index, io_phys: m.io_phys, io_bytes: m.io_bytes,
            protection: m.protection, caching: m.caching, is_io: m.is_io,
        })
    }
    #[cfg(not(nv_rs_unified))]
    {
        let mut mapping = mem::MaybeUninit::<FileMapping>::uninit();
        unsafe { nv_rs_file_map_get(owner, mapping.as_mut_ptr().cast()).then(|| mapping.assume_init()) }
    }
}

pub(super) unsafe fn update_flags(
    vma: *mut b::vm_area_struct,
    clear: b::vm_flags_t,
    set: b::vm_flags_t,
) -> b::vm_flags_t {
    unsafe {
        // The mmap callback owns the VMA exclusively before publication.
        let flags = &raw mut (*vma).__bindgen_anon_2.flags.__vma_flags[0];
        let updated = (flags.read() & !clear) | set;
        flags.write(updated);
        updated
    }
}

use super::page_cache::with_cache_mode;

pub(super) unsafe fn apply_protection(vma: *mut b::vm_area_struct, protection: u32, cache: u32) {
    unsafe {
        if protection & 2 == 0 {
            let flags = update_flags(vma, b::VM_WRITE | b::VM_MAYWRITE, 0);
            (*vma).vm_page_prot = b::vm_get_page_prot(flags);
        }
        (*vma).vm_page_prot = with_cache_mode((*vma).vm_page_prot, cache);
    }
}

unsafe fn map_io(
    file: *mut b::file,
    context: *mut FileContext,
    vma: *mut b::vm_area_struct,
    mapping: FileMapping,
    start: usize,
    size: usize,
) -> i32 {
    if size == 0 || size as u64 > mapping.io_bytes {
        return ERANGE;
    }
    unsafe {
        let minor = (*context).gpu as u32;
        let generation = (*context).generation;
        if nv_rs_rmapi_platform_node_live(minor, generation) {
            if !mapping.allocation.is_null() {
                return EOPNOTSUPP;
            }
            apply_protection(vma, mapping.protection, if mapping.caching == 2 { 2 } else { 1 });
            update_flags(vma, 0, IO_FLAGS);
            return nv_rs_rmapi_platform_mmap(file, vma, minor, generation, mapping.io_phys, size as u64);
        }
        let Some(_lease) = mapping_lease((*context).gpu as usize, (*context).generation) else {
            return ENODEV;
        };
        apply_protection(vma, mapping.protection, if mapping.caching == 2 { 2 } else { 1 });
        update_flags(vma, 0, IO_FLAGS);
        #[cfg(nv_rs_unified)]
        {
            use super::rmapi_sleep_io::{self, State};
            // Serialize the initial insertion and registration with the pause.
            let guard = UserdLock::lock();
            let Some(first) = rmapi_sleep_io::track(&guard, context, mapping.io_bytes) else {
                return ERANGE;
            };
            if rmapi_sleep_io::state(minor, generation) == State::Active {
                let rc = insert_bar(vma, &mapping, start, size);
                if rc != 0 { return rc; }
            }
            (*vma).vm_pgoff = first;
            (*vma).vm_ops = &raw const rmapi_sleep_io::OPS;
            0
        }
        #[cfg(not(nv_rs_unified))]
        insert_bar(vma, &mapping, start, size)
    }
}

unsafe fn insert_bar(vma: *mut b::vm_area_struct, mapping: &FileMapping, start: usize, size: usize) -> i32 {
    // SAFETY: the caller holds the mapping lease and owns this unpublished VMA.
    unsafe {
        let protection = (*vma).vm_page_prot;
        if mapping.allocation.is_null() {
            return b::remap_pfn_range(
                vma, start, (mapping.io_phys >> b::PAGE_SHIFT) as usize, size, protection,
            );
        }

        let header = mapping.allocation.cast::<ScatterHeader>();
        let count = (*header).count as usize;
        let segments = header.add(1).cast::<Segment>();
        let mut address = start;
        let mut remaining = size;
        for index in 0..count {
            if remaining == 0 {
                break;
            }
            let segment = segments.add(index);
            let bytes = (remaining as u64).min((*segment).io_bytes) as usize;
            let result = b::remap_pfn_range(
                vma, address, ((*segment).io_phys >> b::PAGE_SHIFT) as usize, bytes, protection,
            );
            if result != 0 {
                return result;
            }
            // Both values are bounded by the original VMA and its remaining length.
            address = address.wrapping_add(bytes);
            remaining = remaining.wrapping_sub(bytes);
        }
        if remaining != 0 { ERANGE } else { 0 }
    }
}

#[cfg(any(not(nv_rs_vm_insert_pages), nv_rs_rmapi_edu))]
unsafe fn insert_scalar(vma: *mut b::vm_area_struct, start: usize, first: *mut *mut b::page, count: usize) -> i32 {
    for index in 0..count {
        let address = start.wrapping_add(index << b::PAGE_SHIFT);
        // SAFETY: map_ram validated this VMA and the full resident range.
        if unsafe { b::vm_insert_page(vma, address, first.add(index).read()) } != 0 {
            return EAGAIN;
        }
    }
    0
}

unsafe fn map_ram(vma: *mut b::vm_area_struct, mapping: FileMapping, start: usize, pages: usize) -> i32 {
    let Some(end) = mapping.page_index.checked_add(pages as u64) else {
        return ERANGE;
    };
    unsafe {
        let allocation = mapping.allocation.cast::<Allocation>();
        if allocation.is_null() || !(*allocation).external.is_null() || end > (*allocation).count {
            return ERANGE;
        }
        if (*allocation).gtt && pages as u64 > (mapping.io_bytes >> b::PAGE_SHIFT) {
            return ERANGE;
        }
        let cache = (*allocation).page_cache() as u32;
        apply_protection(vma, mapping.protection, cache);
        update_flags(vma, 0, b::VM_DONTEXPAND | b::VM_DONTDUMP);
        if !(*allocation).coherent_cpu.is_null() {
            (*vma).vm_pgoff = mapping.page_index as usize;
            return b::dma_mmap_attrs(
                (*allocation).coherent_dev, vma, (*allocation).coherent_cpu,
                (*allocation).coherent_dma, (*allocation).coherent_bytes, 0,
            );
        }
        (*vma).vm_ops = &raw const nv_rs_rmapi_vm_operations;
        (*vma).vm_private_data = allocation.cast();
        // The file's mapping reference pins the allocation through mmap.
        // This range is bounded by count above. vm_insert_pages borrows
        // the array and takes references only on the pages it inserts.
        let first = (&raw mut (*allocation).pages)
            .cast::<*mut b::page>().add(mapping.page_index as usize);
        #[cfg(nv_rs_vm_insert_pages)]
        {
            #[cfg(nv_rs_rmapi_edu)]
            {
                use crate::edu_page_batch;
                if !edu_page_batch::enabled() {
                    return insert_scalar(vma, start, first, pages);
                }
                if edu_page_batch::fail_mapping(mapping.owner, mapping.page_index, vma, start, first, pages) {
                    return EAGAIN;
                }
            }
            let mut remaining = pages as _;
            let status = b::vm_insert_pages(vma, start, first, &mut remaining);
            // mmap unwinds a partial insertion. Never replay an inserted
            // prefix or drop the file's backing on this error path.
            if status == 0 && remaining == 0 { 0 } else { EAGAIN }
        }
        #[cfg(not(nv_rs_vm_insert_pages))]
        insert_scalar(vma, start, first, pages)
    }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_mmap(file: *mut b::file, vma: *mut b::vm_area_struct) -> i32 {
    unsafe {
        if (*vma).vm_pgoff != 0 || (*vma).__bindgen_anon_2.vm_flags & b::VM_SHARED == 0 {
            return EINVAL;
        }
        let bounds = (*vma).__bindgen_anon_1.__bindgen_anon_1;
        let Some(size) = bounds.vm_end.checked_sub(bounds.vm_start) else {
            return EINVAL;
        };
        let pages = size >> b::PAGE_SHIFT;
        let context = (*file).private_data.cast::<FileContext>();
        #[cfg(all(nv_rs_unified, not(nv_rs_rmapi_edu)))]
        if let Some(result) = super::rmapi_bar1_dynamic::mmap(file, vma, size) {
            return result;
        }
        let guard = UserdLock::lock();
        if (*context).userd_file {
            if !nv_rs_rmapi_userd_live_locked(context.cast()) {
                return ENODEV;
            }
            if pages != 1 {
                return ERANGE;
            }
            // An mmap racing revocation keeps its old immutable cookie.
            (*vma).vm_pgoff = (*context).userd_pgoff;
            drop(guard);
            (*vma).vm_page_prot = with_cache_mode((*vma).vm_page_prot, 2);
            update_flags(vma, 0, IO_FLAGS);
            (*vma).vm_ops = &raw const USERD_OPS;
            return 0;
        }
        let mapping = lookup(&guard, (*context).owner);
        drop(guard);
        let Some(mapping) = mapping else {
            return EINVAL;
        };
        if mapping.is_io {
            map_io(file, context, vma, mapping, bounds.vm_start, size)
        } else {
            map_ram(vma, mapping, bounds.vm_start, pages)
        }
    }
}

unsafe extern "C" fn fail_fault(_: *mut b::vm_fault) -> b::vm_fault_t {
    SIGBUS
}

#[no_mangle]
pub(super) static mut nv_rs_rmapi_vm_operations: b::vm_operations_struct = b::vm_operations_struct {
    fault: Some(fail_fault),
    ..unsafe { mem::MaybeUninit::zeroed().assume_init() }
};

unsafe extern "C" fn userd_fault(fault: *mut b::vm_fault) -> b::vm_fault_t {
    unsafe {
        let fault = (*fault).__bindgen_anon_1;
        let vma = fault.vma;
        let context = (*(*vma).vm_file).private_data.cast::<FileContext>();
        let guard = UserdLock::lock();
        if fault.pgoff != (*context).userd_pgoff || !nv_rs_rmapi_userd_live_locked(context.cast()) {
            return SIGBUS;
        }
        let Some(mapping) = lookup(&guard, (*context).owner) else {
            return SIGBUS;
        };
        if !mapping.is_io || mapping.io_bytes != PAGE_SIZE as u64 {
            return SIGBUS;
        }
        b::vmf_insert_pfn_prot(
            vma, fault.address, (mapping.io_phys >> b::PAGE_SHIFT) as usize, (*vma).vm_page_prot,
        )
    }
}

static mut USERD_OPS: b::vm_operations_struct = b::vm_operations_struct {
    fault: Some(userd_fault),
    ..unsafe { mem::MaybeUninit::zeroed().assume_init() }
};
