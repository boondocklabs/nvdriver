// SPDX-License-Identifier: MIT

//! Per-GPU DMA caches for RMAPI system pages.

use core::{ffi::c_void, mem, ptr};
use kernel::bindings as b;
#[cfg(nv_rs_unified)]
use core::pin::Pin;
#[cfg(nv_rs_unified)]
use kernel::sync::Mutex;

use super::{
    rmapi_device_state::{
        nv_rs_rmapi_gpu_device_get, nv_rs_rmapi_gpu_device_live, nv_rs_rmapi_gpu_dma_bits, ensure_default_dma,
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
    guard_pinned: bool,
    private_gtt: bool,
    guard_page: *mut b::page,
    guard_charge: u64,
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
                    if !in_candidate && (exclude.is_null() || encoded_at(exclude, other_page) == 0) {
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
                    if encoded_at(peer, mapped_page) != 0 &&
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
                    if encoded_at(mapping, mapped_page) != 0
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

fn span_base(base: u64, start: u64, count: u64) -> Result<u64, u32> {
    let pages = (u64::MAX - base) / PAGE_SIZE as u64;
    if count == 0 || base % PAGE_SIZE as u64 != 0 || start > pages || count > pages - start {
        return Err(0x1e); // NV_ERR_INVALID_ADDRESS
    }
    Ok(base + start * PAGE_SIZE as u64)
}

// One immutable DMA segment can be represented by its first usable address.
// The guard has already been skipped when entry zero was populated.
unsafe fn linear_sg(mapping: *mut Mapping) -> bool {
    unsafe { (*mapping).sg_mapped && (*mapping).sg_table.nents == 1 }
}

unsafe fn encoded_at(mapping: *mut Mapping, index: u64) -> u64 {
    unsafe {
        if linear_sg(mapping) {
            entry(mapping, 0).read().wrapping_add(index << b::PAGE_SHIFT)
        } else {
            entry(mapping, index).read()
        }
    }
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
            free_guard(mapping);
        } else if (*mapping).contiguous {
            dma_unmap(device, entry(mapping, 0).read(), ((*mapping).count as usize) << b::PAGE_SHIFT, (*mapping).direction, attrs);
        } else {
            for index in 0..(*mapping).count {
                dma_unmap(device, encoded_at(mapping, index), PAGE_SIZE, (*mapping).direction, attrs);
            }
        }
        b::put_device(device);
        b::kvfree(mapping.cast());
    }
}

// Estimate AMD-Vi v1 NextLevel=7 coverage for one physical run.
// Aligned 512 KiB interiors use large entries and must not count as NL7.
fn amd_coverage(iova: u64, phys: u64, len: u64) -> (u64, u64) {
    let covered = |size: u64| {
        if (iova ^ phys) & (size - 1) != 0 {
            return 0;
        }
        let start = (iova + size - 1) & !(size - 1);
        let end = (iova + len) & !(size - 1);
        end.saturating_sub(start)
    };
    let large = covered(512 << 10);
    (covered(8192) - large, large)
}

fn guard_benefits(bytes: u64, normal: u64, shifted: u64, large: u64) -> bool {
    bytes >= 32 << 20 && normal >= (bytes / 8).min(32 << 20)
        && large <= bytes / 2 && shifted < normal
}

#[cfg(all(nv_rs_unified, CONFIG_IOMMU_API))]
unsafe fn amd_guard_eligible(mapping: *mut Mapping) -> bool {
    // SAFETY: Mapping holds the device, and the PCI reference pins its parent.
    unsafe {
        let dev = (*mapping).device;
        let count = (*mapping).count;
        if PAGE_SIZE != 4096 || count < 8192 || count >= u64::from(u32::MAX) {
            return false;
        }
        let domain = b::iommu_get_domain_for_dev(dev);
        if domain.is_null() || (*domain).type_ == b::IOMMU_DOMAIN_IDENTITY
            || (*domain).pgsize_bitmap & 8192 == 0 {
            return false;
        }
        let Some(iommu) = (*dev).iommu.as_ref() else { return false };
        let Some(unit) = iommu.iommu_dev.as_ref() else { return false };
        let Some(controller) = unit.dev.as_ref() else { return false };
        let name = controller.kobj.name;
        if name.is_null() || !b"ivhd".iter().enumerate().all(|(i, byte)| *name.cast::<u8>().add(i) == *byte) {
            return false;
        }
        let Some(pci) = super::rmapi_device_state::pci_device((*mapping).gpu_id) else { return false };
        if (&raw mut (*pci.0).dev) != dev || (*pci.0).untrusted() != 0 {
            return false;
        }
        let boundary = (*dev).dma_parms.as_ref().map_or(0, |p| p.segment_boundary_mask);
        let mask = if boundary == 0 { u32::MAX as u64 } else { boundary as u64 };
        (count + 1) * 4096 - 1 <= mask
    }
}

fn guard_charges(entries: u32, per_chunk: u64) -> (u64, u64) {
    let pages = |n: u64| (n - 1).div_ceil(per_chunk - 1).max(1);
    let keep = 1 + pages(u64::from(entries) + 1);
    (keep + 1 + pages(u64::from(entries)), keep)
}

unsafe fn free_guard(mapping: *mut Mapping) {
    #[cfg(all(nv_rs_unified, CONFIG_IOMMU_API))]
    unsafe {
        let page = mem::replace(&mut (*mapping).guard_page, ptr::null_mut());
        if !page.is_null() {
            b::__free_pages(page, 0);
            let charge = mem::take(&mut (*mapping).guard_charge);
            let _lock = (*mapping).private_gtt.then(AllocLock::lock);
            crate::rmapi_node::memory_os::nv_rs_alloc_reg_uncharge_extra(charge, (*mapping).guard_pinned);
        }
    }
}

// Private GTT builds take AllocLock only for ledger updates. Keep the original
// table until the complete replacement is ready so every miss is reversible.
#[cfg(all(nv_rs_unified, CONFIG_IOMMU_API))]
unsafe fn try_guard(mapping: *mut Mapping, allocation: *mut Allocation) {
    use crate::rmapi_node::memory_os::{nv_rs_alloc_reg_charge_extra, nv_rs_alloc_reg_uncharge_extra};
    use super::{rmapi_globals, rmapi_pages};
    unsafe {
        if !amd_guard_eligible(mapping) { return; }
        let table = &raw mut (*mapping).sg_table;
        let entries = (*table).orig_nents;
        if entries == 0 || entries == u32::MAX { return; }
        let mut src = (*table).sgl;
        let (mut bytes, mut normal, mut shifted, mut large) = (0, 0, 0, 0);
        for _ in 0..entries {
            // sg_next skips chain links. The low two bits are SG_CHAIN/SG_END.
            let page = ((*src).page_link & !3) as *mut b::page;
            let phys = physical(page) + u64::from((*src).offset);
            let len = u64::from((*src).length);
            let (nl7, fast) = amd_coverage(bytes, phys, len);
            normal += nl7;
            large += fast;
            shifted += amd_coverage(bytes + 4096, phys, len).0;
            bytes += len;
            src = b::sg_next(src);
        }
        if !guard_benefits(bytes, normal, shifted, large) { return; }
        let pinned = (*allocation).user_pinned;
        let per_chunk = (PAGE_SIZE / mem::size_of::<b::scatterlist>()) as u64;
        // Native mappings do not prepay scatterlist storage in the RM ledger.
        let (peak, keep) = guard_charges(entries, per_chunk);
        {
            let _lock = (*mapping).private_gtt.then(AllocLock::lock);
            if !nv_rs_alloc_reg_charge_extra(peak, pinned, rmapi_pages::pooled_pages(),
                rmapi_globals::nv_rs_rmapi_total_max_pages(), rmapi_globals::nv_rs_rmapi_memory_max_pages()) {
                return;
            }
        }
        let flags = b::GFP_KERNEL_ACCOUNT | b::__GFP_ZERO;
        let mut pad = b::alloc_pages_noprof(flags, 0);
        let first = physical(page_at(allocation, 0));
        if !pad.is_null() && physical(pad) + 4096 == first {
            let other = b::alloc_pages_noprof(flags, 0);
            b::__free_pages(pad, 0);
            pad = other;
        }
        let mut padded = b::sg_table::default();
        if pad.is_null() || physical(pad) + 4096 == first
            || b::sg_alloc_table(&mut padded, entries + 1, b::GFP_KERNEL_ACCOUNT) != 0 {
            if !pad.is_null() { b::__free_pages(pad, 0); }
            let _lock = (*mapping).private_gtt.then(AllocLock::lock);
            nv_rs_alloc_reg_uncharge_extra(peak, pinned);
            return;
        }
        let mut dst = padded.sgl;
        (*dst).page_link = ((*dst).page_link & 3) | pad as usize;
        (*dst).offset = 0;
        (*dst).length = 4096;
        src = (*table).sgl;
        for _ in 0..entries {
            dst = b::sg_next(dst);
            (*dst).page_link = ((*dst).page_link & 3) | ((*src).page_link & !3);
            (*dst).offset = (*src).offset;
            (*dst).length = (*src).length;
            src = b::sg_next(src);
        }
        b::sg_free_table(table);
        table.write(padded);
        (*mapping).guard_page = pad;
        (*mapping).guard_charge = keep;
        (*mapping).guard_pinned = pinned;
        let _lock = (*mapping).private_gtt.then(AllocLock::lock);
        nv_rs_alloc_reg_uncharge_extra(peak - keep, pinned);
    }
}

// A bounced segment or an untrusted device must take the full verification
// path. Linux exposes bounce status on the mapped SG entry even when the
// SWIOTLB pool type is opaque to bindgen.
unsafe fn single_sync_check(mapping: *mut Mapping, allocation: *mut Allocation) -> Option<bool> {
    unsafe {
        if !linear_sg(mapping) { return None; }
        let dev = (*mapping).device;
        let pci = super::rmapi_device_state::pci_device((*mapping).gpu_id)?;
        if (&raw mut (*pci.0).dev) != dev || (*pci.0).untrusted() != 0 { return None; }
        #[cfg(CONFIG_DMA_NEED_SYNC)]
        if (*dev).flags[0] & (1 << b::struct_device_flags_DEV_FLAG_DMA_SKIP_SYNC) == 0 { return None; }
        #[cfg(CONFIG_SWIOTLB)]
        if (*(*mapping).sg_table.sgl).dma_flags & b::SG_DMA_SWIOTLB != 0 { return None; }
        #[cfg(any(CONFIG_ARCH_HAS_SYNC_DMA_FOR_DEVICE, CONFIG_ARCH_HAS_SYNC_DMA_FOR_CPU,
                  CONFIG_ARCH_HAS_SYNC_DMA_FOR_CPU_ALL))]
        if (*dev).flags[0] & (1 << b::struct_device_flags_DEV_FLAG_DMA_COHERENT) == 0 { return None; }
        Some(address_needs_sync(dev, encoded_at(mapping, 0).wrapping_sub(1), page_at(allocation, 0)))
    }
}

unsafe fn map_whole(mapping: *mut Mapping, allocation: *mut Allocation) {
    unsafe {
        let count = (*mapping).count;
        if count < 2 || count > u64::from(u32::MAX) {
            return;
        }
        for first_attempt in [true, false] {
            if map_sg_attempt(mapping, allocation, first_attempt) { break; }
        }
    }
}

// False requests one retry without the optional guard.
unsafe fn map_sg_attempt(mapping: *mut Mapping, allocation: *mut Allocation, first_attempt: bool) -> bool {
    unsafe {
        let count = (*mapping).count;
        let table = &raw mut (*mapping).sg_table;
        let pages = (&raw mut (*allocation).pages).cast::<*mut b::page>();
        if b::sg_alloc_table_from_pages_segment(
            table, pages, count as u32, 0, (count as usize) << b::PAGE_SHIFT, MAX_SEGMENT, b::GFP_KERNEL_ACCOUNT,
        ) != 0 {
            return true;
        }
        #[cfg(all(nv_rs_unified, CONFIG_IOMMU_API))]
        if first_attempt { try_guard(mapping, allocation); }
        let padded = !(*mapping).guard_page.is_null();
        let device = (*mapping).device;
        if b::dma_map_sgtable(device, table, (*mapping).direction, 0) != 0 {
            b::sg_free_table(table);
            free_guard(mapping);
            return !padded;
        }
        let mut lead = if padded { PAGE_SIZE } else { 0 };
        let mut sg = (*table).sgl;
        let mut index = 0;
        for _ in 0..(*table).nents {
            #[cfg(CONFIG_NEED_SG_DMA_LENGTH)]
            let length = (*sg).dma_length as usize;
            #[cfg(not(CONFIG_NEED_SG_DMA_LENGTH))]
            let length = (*sg).length as usize;
            let pages = (length / PAGE_SIZE) as u64;
            if length % PAGE_SIZE != 0 || length < lead
                || span_base((*sg).dma_address, 0, pages).is_err()
                || pages - (lead / PAGE_SIZE) as u64 > count - index {
                index = 0;
                break;
            }
            let mut offset = mem::take(&mut lead);
            if (*table).nents == 1 {
                let base = (*sg).dma_address.checked_add(offset as u64);
                if (length - offset) / PAGE_SIZE == count as usize {
                    if let Some(base) = base.filter(|base| span_base(*base, 0, count).is_ok()) {
                        entry(mapping, 0).write(base + 1);
                        index = count;
                    }
                }
                break;
            }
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
            free_guard(mapping);
            return !padded;
        }
        (*mapping).sg_mapped = true;
        if let Some(sync) = single_sync_check(mapping, allocation) {
            (*mapping).needs_sync = sync;
            return true;
        }
        for page in 0..count {
            if address_needs_sync(device, encoded_at(mapping, page).wrapping_sub(1), page_at(allocation, page)) {
                (*mapping).needs_sync = true;
                break;
            }
        }
        true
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
        if linear_sg(mapping) {
            let base = span_base(encoded_at(mapping, 0) - 1, start, count)?;
            for offset in 0..count {
                out.add(offset as usize).write(base + (offset << b::PAGE_SHIFT));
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Lookup { Page, Batch, Peek, Span }

pub(crate) fn single_segment(gpu: u32, token: u64, start: u64, count: u64) -> Result<u64, u32> {
    let mut base = 0;
    // SAFETY: Span mode writes exactly one word, only after all range checks.
    match unsafe { map_pages(gpu, token, start, count, &mut base, Lookup::Span) } {
        0 => Ok(base),
        NO_MEMORY => Err(NOT_SUPPORTED),
        rc => Err(rc),
    }
}

unsafe fn map_pages(
    gpu_id: u32, token: u64, start: u64, count: u64, out: *mut u64, lookup: Lookup,
) -> u32 {
    let result = (|| unsafe {
        if out.is_null() || count == 0 {
            return Err(INVALID_ARGUMENT);
        }
        let mut reference = DeviceRef(nv_rs_rmapi_gpu_device_get(gpu_id));
        let device = reference.0;
        if !device.is_null() {
            ensure_default_dma(gpu_id);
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
            if lookup == Lookup::Span { return Err(NOT_SUPPORTED); }
            for offset in 0..count {
                out.add(offset as usize)
                    .write(super::rmapi_external::address(external, start.wrapping_add(offset)));
            }
            return Ok(());
        }
        if device.is_null() {
            if lookup == Lookup::Span { return Err(NOT_SUPPORTED); }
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
        if lookup == Lookup::Peek {
            if mapping.is_null() { return Err(NOT_SUPPORTED); }
            if !(*mapping).coherent && !linear_sg(mapping) {
                for index in start..end {
                    if encoded_at(mapping, index) == 0 { return Err(NOT_SUPPORTED); }
                }
            }
        }
        if mapping.is_null() {
            if lookup == Lookup::Span && (*allocation).count < 2 { return Err(NOT_SUPPORTED); }
            mapping = mapping_new(&mut reference, gpu_id, (*allocation).count,
                if (*allocation).user_pinned && !(*allocation).writable {
                    b::dma_data_direction::DMA_TO_DEVICE
                } else {
                    BIDIRECTIONAL
                })?;
            // Preserve single-lookup versus batch-first scatter setup.
            if matches!(lookup, Lookup::Page | Lookup::Span) {
                map_whole(mapping, allocation);
            }
            if lookup == Lookup::Span && !(*mapping).sg_mapped {
                destroy(mapping, b::DMA_ATTR_SKIP_CPU_SYNC as usize);
                return Err(NOT_SUPPORTED);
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
        if lookup == Lookup::Span {
            if !(*mapping).coherent && !(*mapping).contiguous && !linear_sg(mapping) {
                return Err(NOT_SUPPORTED);
            }
            let base = entry(mapping, 0).read().checked_sub(1).ok_or(INVALID_ARGUMENT)?;
            out.write(span_base(base, start, count)?);
            return Ok(());
        }
        map_addresses(mapping, allocation, start, count, out)
    })();
    result.err().unwrap_or(0)
}

/// Check a coherent KMS mapping. Scanout requires a single DMA interval;
/// offscreen RM descriptors address each page separately.
/// The allocation owns the mapping, including on an unconfirmed RM free.
#[cfg(nv_rs_unified)]
pub(super) fn kms_span(gpu: u32, token: u64, count: u64, linear: bool) -> Result<u64, u32> {
    let mut base = 0;
    if linear || count == 1 {
        let mode = if count == 1 { Lookup::Page } else { Lookup::Span };
        // SAFETY: Page (count one) and Span each write exactly one address.
        let status = unsafe { map_pages(gpu, token, 0, count, &mut base, mode) };
        if status != 0 { return Err(status); }
    } else {
        let mut batch = [0u64; 32];
        let mut start = 0;
        while start < count {
            let n = (count - start).min(batch.len() as u64);
            // SAFETY: Batch writes exactly n addresses into this array.
            let status = unsafe { map_pages(gpu, token, start, n, batch.as_mut_ptr(), Lookup::Batch) };
            if status != 0 { return Err(status); }
            start += n;
        }
    }
    let bits = nv_rs_rmapi_gpu_dma_bits(gpu);
    let limit = 1u64.checked_shl(bits).unwrap_or(u64::MAX);
    let bytes = count.checked_mul(PAGE_SIZE as u64).ok_or(INVALID_ARGUMENT)?;
    if linear && (base >= limit || bytes > limit - base) { return Err(NOT_SUPPORTED); }
    // A missing device would have produced a CPU physical address in Page
    // mode. Require a live ledger mapping and verify every page of the span.
    unsafe {
        let device = DeviceRef(nv_rs_rmapi_gpu_device_get(gpu));
        if device.0.is_null() { return Err(NOT_SUPPORTED); }
        let lock = AllocLock::lock();
        let allocation = lock.find(token)?;
        if !(*allocation).kms_pages || (*allocation).count != count
            || (*allocation).atomic_pin_count == 0 || !nv_rs_rmapi_gpu_device_live(gpu, device.0)
        {
            return Err(INVALID_ARGUMENT);
        }
        let map = nv_rs_dma_reg_find(allocation.cast(), gpu, device.0.cast()).cast::<Mapping>();
        if map.is_null() || (*map).needs_sync { return Err(NOT_SUPPORTED); }
        for i in 0..count {
            let addr = encoded_at(map, i).checked_sub(1).ok_or(NOT_SUPPORTED)?;
            if (linear && addr != base + i * PAGE_SIZE as u64)
                || addr >= limit || PAGE_SIZE as u64 > limit - addr
                || address_needs_sync(device.0, addr, page_at(allocation, i))
            {
                return Err(NOT_SUPPORTED);
            }
        }
    }
    Ok(base)
}

// A private SG table cannot be found by device teardown until it enters the
// ledger. Serialize that interval with removal, independently of AllocLock.
// The order is always GTT_BUILD then AllocLock. Ordinary DMA never takes this lock.
#[cfg(nv_rs_unified)]
kernel::sync::global_lock! {
    unsafe(uninit) static GTT_BUILD: Mutex<()> = ();
}

#[cfg(nv_rs_unified)]
pub(super) fn init() {
    // SAFETY: node initialization runs exactly once before publishing devices.
    unsafe { GTT_BUILD.init() };
}

/// Try the single-SG path while only alloc_gtt knows the token. If it cannot
/// be used, the normal batch lookup can fall back to individual DMA mappings.
#[cfg(nv_rs_unified)]
fn map_private_gtt(gpu: u32, token: u64) {
    use crate::rmapi_node::memory_os::nv_rs_alloc_reg_retain_ptr;
    let mut reference = DeviceRef(nv_rs_rmapi_gpu_device_get(gpu));
    let device = reference.0;
    if device.is_null() { return; }
    ensure_default_dma(gpu);
    let _build = GTT_BUILD.lock();
    // SAFETY: the extra registry reference holds immutable GTT backing pages
    // across the unlocked map. mapping_new transfers the device reference to
    // the mapping, which is then either published under AllocLock or destroyed.
    unsafe {
        let allocation = {
            let lock = AllocLock::lock();
            let Ok(a) = lock.find(token) else { return };
            if !(*a).gtt || (*a).gtt_gpu != gpu || (*a).count < 2
                || !nv_rs_rmapi_gpu_device_live(gpu, device)
                || !nv_rs_dma_reg_find(a.cast(), gpu, device.cast()).is_null()
                || !nv_rs_alloc_reg_retain_ptr(a.cast()) {
                return;
            }
            a
        };
        if let Ok(mapping) = mapping_new(&mut reference, gpu, (*allocation).count, BIDIRECTIONAL) {
            (*mapping).private_gtt = true;
            map_whole(mapping, allocation);
            let published = if (*mapping).sg_mapped && !(*mapping).needs_sync {
                let _lock = AllocLock::lock();
                (*mapping).private_gtt = false;
                nv_rs_rmapi_gpu_device_live(gpu, device)
                    && nv_rs_dma_reg_insert(allocation.cast(), gpu, device.cast(), mapping.cast(), false) == 0
            } else {
                false
            };
            if !published {
                (*mapping).private_gtt = true;
                destroy(mapping, b::DMA_ATTR_SKIP_CPU_SYNC as usize);
            }
        }
        super::rmapi_pins::nv_rs_rmapi_alloc_put(allocation);
    }
}

/// Allocate DMA addresses before publishing a spill record. The caller owns the token.
pub(super) fn prepare_gtt(gpu: u32, token: u64, count: u64) -> Result<(), u32> {
    #[cfg(nv_rs_unified)]
    map_private_gtt(gpu, token);
    let mut batch = [0u64; 32];
    let mut start = 0;
    while start < count {
        let n = (count - start).min(batch.len() as u64);
        // SAFETY: at most batch.len() entries are produced.
        let status = unsafe { map_pages(gpu, token, start, n, batch.as_mut_ptr(), Lookup::Batch) };
        if status != 0 { return Err(status); }
        start += n;
    }
    if gtt_coherent(gpu, token) { Ok(()) } else { Err(NO_MEMORY) }
}

#[cfg(nv_rs_rmapi_edu)]
#[no_mangle]
pub extern "Rust" fn nv_rs_rmapi_gtt_coherent(gpu_id: u32, token: u64) -> bool {
    gtt_coherent(gpu_id, token)
}

pub(crate) fn gtt_coherent(gpu: u32, token: u64) -> bool {
    // SAFETY: the device reference outlives the ledger lock, which protects
    // both the allocation and the mapping. A bounce buffer cannot migrate.
    unsafe {
        let device = DeviceRef(nv_rs_rmapi_gpu_device_get(gpu));
        if device.0.is_null() { return false; }
        let lock = AllocLock::lock();
        let Ok(a) = lock.find(token) else { return false };
        if !(*a).gtt || (*a).gtt_gpu != gpu || !nv_rs_rmapi_gpu_device_live(gpu, device.0) {
            return false;
        }
        let map = nv_rs_dma_reg_find(a.cast(), gpu, device.0.cast()).cast::<Mapping>();
        !map.is_null() && !(*map).needs_sync
    }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_os_page_dma(gpu_id: u32, token: u64, page: u64, out: *mut u64) -> u32 {
    unsafe { map_pages(gpu_id, token, page, 1, out, Lookup::Page) }
}

/// Caller holds the RM node lock and pins the allocation identified by `token`.
pub(crate) unsafe fn page_dma_batch(
    gpu_id: u32, token: u64, start: u64, out: &mut [u64],
) -> Result<(), u32> {
    // SAFETY: the allocation stays pinned and out covers every requested entry.
    match unsafe { map_pages(gpu_id, token, start, out.len() as u64, out.as_mut_ptr(), Lookup::Batch) } {
        0 => Ok(()),
        status => Err(status),
    }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_os_page_dma_batch(
    gpu_id: u32, token: u64, start: u64, count: u64, out: *mut u64,
) -> u32 {
    unsafe { map_pages(gpu_id, token, start, count, out, Lookup::Batch) }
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
            let lead = if (*mapping).guard_page.is_null() { 0 } else { PAGE_SIZE as u64 };
            let Some(begin) = ctx.offset.checked_add(lead) else { return };
            let end = end.saturating_add(lead);
            let mut segment_start = 0u64;
            for _ in 0..(*mapping).sg_table.nents {
                #[cfg(CONFIG_NEED_SG_DMA_LENGTH)]
                let segment_len = (*sg).dma_length as u64;
                #[cfg(not(CONFIG_NEED_SG_DMA_LENGTH))]
                let segment_len = (*sg).length as u64;
                let segment_end = segment_start.saturating_add(segment_len);
                let start = begin.max(segment_start);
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
                    let encoded = encoded_at(mapping, mapped_page);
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

/// Retire device writes before the DMA API releases any part of the map.
/// The allocation lock excludes kernel reads, writes and atomic updates while
/// we remove the registry entry and synchronize all its device addresses.
/// A second copy from a bounce buffer at unmap could undo a kernel write.
unsafe fn copy_back_locked(mapping: *mut Mapping) -> usize {
    // SAFETY: pop transferred exclusive ownership of the still-live map.
    unsafe {
        if (*mapping).coherent || (*mapping).count == 0 {
            return 0;
        }
        #[cfg(any(CONFIG_ARCH_HAS_SYNC_DMA_FOR_DEVICE, CONFIG_ARCH_HAS_SYNC_DMA_FOR_CPU,
                  CONFIG_ARCH_HAS_SYNC_DMA_FOR_CPU_ALL))]
        let coherent = (*(*mapping).device).flags[0] & (1 << b::struct_device_flags_DEV_FLAG_DMA_COHERENT) != 0;
        #[cfg(not(any(CONFIG_ARCH_HAS_SYNC_DMA_FOR_DEVICE, CONFIG_ARCH_HAS_SYNC_DMA_FOR_CPU,
                      CONFIG_ARCH_HAS_SYNC_DMA_FOR_CPU_ALL)))]
        let coherent = true;
        if coherent && !(*mapping).needs_sync {
            return 0;
        }
        sync_mapping(mapping, &SyncContext {
            gpu_id: 0, offset: 0,
            length: (*mapping).count.saturating_mul(PAGE_SIZE as u64),
            for_device: false,
        });
        b::DMA_ATTR_SKIP_CPU_SYNC as usize
    }
}

fn unmap_all(mut pop: impl FnMut() -> *mut Mapping) {
    loop {
        let _lock = AllocLock::lock();
        let mapping = pop();
        if mapping.is_null() {
            return;
        }
        // The native registry pins the pages through this lock, including
        // through the final unmap, so teardown cannot race page release.
        unsafe {
            let attrs = copy_back_locked(mapping);
            destroy(mapping, attrs);
        }
    }
}

#[no_mangle]
pub(super) extern "C" fn nv_rs_rmapi_alloc_unmap_dma(allocation: *mut c_void) {
    unmap_all(|| unsafe { nv_rs_dma_reg_pop_for_alloc(allocation).cast() });
}

pub(super) fn unmap_device(device: *mut b::device) {
    if !device.is_null() {
        #[cfg(nv_rs_unified)]
        let _build = GTT_BUILD.lock();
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
    unsafe { map_pages(gpu, token, start, count, out, Lookup::Peek) }
}
