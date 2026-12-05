// SPDX-License-Identifier: MIT

//! Linear map and page descriptor geometry on SPARSEMEM_VMEMMAP kernels.

use core::{ffi::c_void, mem::size_of, ptr};
use kernel::bindings;

const PAGE_SHIFT: u32 = bindings::PAGE_SHIFT;

#[cfg(target_arch = "x86_64")]
pub(super) fn direct_map_base() -> usize {
    unsafe { ptr::read_volatile(&raw const bindings::page_offset_base) }
}

#[cfg(target_arch = "x86_64")]
pub(super) fn vmemmap_base() -> usize {
    unsafe { ptr::read_volatile(&raw const bindings::vmemmap_base) }
}

#[cfg(target_arch = "aarch64")]
const ARM64_VA_BITS: u32 = bindings::CONFIG_ARM64_VA_BITS;

#[cfg(target_arch = "aarch64")]
pub(super) fn direct_map_base() -> usize {
    0usize.wrapping_sub(1usize << ARM64_VA_BITS)
}

#[cfg(target_arch = "x86_64")]
pub(super) fn direct_map_phys_base() -> usize {
    0
}

#[cfg(target_arch = "aarch64")]
pub(super) fn direct_map_phys_base() -> usize {
    unsafe { ptr::read_volatile(&raw const bindings::memstart_addr) as usize }
}

#[cfg(target_arch = "aarch64")]
pub(super) fn vmemmap_base() -> usize {
    // See arch/arm64/include/asm/memory.h. A 52-bit kernel reserves the
    // vmemmap needed by the whole linear range, including the 48-bit fallback
    // window (47 bits for 16 KiB pages).
    let va_bits_min = ARM64_VA_BITS.min(if PAGE_SHIFT == 14 { 47 } else { 48 });
    let page_end = 0usize.wrapping_sub(1usize << va_bits_min.wrapping_sub(1));
    let span = page_end.wrapping_sub(direct_map_base()) >> PAGE_SHIFT;
    const VMEMMAP_END: usize = 0usize.wrapping_sub(1 << 30);
    VMEMMAP_END.wrapping_sub(span.wrapping_mul(size_of::<bindings::page>()))
}

fn page_offset(page: *mut bindings::page) -> usize {
    let index = page.addr().wrapping_sub(vmemmap_base()) / size_of::<bindings::page>();
    index << PAGE_SHIFT
}

pub(super) fn physical(page: *mut bindings::page) -> usize {
    direct_map_phys_base().wrapping_add(page_offset(page))
}

pub(super) fn direct_address(page: *mut bindings::page) -> *mut c_void {
    ptr::with_exposed_provenance_mut(direct_map_base().wrapping_add(page_offset(page)))
}
