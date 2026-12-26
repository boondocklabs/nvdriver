// SPDX-License-Identifier: MIT
//! Owned pin passed between the RM and modeset Rust modules built together.
use super::page_cache::PageCache;

#[repr(C)]
pub(crate) struct KmsPages {
    pub(crate) pages: *mut *mut kernel::bindings::page,
    pub(crate) count: u32,
    pub(crate) cache: PageCache,
    pub(crate) token: u64,
}
