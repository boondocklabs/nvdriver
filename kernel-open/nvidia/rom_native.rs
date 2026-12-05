// SPDX-License-Identifier: MIT

//! CPU-owned ROM source and cache storage for the nvdriver Rust core.

use core::alloc::Layout;
use core::ffi::c_void;
#[cfg(not(nv_rs_rom_host))]
use kernel::{
    alloc::{
        allocator::KVmalloc,
        flags::{__GFP_ZERO, GFP_KERNEL},
        Allocator, NumaNode,
    },
    bindings,
};

#[cfg(nv_rs_rom_host)]
#[path = "../../tests/dma-mock/rom_host.rs"]
mod host;

/// Allocate zeroed CPU storage for a ROM buffer.
#[unsafe(no_mangle)]
pub extern "C" fn nv_rs_rom_buffer_alloc(bytes: usize) -> *mut c_void {
    // The Rust ROM constructors use u32 lengths. The C adapter imposed the
    // same bound before calling kvzalloc with GFP_KERNEL.
    if bytes == 0 || bytes > u32::MAX as usize {
        return core::ptr::null_mut();
    }
    let layout = match Layout::from_size_align(bytes, 1) {
        Ok(layout) => layout,
        Err(_) => return core::ptr::null_mut(),
    };
    #[cfg(not(nv_rs_rom_host))]
    let pointer = KVmalloc::alloc(layout, GFP_KERNEL | __GFP_ZERO, NumaNode::NO_NODE)
        .ok()
        .map(|buffer| buffer.cast::<u8>());
    #[cfg(nv_rs_rom_host)]
    let pointer = host::alloc(layout);

    pointer.map_or(core::ptr::null_mut(), |buffer| buffer.as_ptr().cast())
}

/// Release a buffer returned by `nv_rs_rom_buffer_alloc`, or accept null.
///
/// # Safety
/// `buffer` must be null or a live allocation returned by this function's pair.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nv_rs_rom_buffer_free(buffer: *mut c_void) {
    // SAFETY: KVmalloc allocates with the kvmalloc backend; kvfree accepts
    // either its kmalloc or vmalloc allocation and also accepts null.
    #[cfg(not(nv_rs_rom_host))]
    unsafe {
        bindings::kvfree(buffer.cast_const())
    };
    #[cfg(nv_rs_rom_host)]
    unsafe {
        host::free(buffer)
    };
}
