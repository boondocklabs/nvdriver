// SPDX-License-Identifier: MIT
//! Stock UVM exports for freestanding bridge builds.

#![no_std]
#![cfg_attr(nv_rs_uvm_kcfi, feature(cfi_encoding))]
#![feature(used_with_arg)]

#[macro_use]
mod uvm_exports;
use uvm_exports::{abi, handle, pointer};

mod uvm_leaf;

#[cfg(nv_rs_uvm_legacy_cfi)]
mod legacy_cfi;

mod uvm_mapping;

mod uvm_gpu;

mod uvm_module;
#[cfg(nv_rs_uvm_vma_standalone)]
mod uvm_vma;

static mut DEBUG_TRACE: bool = false;

fn tracing() -> bool {
    unsafe { core::ptr::read_volatile(&raw const DEBUG_TRACE) }
}

mod uvm_channel;
mod uvm_memory;
mod uvm_platform;

fn init_resources() {
    uvm_memory::init();
    uvm_gpu::init();
    uvm_channel::init();
}

fn drain_resources() {
    uvm_gpu::stop();
    uvm_channel::drain();
    uvm_memory::drain();
}
