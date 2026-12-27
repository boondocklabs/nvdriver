// SPDX-License-Identifier: MIT

//! GPUDirect BAR1 page-table metadata owned by the Rust kernel module.

use core::alloc::Layout;
use core::ffi::{c_int, c_void};
use kernel::alloc::allocator::Kmalloc;
use kernel::alloc::flags::{__GFP_ZERO, GFP_KERNEL};
use kernel::alloc::{Allocator, KBox, NumaNode};
use kernel::bindings;

const P2P_PAGE_SIZE: u64 = 0x1_0000;

#[repr(C)]
struct P2PPage {
    physical_address: u64,
    registers_volatile: u32,
}

#[repr(C)]
struct P2PPageTable {
    version: u32,
    page_size: u32,
    entries: u32,
    pages: *mut *mut P2PPage,
}

/// Allocate a BAR1 page table with one metadata page per 64 KiB region.
///
/// # Safety
/// `pdev` must be a live PCI device, and `out` must be a writable pointer. A
/// successful table must be released exactly once with `nv_rs_p2p_put_pages`.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_p2p_get_pages(
    pdev: *mut bindings::pci_dev,
    bar1_offset: u64,
    length: u64,
    out: *mut *mut c_void,
) -> c_int {
    if pdev.is_null() || out.is_null() || length == 0 {
        return -(bindings::EINVAL as c_int);
    }
    // A raw BAR offset has no RM object to keep its backing resident.
    #[cfg(all(nv_rs_unified, not(nv_rs_rmapi_edu), not(nv_rs_dmabuf_guest)))]
    if crate::rmapi_ioctl_native::rmapi_pages::eviction_enabled() {
        return -(bindings::EOPNOTSUPP as c_int);
    }
    if (bar1_offset | length) & (P2P_PAGE_SIZE - 1) != 0 {
        return -(bindings::EINVAL as c_int);
    }

    // SAFETY: The caller holds a live PCI device for the duration of this call.
    let bar1 = unsafe { &(*pdev).resource[crate::pci_adapter_native::GpuBar::Video.resource_index(pdev)] };
    let bar1_start = bar1.start as u64;
    let bar1_len = if bar1.end == 0 {
        0
    } else {
        (bar1.end as u64).wrapping_sub(bar1_start).wrapping_add(1)
    };
    if bar1_start == 0 || bar1_offset >= bar1_len || length > bar1_len - bar1_offset {
        return -(bindings::ERANGE as c_int);
    }
    let count = length / P2P_PAGE_SIZE;
    if count == 0 || count > (1 << 20) {
        return -(bindings::EINVAL as c_int);
    }
    let mut table = match KBox::new(
        P2PPageTable {
            version: 0x1_0000,
            page_size: P2P_PAGE_SIZE as u32,
            entries: count as u32,
            pages: core::ptr::null_mut(),
        },
        GFP_KERNEL,
    ) {
        Ok(table) => table,
        Err(_) => return -(bindings::ENOMEM as c_int),
    };

    let layout = match Layout::array::<*mut P2PPage>(count as usize) {
        Ok(layout) => layout,
        Err(_) => return -(bindings::ENOMEM as c_int),
    };
    let array = match Kmalloc::alloc(layout, GFP_KERNEL | __GFP_ZERO, NumaNode::NO_NODE) {
        Ok(array) => array.as_ptr().cast::<u8>().cast::<*mut P2PPage>(),
        Err(_) => return -(bindings::ENOMEM as c_int),
    };
    table.pages = array;

    for i in 0..count as usize {
        let page = P2PPage {
            physical_address: bar1_start
                .wrapping_add(bar1_offset)
                .wrapping_add((i as u64) * P2P_PAGE_SIZE),
            registers_volatile: 0,
        };
        match KBox::new(page, GFP_KERNEL) {
            Ok(page) => {
                // SAFETY: The array is allocated for `count` pointers.
                unsafe { *array.add(i) = KBox::into_raw(page) };
            }
            Err(_) => {
                for j in 0..i {
                    // SAFETY: Every earlier entry came from KBox::into_raw.
                    unsafe { drop(KBox::from_raw(*array.add(j))) };
                }
                // SAFETY: Kmalloc allocations are compatible with kfree.
                unsafe { bindings::kfree(array.cast()) };
                return -(bindings::ENOMEM as c_int);
            }
        }
    }

    // SAFETY: The caller supplies a writable output pointer and takes ownership.
    unsafe { *out = KBox::into_raw(table).cast() };
    0
}

/// Release a page table and all of its owned page metadata.
///
/// # Safety
/// `table` must be null or a live table returned by `nv_rs_p2p_get_pages`.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_p2p_free_page_table(table: *mut c_void) -> c_int {
    if table.is_null() {
        return -(bindings::EINVAL as c_int);
    }
    // SAFETY: A successful get call transferred this KBox allocation.
    let table = unsafe { KBox::from_raw(table.cast::<P2PPageTable>()) };
    if !table.pages.is_null() {
        for i in 0..table.entries as usize {
            // SAFETY: Every entry in a successful table was initialized.
            unsafe { drop(KBox::from_raw(*table.pages.add(i))) };
        }
        // SAFETY: Kmalloc allocations are compatible with kfree.
        unsafe { bindings::kfree(table.pages.cast()) };
    }
    0
}

/// Release a table through the GPUDirect P2P ABI.
///
/// # Safety
/// `table` must be null or a live table returned by `nv_rs_p2p_get_pages`.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_p2p_put_pages(table: *mut c_void) -> c_int {
    unsafe { nv_rs_p2p_free_page_table(table) }
}

macro_rules! export_p2p_symbol {
    ($name:ident) => {
        core::arch::global_asm!(concat!(
            ".pushsection .export_symbol,\"a\"\n",
            ".balign 8\n",
            "__export_symbol_",
            stringify!($name),
            ":\n",
            ".asciz \"\"\n",
            ".ascii \"\\0\"\n",
            ".balign 8\n",
            ".quad ",
            stringify!($name),
            "\n",
            ".popsection\n",
        ));
    };
}

export_p2p_symbol!(nv_rs_p2p_get_pages);
export_p2p_symbol!(nv_rs_p2p_put_pages);
export_p2p_symbol!(nv_rs_p2p_free_page_table);
