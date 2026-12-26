// SPDX-License-Identifier: MIT

//! RMAPI userspace and kernel mappings of GPU register and video apertures.

use core::{ffi::c_void, mem, ptr, slice};
use kernel::bindings as b;

use super::{
    gpu_node, nv_rs_rmapi_gpu_operations, nv_rs_runtime_engines,
    rmapi_device_state::pci_device, FileContext, FileRef, GpuNode, MAX_GPUS,
};

const INVALID_STATE: u32 = 0x40;
const INVALID_ARGUMENT: u32 = 0x1f;
const NO_MEMORY: u32 = 0x51;
const NOT_SUPPORTED: u32 = 0x56;
const OBJECT_NOT_FOUND: u32 = 0x57;
const STATE_IN_USE: u32 = 0x63;
const PAGE_MASK: u64 = (1 << b::PAGE_SHIFT) - 1;

#[cfg(nv_rs_unified)]
pub(crate) type Extent = crate::nv_rs_core::rmapi::memory::Extent;
#[cfg(not(nv_rs_unified))]
#[repr(C)]
struct Extent {
    base: u64,
    last: u64,
}

#[repr(C)]
pub(super) struct Segment {
    pub(super) io_phys: u64,
    pub(super) io_bytes: u64,
    end: u64,
}

#[repr(C)]
pub(super) struct ScatterHeader {
    pub(super) count: u32,
    pub(super) pad: u32,
}

unsafe extern "C" {
    static mut nv_rs_rmapi_alloc_lock: b::mutex;
    fn nv_rs_gpu_slot_validate_bar0(
        minor: u32,
        generation: u32,
        offset: u64,
        length: u64,
        phys: *mut u64,
    ) -> bool;
    fn nv_rs_gpu_slot_validate_bar1(
        minor: u32,
        generation: u32,
        aligned_offset: u64,
        aligned_length: u64,
        raw_offset: u64,
        phys: *mut u64,
        user_address: *mut u64,
    ) -> bool;
    fn nv_rs_file_map_insert_io(owner: u64, phys: u64, length: u64, protection: u32, cache: u32) -> i32;
    fn nv_rs_file_map_insert_io_scatter(
        owner: u64,
        scatter: *mut c_void,
        length: u64,
        protection: u32,
        cache: u32,
    ) -> i32;
}

#[derive(Clone, Copy)]
enum Bar {
    Registers,
    Video,
}

struct MappingFile {
    _reference: FileRef,
    context: *mut FileContext,
    node: *mut GpuNode,
}

impl MappingFile {
    // The RMAPI lock protects slot publication and stays held for this mapping.
    unsafe fn open(gpu_id: u32, descriptor: i32) -> Result<Self, u32> {
        unsafe {
            let reference = FileRef(b::fget(descriptor as u32));
            let file = reference.0;
            if file.is_null() || (*file).f_op != &raw const nv_rs_rmapi_gpu_operations {
                return Err(INVALID_ARGUMENT);
            }
            let context = (*file).private_data.cast::<FileContext>();
            if context.is_null() {
                return Err(INVALID_ARGUMENT);
            }
            if (*context).owner == 0 {
                return Err(INVALID_STATE);
            }
            if (*context).owner != context.addr() as u64 {
                return Err(INVALID_ARGUMENT);
            }
            let gpu = (*context).gpu as usize;
            if gpu >= MAX_GPUS {
                return Err(INVALID_ARGUMENT);
            }
            let node = gpu_node(gpu);
            if !(*node).live || (*node).gpu_id != gpu_id {
                return Err(INVALID_ARGUMENT);
            }
            #[cfg(all(nv_rs_unified, not(nv_rs_rmapi_edu)))]
            if super::rmapi_bar1_dynamic::occupied(file) {
                return Err(STATE_IN_USE);
            }
            Ok(Self { _reference: reference, context, node })
        }
    }

    fn owner(&self) -> u64 {
        unsafe { (*self.context).owner }
    }

    fn validate(&self, bar: Bar, offset: u64, length: u64, raw: u64) -> Result<(u64, u64), u32> {
        let mut phys = 0;
        let mut user = 0;
        let valid = unsafe {
            let minor = (*self.context).gpu as u32;
            let generation = (*self.context).generation;
            match bar {
                Bar::Registers => {
                    nv_rs_gpu_slot_validate_bar0(minor, generation, offset, length, &mut phys)
                }
                Bar::Video => nv_rs_gpu_slot_validate_bar1(
                    minor, generation, offset, length, raw, &mut phys, &mut user,
                ),
            }
        };
        if !valid {
            return Err(INVALID_ARGUMENT);
        }
        Ok((phys, user))
    }
}

fn commit_mapping(write: impl FnOnce() -> i32) -> Result<(), u32> {
    unsafe { b::mutex_lock(&raw mut nv_rs_rmapi_alloc_lock) };
    let result = write();
    unsafe { b::mutex_unlock(&raw mut nv_rs_rmapi_alloc_lock) };
    match result {
        0 => Ok(()),
        1 => Err(STATE_IN_USE),
        _ => Err(NO_MEMORY),
    }
}

fn status(result: Result<(), u32>) -> u32 {
    result.err().unwrap_or(0)
}

unsafe fn map_uncached(
    gpu_id: u32,
    bar: Bar,
    offset: u64,
    length: u64,
    write_only: bool,
    descriptor: i32,
    address: *mut u64,
) -> u32 {
    status((|| unsafe {
        if address.is_null() || length == 0 || (offset | length) & PAGE_MASK != 0 {
            return Err(INVALID_ARGUMENT);
        }
        let file = MappingFile::open(gpu_id, descriptor)?;
        let (phys, _) = file.validate(bar, offset, length, offset)?;
        let protection = if write_only { 2 } else { 1 };
        commit_mapping(|| nv_rs_file_map_insert_io(file.owner(), phys, length, protection, 6))?;
        address.write(phys);
        Ok(())
    })())
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_os_map_register(
    gpu_id: u32,
    offset: u64,
    length: u64,
    write_only: bool,
    descriptor: i32,
    address: *mut u64,
) -> u32 {
    unsafe { map_uncached(gpu_id, Bar::Registers, offset, length, write_only, descriptor, address) }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_os_map_doorbell(
    gpu_id: u32,
    offset: u64,
    length: u64,
    descriptor: i32,
    address: *mut u64,
) -> u32 {
    unsafe { map_uncached(gpu_id, Bar::Video, offset, length, true, descriptor, address) }
}

fn page_window(offset: u64, length: u64) -> Result<(u64, u64), u32> {
    let length = (offset & PAGE_MASK)
        .checked_add(length)
        .and_then(|end| end.checked_add(PAGE_MASK))
        .ok_or(INVALID_ARGUMENT)?
        & !PAGE_MASK;
    if length == 0 {
        return Err(INVALID_ARGUMENT);
    }
    Ok((offset & !PAGE_MASK, length))
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_os_map_video(
    gpu_id: u32,
    offset: u64,
    length: u64,
    descriptor: i32,
    address: *mut u64,
    owner: *mut u64,
) -> u32 {
    status((|| unsafe {
        if address.is_null() || owner.is_null() || length == 0 {
            return Err(INVALID_ARGUMENT);
        }
        let (aligned_offset, aligned_length) = page_window(offset, length)?;
        let file = MappingFile::open(gpu_id, descriptor)?;
        // Pascal's runtime can take over BAR1 and invalidate the identity window.
        if (*file.node).pascal_userd_gpu && nv_rs_runtime_engines() {
            return Err(NOT_SUPPORTED);
        }
        let (phys, user_address) = file.validate(Bar::Video, aligned_offset, aligned_length, offset)?;
        commit_mapping(|| nv_rs_file_map_insert_io(file.owner(), phys, aligned_length, 3, 2))?;
        address.write(user_address);
        owner.write(file.owner());
        Ok(())
    })())
}

/// The allocation contains a complete, immutable header and segment array.
/// Both the file-backed mapping and the dynamic registry own this same layout.
pub(super) unsafe fn scatter_physical(header: *mut ScatterHeader, offset: u64) -> Option<u64> {
    // SAFETY: the caller keeps the header and its contiguous segments alive.
    let segments = unsafe { slice::from_raw_parts(header.add(1).cast::<Segment>(), (*header).count as usize) };
    let segment = segments.get(segments.partition_point(|segment| segment.end <= offset))?;
    let start = segment.end.checked_sub(segment.io_bytes)?;
    segment.io_phys.checked_add(offset.checked_sub(start)?)
}

pub(super) struct Scatter(*mut ScatterHeader);

impl Scatter {
    fn new(count: usize) -> Result<Self, u32> {
        let bytes = mem::size_of::<ScatterHeader>() + count * mem::size_of::<Segment>();
        let raw: *mut ScatterHeader = unsafe {
            b::__kvmalloc_node_noprof(
                bytes, ptr::null_mut(), mem::align_of::<Segment>(), b::GFP_KERNEL_ACCOUNT, b::NUMA_NO_NODE,
            )
        }.cast();
        if raw.is_null() {
            return Err(NO_MEMORY);
        }
        unsafe { raw.write(ScatterHeader { count: count as u32, pad: 0 }) };
        Ok(Self(raw))
    }

    pub(super) fn segments(&self) -> &[Segment] {
        unsafe { slice::from_raw_parts(self.0.add(1).cast::<Segment>(), (*self.0).count as usize) }
    }

    pub(super) fn physical_at(&self, offset: u64) -> Option<u64> {
        // SAFETY: Scatter owns the initialized segment array.
        unsafe { scatter_physical(self.0, offset) }
    }

    fn write(&mut self, index: usize, segment: Segment) {
        unsafe { self.0.add(1).cast::<Segment>().add(index).write(segment) };
    }
}

impl Drop for Scatter {
    fn drop(&mut self) {
        unsafe { b::kvfree(self.0.cast()) };
    }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_os_map_video_scatter(
    gpu_id: u32,
    bar1_base: u64,
    extents: *const Extent,
    count: usize,
    descriptor: i32,
    address: *mut u64,
    owner: *mut u64,
) -> u32 {
    status((|| unsafe {
        if address.is_null() || owner.is_null() || extents.is_null() || !(1..=65536).contains(&count) {
            return Err(INVALID_ARGUMENT);
        }
        let file = MappingFile::open(gpu_id, descriptor)?;
        let (scatter, total, first_address) = build_bar1_scatter(&file, bar1_base, slice::from_raw_parts(extents, count))?;
        commit_mapping(|| nv_rs_file_map_insert_io_scatter(file.owner(), scatter.0.cast(), total, 3, 2))?;
        // The mapping ledger releases the segment array at file close.
        mem::forget(scatter);
        address.write(first_address);
        owner.write(file.owner());
        Ok(())
    })())
}

fn build_bar1_scatter(file: &MappingFile, bar1_base: u64, extents: &[Extent]) -> Result<(Scatter, u64, u64), u32> {
    let count = extents.len();
    let mut scatter = Scatter::new(count)?;
    let mut total = 0u64;
    let mut first_address = 0;
    for (index, extent) in extents.iter().enumerate() {
        let length = extent.last.checked_sub(extent.base)
            .and_then(|distance| distance.checked_add(1))
            .ok_or(INVALID_ARGUMENT)?;
        let offset = bar1_base.checked_add(extent.base).ok_or(INVALID_ARGUMENT)?;
        let end = offset.checked_add(length).ok_or(INVALID_ARGUMENT)?;
        // Adjacent segments meet at page boundaries for remap_pfn_range.
        if (index > 0 && offset & PAGE_MASK != 0)
            || (index + 1 < count && end & PAGE_MASK != 0)
        {
            return Err(NOT_SUPPORTED);
        }
        let (aligned_offset, aligned_length) = page_window(offset, length)?;
        total = total.checked_add(aligned_length).ok_or(INVALID_ARGUMENT)?;
        let (phys, user) = file.validate(Bar::Video, aligned_offset, aligned_length, offset)?;
        scatter.write(index, Segment { io_phys: phys, io_bytes: aligned_length, end: total });
        if index == 0 {
            first_address = user;
        }
    }
    Ok((scatter, total, first_address))
}

#[cfg(all(nv_rs_unified, not(nv_rs_rmapi_edu)))]
pub(crate) fn map_dynamic_video(
    gpu_id: u32, extents: &[Extent], read_only: bool, cookie: u64, descriptor: i32,
) -> Result<u64, u32> {
    use super::{rmapi_system_view::AllocLock, rmapi_userd::UserdLock};

    if cookie == 0 || !(1..=65536).contains(&extents.len()) {
        return Err(INVALID_ARGUMENT);
    }
    let file = unsafe { MappingFile::open(gpu_id, descriptor) }?;
    let userd = UserdLock::lock();
    if unsafe { (*file.context).userd_file } {
        return Err(STATE_IN_USE);
    }
    {
        let _alloc = AllocLock::lock();
        // SAFETY: the allocation lock protects the mapping ledger.
        if unsafe { crate::rmapi_node::memory_os::file_mapping(file.owner()) }.is_some() {
            return Err(STATE_IN_USE);
        }
    }
    drop(userd);
    let (scatter, total, address) = build_bar1_scatter(&file, 0, extents)?;
    unsafe { super::rmapi_bar1_dynamic::register(file.context, gpu_id, cookie, total, read_only, scatter) }?;
    Ok(address)
}


fn kernel_phys(device: *mut b::pci_dev, bar: Bar, offset: u64, length: u64) -> Result<u64, u32> {
    let index = match bar {
        Bar::Registers => 0,
        Bar::Video => 1,
    };
    let resource = unsafe { &(*device).resource[index] };
    let base = resource.start;
    let phys = base.checked_add(offset).ok_or(INVALID_ARGUMENT)?;
    let end = phys.checked_add(length - 1).ok_or(INVALID_ARGUMENT)?;
    if base == 0 || end > resource.end {
        return Err(INVALID_ARGUMENT);
    }
    Ok(phys)
}

unsafe fn map_kernel(gpu_id: u32, bar: Bar, offset: u64, length: u64, out: *mut u64) -> u32 {
    status((|| unsafe {
        if out.is_null() || length == 0 {
            return Err(INVALID_ARGUMENT);
        }
        let length_native = usize::try_from(length).map_err(|_| INVALID_ARGUMENT)?;
        let device = pci_device(gpu_id).ok_or(OBJECT_NOT_FOUND)?;
        let phys = kernel_phys(device.0, bar, offset, length)?;
        let address = match bar {
            Bar::Registers => b::ioremap(phys, length_native),
            #[cfg(target_arch = "aarch64")]
            Bar::Video => b::pci_iomap_wc_range(device.0, 1, offset as _, length_native as _),
            #[cfg(not(target_arch = "aarch64"))]
            Bar::Video => b::ioremap_wc(phys, length_native as _),
        };
        if address.is_null() {
            return Err(NO_MEMORY);
        }
        out.write(address.expose_provenance() as u64);
        Ok(())
    })())
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_os_kernel_map_register(
    gpu_id: u32,
    offset: u64,
    length: u64,
    address: *mut u64,
) -> u32 {
    unsafe { map_kernel(gpu_id, Bar::Registers, offset, length, address) }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_os_kernel_map_video(
    gpu_id: u32,
    offset: u64,
    length: u64,
    address: *mut u64,
) -> u32 {
    unsafe { map_kernel(gpu_id, Bar::Video, offset, length, address) }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_os_kernel_video_phys(
    gpu_id: u32,
    offset: u64,
    length: u64,
    out: *mut u64,
) -> u32 {
    status((|| unsafe {
        if out.is_null() || length == 0 {
            return Err(INVALID_ARGUMENT);
        }
        let device = pci_device(gpu_id).ok_or(OBJECT_NOT_FOUND)?;
        out.write(kernel_phys(device.0, Bar::Video, offset, length)?);
        Ok(())
    })())
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_os_kernel_unmap_video(address: u64) {
    unsafe { nv_rs_rmapi_os_kernel_unmap_io(address) };
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_os_kernel_unmap_io(address: u64) {
    if address != 0 {
        unsafe { b::iounmap(ptr::with_exposed_provenance_mut(address as usize)) };
    }
}
