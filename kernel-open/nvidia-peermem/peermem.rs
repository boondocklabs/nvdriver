// SPDX-License-Identifier: MIT

//! GPUDirect RDMA BAR1 peer-memory bridge for nvdriver.

use core::ffi::{c_int, c_void};
use kernel::prelude::*;

module! {
    type: NvRsPeermem,
    name: "nvidia_rs_peermem",
    authors: ["nvdriver contributors"],
    description: "nvdriver GPUDirect RDMA peermem compatibility module",
    license: "Dual MIT/GPL",
    params: {
        peer_mem_enable: bool {
            default: true,
            description: "Enable GPUDirect RDMA BAR1 peer-memory bridge (default 1)",
        },
    },
}

struct NvRsPeermem;

impl kernel::Module for NvRsPeermem {
    fn init(_module: &'static ThisModule) -> Result<Self> {
        pr_info!(
            "nvidia_rs_peermem: GPUDirect RDMA BAR1 peer-memory bridge ready (enabled={})\n",
            u8::from(module_parameters::peer_mem_enable.value())
        );
        Ok(Self)
    }
}

impl Drop for NvRsPeermem {
    fn drop(&mut self) {
        pr_info!("nvidia_rs_peermem: unloaded\n");
    }
}

// These pointers remain opaque: ownership and validation belong to nvidia_rs.
unsafe extern "C" {
    fn nv_rs_p2p_get_pages(
        pdev: *mut c_void,
        bar1_offset: u64,
        length: u64,
        out_pt: *mut *mut c_void,
    ) -> c_int;
    fn nv_rs_p2p_put_pages(pt: *mut c_void) -> c_int;
}

/// Acquire a BAR1 page table through the main nvdriver module.
///
/// # Safety
/// `pdev` and `out_pt` must satisfy the C interface of `nv_rs_p2p_get_pages`.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_peermem_acquire_bar1(
    pdev: *mut c_void,
    bar1_offset: u64,
    length: u64,
    out_pt: *mut *mut c_void,
) -> c_int {
    if !module_parameters::peer_mem_enable.value() {
        return -(kernel::bindings::EPERM as c_int);
    }
    unsafe { nv_rs_p2p_get_pages(pdev, bar1_offset, length, out_pt) }
}

/// Release a BAR1 page table through the main nvdriver module.
///
/// # Safety
/// `pt` must be a live table from `nv_rs_peermem_acquire_bar1`.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_peermem_release_bar1(pt: *mut c_void) -> c_int {
    unsafe { nv_rs_p2p_put_pages(pt) }
}

// Linux 7.3 modpost consumes .export_symbol records for external modules.
// Emit the same records as EXPORT_SYMBOL, without a driver-side C object.
core::arch::global_asm!(
    ".pushsection .export_symbol,\"a\"",
    ".balign 8",
    "__export_symbol_nv_rs_peermem_acquire_bar1:",
    ".asciz \"\"",
    ".ascii \"\\0\"",
    ".balign 8",
    ".quad nv_rs_peermem_acquire_bar1",
    "__export_symbol_nv_rs_peermem_release_bar1:",
    ".asciz \"\"",
    ".ascii \"\\0\"",
    ".balign 8",
    ".quad nv_rs_peermem_release_bar1",
    ".popsection",
);
