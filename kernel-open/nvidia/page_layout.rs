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

/// Inverse of physical() for a populated SPARSEMEM_VMEMMAP descriptor.
/// The caller must own the PFN before dereferencing the resulting pointer.
pub(crate) fn descriptor(frame: usize) -> Option<*mut bindings::page> {
    let index = frame.checked_sub(direct_map_phys_base() >> PAGE_SHIFT)?;
    let offset = index.checked_mul(size_of::<bindings::page>())?;
    Some(ptr::with_exposed_provenance_mut(
        vmemmap_base().wrapping_add(offset),
    ))
}

pub(crate) fn physical(page: *mut bindings::page) -> usize {
    direct_map_phys_base().wrapping_add(page_offset(page))
}

pub(crate) fn direct_address(page: *mut bindings::page) -> *mut c_void {
    let address = direct_map_base().wrapping_add(page_offset(page));
    #[cfg(all(
        target_arch = "aarch64",
        any(CONFIG_KASAN_SW_TAGS, CONFIG_KASAN_HW_TAGS)
    ))]
    let address = restore_tag(address, page);
    ptr::with_exposed_provenance_mut(address)
}

#[cfg(all(
    target_arch = "aarch64",
    any(CONFIG_KASAN_SW_TAGS, CONFIG_KASAN_HW_TAGS)
))]
fn restore_tag(address: usize, page: *mut bindings::page) -> usize {
    // Match ARM64 page_to_virt and page_kasan_tag. The page must be live.
    const TAG_SHIFT: u32 = 56;
    const KERNEL_TAG: u8 = 0xff;
    const PAGE_TAG_SHIFT: u32 = usize::BITS
        - bindings::SECTIONS_WIDTH
        - bindings::NODES_WIDTH
        - bindings::ZONES_WIDTH
        - bindings::LAST_CPUPID_WIDTH
        - bindings::KASAN_TAG_WIDTH;
    #[cfg(any(CONFIG_ARCH_DEFER_KASAN, CONFIG_KASAN_HW_TAGS))]
    let enabled = unsafe {
        use core::sync::atomic::{AtomicI32, Ordering};
        AtomicI32::from_ptr(&raw mut bindings::kasan_flag_enabled.key.enabled.counter)
            .load(Ordering::Relaxed)
            != 0
    };
    #[cfg(not(any(CONFIG_ARCH_DEFER_KASAN, CONFIG_KASAN_HW_TAGS)))]
    let enabled = true;
    let tag = if enabled {
        let flags = unsafe { ptr::read_volatile(&raw const (*page).flags.f) };
        ((flags >> PAGE_TAG_SHIFT) & bindings::KASAN_TAG_MASK as usize) as u8 ^ KERNEL_TAG
    } else {
        KERNEL_TAG
    };
    (address & ((1usize << TAG_SHIFT) - 1)) | (usize::from(tag) << TAG_SHIFT)
}

/// Inverse of the linear map for a live, direct-mapped kernel address.
pub(super) fn page_for_direct(address: *const c_void) -> *mut bindings::page {
    #[cfg(target_arch = "aarch64")]
    let address = address.addr() | (0xffusize << 56); // Strip the KASAN top-byte tag.
    #[cfg(target_arch = "x86_64")]
    let address = address.addr();
    let offset = (address.wrapping_sub(direct_map_base()) >> PAGE_SHIFT)
        .wrapping_mul(size_of::<bindings::page>());
    ptr::with_exposed_provenance_mut(vmemmap_base().wrapping_add(offset))
}
