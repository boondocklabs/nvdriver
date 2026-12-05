// SPDX-License-Identifier: MIT

//! ARM64 page protection values corresponding to Linux's pgtable macros.

use core::{
    ptr,
    sync::atomic::{AtomicI32, Ordering},
};
use kernel::bindings as b;

const ATTR_SHIFT: u32 = 2;
const ATTR_MASK: u64 = 7 << ATTR_SHIFT;
const NO_EXEC: u64 = (1 << 53) | (1 << 54);

fn normal(attribute: u32) -> b::pgprot_t {
    const TYPE_PAGE: u64 = 3;
    const AF: u64 = 1 << 10;
    const NG: u64 = 1 << 11;
    const SHARED: u64 = 3 << 8;
    const DBM: u64 = 1 << 51;
    // PAGE_KERNEL follows the live non-global and LPA2 settings.
    let global = if unsafe { ptr::read_volatile(&raw const b::arm64_use_ng_mappings) } {
        NG
    } else {
        0
    };
    #[cfg(CONFIG_ARM64_LPA2)]
    let sharing = {
        const TCR_DS: u64 = 1 << 59;
        let tcr: u64;
        unsafe {
            core::arch::asm!(
                "mrs {}, tcr_el1", out(reg) tcr, options(nomem, nostack, preserves_flags)
            )
        };
        if tcr & TCR_DS == 0 { SHARED } else { 0 }
    };
    #[cfg(not(CONFIG_ARM64_LPA2))]
    let sharing = SHARED;
    b::pgprot_t {
        pgprot: TYPE_PAGE
            | AF
            | global
            | sharing
            | DBM
            | NO_EXEC
            | (u64::from(attribute) << ATTR_SHIFT),
    }
}

pub(super) fn kernel_page() -> b::pgprot_t {
    const DIRTY: u64 = 1 << 55;
    let mut prot = normal(b::MT_NORMAL);
    prot.pgprot |= DIRTY;
    prot
}

pub(super) fn with_memory_type(prot: b::pgprot_t, attribute: u32) -> b::pgprot_t {
    b::pgprot_t {
        pgprot: (prot.pgprot & !ATTR_MASK) | (u64::from(attribute) << ATTR_SHIFT) | NO_EXEC,
    }
}

#[allow(dead_code)]
pub(super) unsafe fn ioremap_wc(physical: u64, size: usize) -> *mut core::ffi::c_void {
    unsafe { b::__ioremap_prot(physical, size, normal(b::MT_NORMAL_NC)) }
}

#[allow(dead_code)]
pub(super) fn for_io_remap(mut prot: b::pgprot_t) -> b::pgprot_t {
    // ARM64 pgprot_decrypted() shares the mapping with the non-secure host in a Realm.
    let enabled = unsafe { AtomicI32::from_ptr(&raw mut b::rsi_present.key.enabled.counter) };
    if enabled.load(Ordering::Relaxed) != 0 {
        prot.pgprot |= unsafe { ptr::read_volatile(&raw const b::prot_ns_shared) } as u64;
    }
    prot
}
