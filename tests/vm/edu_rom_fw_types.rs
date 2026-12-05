// SPDX-License-Identifier: MIT

use core::ffi::c_void;

#[repr(C)]
pub(crate) struct Pending {
    pub(crate) context: *mut c_void,
    pub(crate) token: u64,
}

#[repr(C)]
pub(crate) struct TestResult {
    pub(crate) checks: u32,
    pub(crate) uc_pages: u32,
    pub(crate) cached_pages: u32,
    pub(crate) wb_pages: u32,
    pub(crate) wb_retries: u32,
    pub(crate) removed: u32,
    pub(crate) dma_bytes: u64,
}

const _: () =
    assert!(core::mem::size_of::<Pending>() == 16 && core::mem::size_of::<TestResult>() == 32);
