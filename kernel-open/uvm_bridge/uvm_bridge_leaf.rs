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

#[cfg(nv_rs_uvm_resources_standalone)]
mod uvm_channel;
#[cfg(nv_rs_uvm_resources_standalone)]
mod uvm_memory;
#[cfg(nv_rs_uvm_resources_standalone)]
mod uvm_platform;

#[cfg(nv_rs_uvm_resources_standalone)]
#[unsafe(no_mangle)]
extern "C" fn nv_rs_uvm_bridge_resources_init() {
    uvm_memory::init();
    uvm_channel::init();
}

#[cfg(nv_rs_uvm_resources_standalone)]
#[unsafe(no_mangle)]
extern "C" fn nv_rs_uvm_bridge_resources_drain() {
    uvm_channel::drain();
    uvm_memory::drain();
}
