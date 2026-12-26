// SPDX-License-Identifier: MIT
//! System page aliases must follow the effective direct-map cache policy.
use kernel::bindings as b;

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub(crate) enum PageCache {
    Cached = 0,
    Uncached = 1,
    WriteCombined = 2,
}

impl PageCache {
    pub(crate) fn for_allocation(request: u32, wc_supported: bool) -> Self {
        match request {
            0 => Self::Cached,
            2 if wc_supported => Self::WriteCombined,
            _ => Self::Uncached,
        }
    }

    pub(crate) fn apply(self, prot: b::pgprot_t) -> b::pgprot_t {
        with_cache_mode(prot, self as u32)
    }
}

#[cfg(target_arch = "x86_64")]
pub(super) fn with_cache_mode(prot: b::pgprot_t, cache: u32) -> b::pgprot_t {
    match cache {
        2 => unsafe { b::pgprot_writecombine(prot) },
        1 => b::pgprot_t {
            pgprot: prot.pgprot
                | unsafe { b::cachemode2protval(b::page_cache_mode__PAGE_CACHE_MODE_UC_MINUS) },
        },
        _ => prot,
    }
}

#[cfg(target_arch = "aarch64")]
pub(super) fn with_cache_mode(prot: b::pgprot_t, cache: u32) -> b::pgprot_t {
    // Match arm64 pgprot_noncached() and pgprot_writecombine().
    let attribute = match cache {
        1 => b::MT_DEVICE_nGnRnE,
        2 => b::MT_NORMAL_NC,
        _ => return prot,
    };
    super::arm64_page_protection::with_memory_type(prot, attribute)
}
