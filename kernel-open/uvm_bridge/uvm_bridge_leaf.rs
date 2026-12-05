// SPDX-License-Identifier: MIT
//! Stock UVM exports for freestanding bridge builds.

#![no_std]
#![cfg_attr(nv_rs_uvm_kcfi, feature(cfi_encoding))]
#![cfg_attr(nv_rs_uvm_module_standalone, feature(used_with_arg))]

#[macro_use]
mod uvm_exports;
use uvm_exports::{abi, handle, pointer};

mod uvm_leaf;

#[cfg(nv_rs_uvm_legacy_cfi)]
mod legacy_cfi;

mod uvm_mapping;

#[cfg(nv_rs_uvm_gpu_standalone)]
mod uvm_gpu;

#[cfg(nv_rs_uvm_module_standalone)]
mod uvm_module;
#[cfg(nv_rs_uvm_vma_standalone)]
mod uvm_vma;

// The compatibility C object may supply the parameter and module lifetime.
#[cfg_attr(
    not(nv_rs_uvm_module_standalone),
    unsafe(export_name = "nv_rs_uvm_debug_trace")
)]
static mut DEBUG_TRACE: bool = false;

fn tracing() -> bool {
    unsafe { core::ptr::read_volatile(&raw const DEBUG_TRACE) }
}

#[cfg(nv_rs_uvm_resources_standalone)]
mod uvm_channel;
#[cfg(nv_rs_uvm_resources_standalone)]
mod uvm_memory;
#[cfg(nv_rs_uvm_resources_standalone)]
mod uvm_platform;

#[cfg(nv_rs_uvm_resources_standalone)]
#[cfg_attr(not(nv_rs_uvm_module_standalone), unsafe(no_mangle))]
extern "C" fn nv_rs_uvm_bridge_resources_init() {
    uvm_memory::init();
    #[cfg(nv_rs_uvm_gpu_standalone)]
    uvm_gpu::init();
    uvm_channel::init();
}

#[cfg(nv_rs_uvm_resources_standalone)]
#[cfg_attr(not(nv_rs_uvm_module_standalone), unsafe(no_mangle))]
extern "C" fn nv_rs_uvm_bridge_resources_drain() {
    #[cfg(nv_rs_uvm_gpu_standalone)]
    uvm_gpu::stop();
    uvm_channel::drain();
    uvm_memory::drain();
}
