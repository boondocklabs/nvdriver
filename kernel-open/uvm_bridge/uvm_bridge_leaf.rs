// SPDX-License-Identifier: MIT
//! Resource-free stock UVM exports for freestanding bridge builds.

#![no_std]

#[macro_use]
mod uvm_exports;
use uvm_exports::{abi, handle, pointer};

mod uvm_leaf;
