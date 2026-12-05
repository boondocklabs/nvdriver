// SPDX-License-Identifier: MIT

//! Native Linux page and folio reference helpers.

use core::{mem::size_of, ptr, sync::atomic::AtomicI32};
use kernel::bindings;

pub(crate) unsafe fn compound_head(page: *mut bindings::page) -> *mut bindings::page {
    // Low bit distinguishes tails. Linux uses a mask for HugeTLB vmemmap
    // optimization on power-of-two page layouts, otherwise a tagged pointer.
    let info = unsafe {
        ptr::read_volatile(&raw const (*page).__bindgen_anon_1.__bindgen_anon_3.compound_info)
    };
    if info & 1 == 0 {
        return page;
    }
    if cfg!(CONFIG_HUGETLB_PAGE_OPTIMIZE_VMEMMAP) && size_of::<bindings::page>().is_power_of_two() {
        return ptr::with_exposed_provenance_mut(page.addr() & info);
    }
    ptr::with_exposed_provenance_mut(info & !1)
}

pub(crate) unsafe fn folio_refcount<'a>(head: *mut bindings::page) -> Option<&'a AtomicI32> {
    let kind = unsafe { ptr::read_volatile(&raw const (*head).__bindgen_anon_2.page_type) } >> 24;
    // As with get_page/put_page, slab and large kmalloc pages do not use
    // ordinary folio references. Driver allocations use the buddy allocator.
    if kind == bindings::pagetype_PGTY_slab || kind == bindings::pagetype_PGTY_large_kmalloc {
        return None;
    }
    // SAFETY: The caller holds a live reference. Linux updates this field
    // with the architecture's atomic_t operations.
    Some(unsafe { AtomicI32::from_ptr(&raw mut (*head)._refcount.counter) })
}
