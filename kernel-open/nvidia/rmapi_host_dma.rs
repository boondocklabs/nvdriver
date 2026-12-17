// SPDX-License-Identifier: MIT

//! Per-GPU DMA caches for RMAPI system pages.

use core::{ffi::c_void, mem, ptr};
use kernel::bindings as b;

use super::{
    rmapi_device_state::{
        nv_rs_rmapi_gpu_device_get, nv_rs_rmapi_gpu_device_live, nv_rs_rmapi_gpu_dma_bits, nv_rs_rmapi_gpu_negotiate_dma,
    },
    rmapi_system_view::{page_at, physical, pinned_alias, AllocLock, Allocation},
};

const INVALID_ARGUMENT: u32 = 0x1f;
const NO_MEMORY: u32 = 0x51;
const NOT_SUPPORTED: u32 = 0x56;
const PAGE_SIZE: usize = 1 << b::PAGE_SHIFT;
const MAX_SEGMENT: u32 = 0x80000000;
const BIDIRECTIONAL: b::dma_data_direction = b::dma_data_direction::DMA_BIDIRECTIONAL;

#[repr(C)]
pub(crate) struct Mapping {
    device: *mut b::device,
    direction: b::dma_data_direction,
    gpu_id: u32,
    contiguous: bool,
    coherent: bool,
    needs_sync: bool,
    count: u64,
    sg_table: b::sg_table,
    sg_mapped: bool,
    #[cfg(nv_rs_unified)]
    next: *mut Mapping,
    encoded: [u64; 0],
}

unsafe extern "C" {
    fn nv_rs_dma_reg_find(allocation: *mut c_void, gpu_id: u32, device: *mut c_void) -> *mut c_void;
    fn nv_rs_dma_reg_insert(
        allocation: *mut c_void, gpu_id: u32, device: *mut c_void, mapping: *mut c_void,
        needs_sync: bool,
    ) -> u32;
    fn nv_rs_dma_reg_has_any_needs_sync() -> bool;
    fn nv_rs_dma_reg_slot_len() -> usize;
    fn nv_rs_dma_reg_entry_at(index: usize, allocation: *mut *mut c_void, device: *mut *mut c_void,
        mapping: *mut *mut c_void, needs_sync: *mut bool) -> bool;
    fn nv_rs_dma_reg_mark_needs_sync(allocation: *mut c_void, gpu_id: u32, device: *mut c_void) -> bool;
    fn nv_rs_dma_reg_can_admit(allocation: *mut c_void, exclude: *mut c_void, needs_sync: bool) -> bool;
    fn nv_rs_dma_reg_pop_for_alloc(allocation: *mut c_void) -> *mut c_void;
    fn nv_rs_dma_reg_pop_for_dev(device: *mut c_void) -> *mut c_void;
    #[cfg(not(nv_rs_unified))]
    fn nv_rs_dma_reg_for_each_alloc(allocation: *mut c_void, cb: Option<unsafe extern "C" fn(*mut c_void, *mut c_void)>, ctx: *mut c_void);
}

pub(crate) unsafe fn address_needs_sync(device: *mut b::device, address: u64, page: *mut b::page) -> bool {
    unsafe {
        if device.is_null() || page.is_null() { return true; }
        #[cfg(any(CONFIG_ARCH_HAS_SYNC_DMA_FOR_DEVICE, CONFIG_ARCH_HAS_SYNC_DMA_FOR_CPU,
                  CONFIG_ARCH_HAS_SYNC_DMA_FOR_CPU_ALL))]
        if (*device).flags[0] & (1 << b::struct_device_flags_DEV_FLAG_DMA_COHERENT) == 0 {
            return true;
        }
        #[cfg(CONFIG_IOMMU_API)]
        {
            let domain = b::iommu_get_domain_for_dev(device);
            if !domain.is_null() && (*domain).type_ != b::IOMMU_DOMAIN_IDENTITY {
                let mapped = b::iommu_iova_to_phys(domain, address & !((PAGE_SIZE as u64) - 1));
                return mapped == 0 || mapped != physical(page);
            }
        }
        b::__dma_need_sync(device, address)
    }
}

/// Admission is serialized by the allocation mutex. A conflicting mapping can
/// alias through a different allocation token, so the registry key alone is insufficient.
unsafe fn admit_range(allocation: *mut Allocation, start: u64, count: u64,
    candidate_sync: bool, exclude: *mut Mapping) -> Result<(), u32> {
    unsafe {
        let mut budget = 1_000_000usize;
        if candidate_sync && pinned_alias(allocation, start, count)? {
            return Err(NOT_SUPPORTED);
        }
        if candidate_sync {
            // A single streaming map must never own two bounce buffers for the
            // same physical page, including aliases inside one allocation.
            for page in start..start + count {
                let candidate = physical(page_at(allocation, page));
                for other_page in 0..(*allocation).count {
                    if other_page == page { continue; }
                    let in_candidate = other_page >= start && other_page < start + count;
                    if in_candidate && other_page < page { continue; }
                    if !in_candidate && (exclude.is_null() || entry(exclude, other_page).read() == 0) {
                        continue;
                    }
                    if budget == 0 { return Err(NO_MEMORY); }
                    budget -= 1;
                    if candidate == physical(page_at(allocation, other_page)) {
                        return Err(NOT_SUPPORTED);
                    }
                }
            }
        }
        if !nv_rs_dma_reg_can_admit(allocation.cast(), exclude.cast(), candidate_sync) {
            return Err(NOT_SUPPORTED);
        }
        if !candidate_sync && !nv_rs_dma_reg_has_any_needs_sync() { return Ok(()); }
        for slot in 0..nv_rs_dma_reg_slot_len() {
            let mut raw_allocation: *mut c_void = ptr::null_mut();
            let mut raw_mapping: *mut c_void = ptr::null_mut();
            let mut peer_sync = false;
            if !nv_rs_dma_reg_entry_at(slot, &mut raw_allocation, ptr::null_mut(),
                    &mut raw_mapping, &mut peer_sync) { continue; }
            let peer = raw_mapping.cast::<Mapping>();
            if peer == exclude || (!candidate_sync && !peer_sync) { continue; }
            let other = raw_allocation.cast::<Allocation>();
            for page in start..start + count {
                let candidate = physical(page_at(allocation, page));
                for mapped_page in 0..(*peer).count {
                    if budget == 0 { return Err(NO_MEMORY); }
                    budget -= 1;
                    if entry(peer, mapped_page).read() != 0 &&
                        candidate == physical(page_at(other, mapped_page)) {
                        return Err(NOT_SUPPORTED);
                    }
                }
            }
        }
        Ok(())
    }
}

/// Called with the allocation mutex held. A nonzero result means a bounced mapping
/// shares a physical page with this byte range; the scan limit fails closed.
pub(super) unsafe fn bounced_alias(allocation: *mut Allocation, offset: u64, length: u64) -> Result<bool, u32> {
    unsafe {
        if length == 0 || !nv_rs_dma_reg_has_any_needs_sync() { return Ok(false); }
        let end = offset.checked_add(length).ok_or(INVALID_ARGUMENT)?;
        let first = offset >> b::PAGE_SHIFT;
        let last = (end - 1) >> b::PAGE_SHIFT;
        let mut budget = 1_000_000usize;
        for slot in 0..nv_rs_dma_reg_slot_len() {
            let mut other_allocation: *mut c_void = ptr::null_mut();
            let mut raw: *mut c_void = ptr::null_mut();
            let mut needs_sync = false;
            if !nv_rs_dma_reg_entry_at(slot, &mut other_allocation, ptr::null_mut(), &mut raw, &mut needs_sync)
                || !needs_sync { continue; }
            let other = other_allocation.cast::<Allocation>();
            let mapping = raw.cast::<Mapping>();
            for page in first..=last {
                let target_phys = physical(page_at(allocation, page));
                for mapped_page in 0..(*mapping).count {
                    if budget == 0 { return Err(NO_MEMORY); }
                    budget -= 1;
                    if entry(mapping, mapped_page).read() != 0
                        && target_phys == physical(page_at(other, mapped_page)) {
                        return Ok(true);
                    }
                }
            }
        }
        Ok(false)
    }
}

struct DeviceRef(*mut b::device);

impl Drop for DeviceRef {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { b::put_device(self.0) };
        }
    }
}

unsafe fn entry(mapping: *mut Mapping, index: u64) -> *mut u64 {
    unsafe { (&raw mut (*mapping).encoded).cast::<u64>().add(index as usize) }
}

unsafe fn dma_map(
    device: *mut b::device,
    page: *mut b::page,
    bytes: usize,
    direction: b::dma_data_direction,
) -> Result<b::dma_addr_t, u32> {
    let address = unsafe { b::dma_map_page_attrs(device, page, 0, bytes, direction, 0) };
    #[cfg(CONFIG_DMA_API_DEBUG)]
    unsafe {
        b::debug_dma_mapping_error(device, address);
    }
    if address == b::dma_addr_t::MAX {
        Err(NO_MEMORY)
    } else {
        Ok(address)
    }
}

unsafe fn dma_unmap(device: *mut b::device, encoded: u64, bytes: usize, direction: b::dma_data_direction, attrs: usize) {
    if encoded != 0 {
        unsafe { b::dma_unmap_page_attrs(device, encoded.wrapping_sub(1), bytes, direction, attrs) };
    }
}

/// Link a newly inserted ledger record. The caller holds AllocLock and pins both objects.
#[cfg(nv_rs_unified)]
pub(crate) unsafe fn link_mapping(allocation: *mut Allocation, mapping: *mut Mapping) {
    unsafe {
        (*mapping).next = (*allocation).dma_head;
        (*allocation).dma_head = mapping;
    }
}

/// Unlink a retired ledger record before releasing or abandoning the backing.
#[cfg(nv_rs_unified)]
pub(crate) unsafe fn unlink_mapping(allocation: *mut Allocation, mapping: *mut Mapping) {
    // AllocLock serializes all list mutations and protects both pointees.
    unsafe {
        let mut link = &raw mut (*allocation).dma_head;
        while !(*link).is_null() {
            if *link == mapping {
                *link = (*mapping).next;
                (*mapping).next = ptr::null_mut();
                return;
            }
            link = &raw mut (**link).next;
        }
        debug_assert!(false, "retired DMA map was missing from its allocation");
    }
}

unsafe fn destroy(mapping: *mut Mapping, attrs: usize) {
    unsafe {
        let device = (*mapping).device;
        if (*mapping).coherent {
            // The coherent allocation owns the DMA mapping.
        } else if (*mapping).sg_mapped {
            let table = &raw mut (*mapping).sg_table;
            b::dma_unmap_sgtable(device, table, (*mapping).direction, attrs);
            b::sg_free_table(table);
        } else if (*mapping).contiguous {
            dma_unmap(device, entry(mapping, 0).read(), ((*mapping).count as usize) << b::PAGE_SHIFT, (*mapping).direction, attrs);
        } else {
            for index in 0..(*mapping).count {
                dma_unmap(device, entry(mapping, index).read(), PAGE_SIZE, (*mapping).direction, attrs);
            }
        }
        b::put_device(device);
        b::kvfree(mapping.cast());
    }
}

unsafe fn map_whole(mapping: *mut Mapping, allocation: *mut Allocation) {
    unsafe {
        let count = (*mapping).count;
        if count < 2 || count > u64::from(u32::MAX) {
            return;
        }
        let table = &raw mut (*mapping).sg_table;
        let pages = (&raw mut (*allocation).pages).cast::<*mut b::page>();
        if b::sg_alloc_table_from_pages_segment(
            table, pages, count as u32, 0, (count as usize) << b::PAGE_SHIFT, MAX_SEGMENT, b::GFP_KERNEL_ACCOUNT,
        ) != 0 {
            return;
        }

        let device = (*mapping).device;
        if b::dma_map_sgtable(device, table, (*mapping).direction, 0) != 0 {
            b::sg_free_table(table);
            return;
        }
        let mut sg = (*table).sgl;
        let mut index = 0;
        for _ in 0..(*table).nents {
            #[cfg(CONFIG_NEED_SG_DMA_LENGTH)]
            let length = (*sg).dma_length as usize;
            #[cfg(not(CONFIG_NEED_SG_DMA_LENGTH))]
            let length = (*sg).length as usize;
            let mut offset = 0;
            while offset < length && index < count {
                let encoded = (*sg).dma_address.wrapping_add(offset as u64).wrapping_add(1);
                entry(mapping, index).write(encoded);
                index = index.wrapping_add(1);
                offset = offset.wrapping_add(PAGE_SIZE);
            }
            sg = b::sg_next(sg);
        }
        if index != count {
            b::dma_unmap_sgtable(device, table, (*mapping).direction, b::DMA_ATTR_SKIP_CPU_SYNC as usize);
            b::sg_free_table(table);
            #[cfg(nv_rs_unified)]
            crate::mem_ops_native::fill_bytes(entry(mapping, 0).cast(), 0, count as usize * core::mem::size_of::<u64>());
            #[cfg(not(nv_rs_unified))]
            ptr::write_bytes(entry(mapping, 0), 0, count as usize);
            return;
        }
        (*mapping).sg_mapped = true;
        for page in 0..count {
            if address_needs_sync(device, entry(mapping, page).read() - 1, page_at(allocation, page)) {
                (*mapping).needs_sync = true;
                break;
            }
        }
    }
}

unsafe fn mapping_new(
    device: &mut DeviceRef, gpu_id: u32, count: u64, direction: b::dma_data_direction,
) -> Result<*mut Mapping, u32> {
    let bytes = (count as usize).checked_mul(mem::size_of::<u64>())
        .and_then(|bytes| bytes.checked_add(mem::size_of::<Mapping>()))
        .ok_or(NO_MEMORY)?;
    let mapping = unsafe {
        b::__kvmalloc_node_noprof(
            bytes, ptr::null_mut(), mem::align_of::<Mapping>(),
            b::GFP_KERNEL_ACCOUNT | b::__GFP_ZERO, b::NUMA_NO_NODE,
        )
    }.cast::<Mapping>();
    if mapping.is_null() {
        return Err(NO_MEMORY);
    }
    unsafe {
        (*mapping).device = mem::replace(&mut device.0, ptr::null_mut());
        (*mapping).gpu_id = gpu_id;
        (*mapping).count = count;
        (*mapping).direction = direction;
    }
    Ok(mapping)
}

unsafe fn map_addresses(
    mapping: *mut Mapping, allocation: *mut Allocation, start: u64, count: u64, out: *mut u64,
) -> Result<(), u32> {
    unsafe {
        let device = (*mapping).device;
        if (*mapping).coherent {
            for offset in 0..count {
                out.add(offset as usize).write((*allocation).coherent_dma + ((start + offset) << b::PAGE_SHIFT));
            }
            return Ok(());
        }
        if (*allocation).contiguous && entry(mapping, start).read() == 0 {
            let bytes = ((*allocation).count as usize) << b::PAGE_SHIFT;
            let address = dma_map(device, page_at(allocation, 0), bytes, (*mapping).direction)?;
            let mut needs_sync = (*mapping).needs_sync;
            for page in 0..(*allocation).count {
                if address_needs_sync(device, address + (page << b::PAGE_SHIFT), page_at(allocation, page)) {
                    needs_sync = true;
                    break;
                }
            }
            if let Err(status) = admit_range(allocation, 0, (*allocation).count, needs_sync, mapping) {
                b::dma_unmap_page_attrs(device, address, bytes, (*mapping).direction, b::DMA_ATTR_SKIP_CPU_SYNC as usize);
                return Err(status);
            }
            if needs_sync && !(*mapping).needs_sync {
                if !nv_rs_dma_reg_mark_needs_sync(allocation.cast(), (*mapping).gpu_id, device.cast()) {
                    b::dma_unmap_page_attrs(device, address, bytes, (*mapping).direction, b::DMA_ATTR_SKIP_CPU_SYNC as usize);
                    return Err(NOT_SUPPORTED);
                }
                (*mapping).needs_sync = true;
            }
            (*mapping).contiguous = true;
            for index in 0..(*allocation).count {
                let encoded = address.wrapping_add(index << b::PAGE_SHIFT).wrapping_add(1);
                entry(mapping, index).write(encoded);
            }
        }
        for offset in 0..count {
            let index = start.wrapping_add(offset);
            let slot = entry(mapping, index);
            let mut encoded = slot.read();
            if encoded == 0 {
                let address = dma_map(device, page_at(allocation, index), PAGE_SIZE, (*mapping).direction)?;
                let sync = address_needs_sync(device, address, page_at(allocation, index));
                if let Err(status) = admit_range(allocation, index, 1, (*mapping).needs_sync || sync, mapping) {
                    b::dma_unmap_page_attrs(device, address, PAGE_SIZE, (*mapping).direction, b::DMA_ATTR_SKIP_CPU_SYNC as usize);
                    return Err(status);
                }
                if sync && !(*mapping).needs_sync {
                    if !nv_rs_dma_reg_mark_needs_sync(allocation.cast(), (*mapping).gpu_id, device.cast()) {
                        b::dma_unmap_page_attrs(device, address, PAGE_SIZE, (*mapping).direction, b::DMA_ATTR_SKIP_CPU_SYNC as usize);
                        return Err(NOT_SUPPORTED);
                    }
                    (*mapping).needs_sync = true;
                }
                encoded = address.wrapping_add(1);
                slot.write(encoded);
            }
            out.add(offset as usize).write(encoded.wrapping_sub(1));
        }
        Ok(())
    }
}

unsafe fn map_pages(
    gpu_id: u32, token: u64, start: u64, count: u64, out: *mut u64, prefer_scatter: bool, peek: bool,
) -> u32 {
    let result = (|| unsafe {
        if out.is_null() || count == 0 {
            return Err(INVALID_ARGUMENT);
        }
        let mut reference = DeviceRef(nv_rs_rmapi_gpu_device_get(gpu_id));
        let device = reference.0;
        if !device.is_null() {
            nv_rs_rmapi_gpu_negotiate_dma(gpu_id, nv_rs_rmapi_gpu_dma_bits(gpu_id));
        }

        let lock = AllocLock::lock();
        let allocation = lock.find(token)?;
        let end = start.checked_add(count).ok_or(INVALID_ARGUMENT)?;
        if end > (*allocation).count {
            return Err(INVALID_ARGUMENT);
        }
        let external = (*allocation).external;
        if !external.is_null() {
            if (*external).gpu != gpu_id {
                return Err(INVALID_ARGUMENT);
            }
            for offset in 0..count {
                out.add(offset as usize)
                    .write(super::rmapi_external::address(external, start.wrapping_add(offset)));
            }
            return Ok(());
        }
        if device.is_null() {
            for offset in 0..count {
                let index = start.wrapping_add(offset);
                out.add(offset as usize).write(physical(page_at(allocation, index)));
            }
            return Ok(());
        }
        if !nv_rs_rmapi_gpu_device_live(gpu_id, device) {
            return Err(INVALID_ARGUMENT);
        }

        let mut mapping = nv_rs_dma_reg_find(allocation.cast(), gpu_id, device.cast()).cast::<Mapping>();
        if peek {
            if mapping.is_null() { return Err(NOT_SUPPORTED); }
            if !(*mapping).coherent {
                for index in start..end {
                    if entry(mapping, index).read() == 0 { return Err(NOT_SUPPORTED); }
                }
            }
        }
        if mapping.is_null() {
            mapping = mapping_new(&mut reference, gpu_id, (*allocation).count,
                if (*allocation).user_pinned && !(*allocation).writable {
                    b::dma_data_direction::DMA_TO_DEVICE
                } else {
                    BIDIRECTIONAL
                })?;
            // Preserve single-lookup versus batch-first scatter setup.
            if prefer_scatter {
                map_whole(mapping, allocation);
            }
            if (*mapping).sg_mapped {
                if let Err(status) = admit_range(allocation, 0, (*mapping).count,
                    (*mapping).needs_sync, ptr::null_mut()) {
                    destroy(mapping, b::DMA_ATTR_SKIP_CPU_SYNC as usize);
                    return Err(status);
                }
            }
            let inserted = nv_rs_dma_reg_insert(allocation.cast(), gpu_id, device.cast(),
                mapping.cast(), (*mapping).needs_sync);
            if inserted != 0 {
                destroy(mapping, b::DMA_ATTR_SKIP_CPU_SYNC as usize);
                return Err(inserted);
            }
        }
        map_addresses(mapping, allocation, start, count, out)
    })();
    result.err().unwrap_or(0)
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_os_page_dma(gpu_id: u32, token: u64, page: u64, out: *mut u64) -> u32 {
    unsafe { map_pages(gpu_id, token, page, 1, out, true, false) }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_os_page_dma_batch(
    gpu_id: u32, token: u64, start: u64, count: u64, out: *mut u64,
) -> u32 {
    unsafe { map_pages(gpu_id, token, start, count, out, false, false) }
}

struct SyncContext {
    gpu_id: u32,
    offset: u64,
    length: u64,
    for_device: bool,
}

unsafe fn sync_mapping(mapping: *mut Mapping, ctx: &SyncContext) {
    unsafe {
        if (ctx.gpu_id != 0 && (*mapping).gpu_id != ctx.gpu_id) || ctx.length == 0 || (*mapping).coherent {
            return;
        }
        let Some(end) = ctx.offset.checked_add(ctx.length) else { return };
        let sync = |address: u64, length: usize| {
            if ctx.for_device {
                b::__dma_sync_single_for_device((*mapping).device, address, length, (*mapping).direction);
            } else {
                b::__dma_sync_single_for_cpu((*mapping).device, address, length, (*mapping).direction);
            }
        };
        if (*mapping).sg_mapped {
            let mut sg = (*mapping).sg_table.sgl;
            let mut segment_start = 0u64;
            for _ in 0..(*mapping).sg_table.nents {
                #[cfg(CONFIG_NEED_SG_DMA_LENGTH)]
                let segment_len = (*sg).dma_length as u64;
                #[cfg(not(CONFIG_NEED_SG_DMA_LENGTH))]
                let segment_len = (*sg).length as u64;
                let segment_end = segment_start.saturating_add(segment_len);
                let start = ctx.offset.max(segment_start);
                let stop = end.min(segment_end);
                if start < stop {
                    let mut at = start;
                    while at < stop {
                        let piece = (stop - at).min(PAGE_SIZE as u64 - (at & (PAGE_SIZE as u64 - 1)));
                        sync((*sg).dma_address + at - segment_start, piece as usize);
                        at += piece;
                    }
                }
                if segment_end >= end { break; }
                segment_start = segment_end;
                sg = b::sg_next(sg);
            }
            return;
        }
        if (*mapping).contiguous {
            let encoded = entry(mapping, 0).read();
            let stop = end.min((*mapping).count.saturating_mul(PAGE_SIZE as u64));
            if encoded != 0 && ctx.offset < stop {
                sync(encoded - 1 + ctx.offset, (stop - ctx.offset) as usize);
            }
            return;
        }
        let last = ((end - 1) >> b::PAGE_SHIFT).min((*mapping).count.saturating_sub(1));
        let first = ctx.offset >> b::PAGE_SHIFT;
        if first > last { return; }
        for page in first..=last {
            let encoded = entry(mapping, page).read();
            if encoded == 0 { continue; }
            let base = page << b::PAGE_SHIFT;
            let start = ctx.offset.max(base);
            let stop = end.min(base + PAGE_SIZE as u64);
            sync(encoded - 1 + start - base, (stop - start) as usize);
        }
    }
}

#[cfg(not(nv_rs_unified))]
unsafe extern "C" fn sync_mapping_standalone(raw: *mut c_void, ctx: *mut c_void) {
    unsafe { sync_mapping(raw.cast(), &*ctx.cast::<SyncContext>()) };
}

pub(super) unsafe fn sync_range(
    allocation: *mut Allocation, gpu_id: u32, offset: u64, length: usize, for_device: bool,
) {
    if length == 0 {
        return;
    }
    let ctx = SyncContext { gpu_id, offset, length: length as u64, for_device };
    #[cfg(nv_rs_unified)]
    unsafe {
        let mut mapping = (*allocation).dma_head;
        while !mapping.is_null() {
            sync_mapping(mapping, &ctx);
            mapping = (*mapping).next;
        }
    }
    #[cfg(not(nv_rs_unified))]
    {
        let mut ctx = ctx;
        unsafe {
            nv_rs_dma_reg_for_each_alloc(
                allocation.cast(), Some(sync_mapping_standalone), (&raw mut ctx).cast(),
            )
        };
    }
}

/// Synchronize a bounced mapping reached through another allocation or through
/// a repeated page in a pinned user allocation. The caller holds AllocLock.
pub(super) unsafe fn sync_bounced_alias(allocation: *mut Allocation, offset: u64,
    length: usize, for_device: bool) {
    unsafe {
        if length == 0 || !nv_rs_dma_reg_has_any_needs_sync() { return; }
        let Some(end) = offset.checked_add(length as u64) else { return; };
        let mut at = offset;
        while at < end {
            let page = at >> b::PAGE_SHIFT;
            let in_page = at & (PAGE_SIZE as u64 - 1);
            let chunk = (end - at).min(PAGE_SIZE as u64 - in_page);
            let target = physical(page_at(allocation, page));
            for slot in 0..nv_rs_dma_reg_slot_len() {
                let mut raw_allocation: *mut c_void = ptr::null_mut();
                let mut raw_mapping: *mut c_void = ptr::null_mut();
                let mut needs_sync = false;
                if !nv_rs_dma_reg_entry_at(slot, &mut raw_allocation, ptr::null_mut(),
                    &mut raw_mapping, &mut needs_sync) || !needs_sync { continue; }
                let other = raw_allocation.cast::<Allocation>();
                let mapping = raw_mapping.cast::<Mapping>();
                for mapped_page in 0..(*mapping).count {
                    let encoded = entry(mapping, mapped_page).read();
                    if encoded == 0 || target != physical(page_at(other, mapped_page)) { continue; }
                    let address = encoded - 1 + in_page;
                    if for_device {
                        b::__dma_sync_single_for_device((*mapping).device, address,
                            chunk as usize, (*mapping).direction);
                    } else {
                        b::__dma_sync_single_for_cpu((*mapping).device, address,
                            chunk as usize, (*mapping).direction);
                    }
                    break;
                }
            }
            at += chunk;
        }
    }
}

fn unmap_all(mut pop: impl FnMut() -> *mut Mapping) {
    loop {
        let _lock = AllocLock::lock();
        let mapping = pop();
        if mapping.is_null() {
            return;
        }
        unsafe { destroy(mapping, 0) };
    }
}

#[no_mangle]
pub(super) extern "C" fn nv_rs_rmapi_alloc_unmap_dma(allocation: *mut c_void) {
    unmap_all(|| unsafe { nv_rs_dma_reg_pop_for_alloc(allocation).cast() });
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_rmapi_allocs_unmap_dev(device: *mut b::device) {
    if !device.is_null() {
        unmap_all(|| unsafe { nv_rs_dma_reg_pop_for_dev(device.cast()).cast() });
    }
}

/// Attach the initial device reference and DMA address of a coherent allocation.
pub(super) unsafe fn insert_coherent(
    allocation: *mut Allocation, gpu_id: u32, device: *mut b::device, dma: b::dma_addr_t,
) -> Result<(), u32> {
    let mut reference = DeviceRef(unsafe { b::get_device(device) });
    let mapping = unsafe { mapping_new(&mut reference, gpu_id, 1, BIDIRECTIONAL)? };
    unsafe {
        (*mapping).coherent = true;
        entry(mapping, 0).write(dma.wrapping_add(1));
        if nv_rs_dma_reg_insert(allocation.cast(), gpu_id, device.cast(), mapping.cast(), false) != 0 {
            destroy(mapping, 0);
            return Err(NO_MEMORY);
        }
    }
    Ok(())
}

/// Remove DMA registry entries without unmapping GPU-visible memory after a failed teardown.
pub(super) unsafe fn abandon_maps(allocation: *mut Allocation) -> u64 {
    let mut count = 0;
    while !unsafe { nv_rs_dma_reg_pop_for_alloc(allocation.cast()) }.is_null() {
        count += 1;
    }
    count
}

pub(crate) unsafe fn nv_rs_rmapi_os_page_dma_peek_batch(
    gpu: u32, token: u64, start: u64, count: u64, out: *mut u64,
) -> u32 {
    unsafe { map_pages(gpu, token, start, count, out, false, true) }
}
