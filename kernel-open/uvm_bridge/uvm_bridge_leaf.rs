// SPDX-License-Identifier: MIT
//! Resource-free stock UVM exports for freestanding bridge builds.

#![no_std]

#[macro_use]
mod uvm_exports;
use uvm_exports::{abi, handle, pointer};

mod uvm_leaf;

mod uvm_mapping;

// Keep the module parameter shared with the resource-owning half of the bridge.
#[unsafe(no_mangle)]
static mut nv_rs_uvm_debug_trace: bool = false;

fn tracing() -> bool {
    unsafe { core::ptr::read_volatile(&raw const nv_rs_uvm_debug_trace) }
}
