// SPDX-License-Identifier: MIT

//! Compile the UVM adapters as one typed Rust crate in the EDU guest.

#[path = "uvm_page_native.rs"]
mod uvm_page_native;
#[path = "uvm_memory_native.rs"]
mod uvm_memory_native;
#[path = "uvm_dma_native.rs"]
mod uvm_dma_native;
