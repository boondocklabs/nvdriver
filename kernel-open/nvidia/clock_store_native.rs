// SPDX-License-Identifier: MIT

//! Process-context CPU storage used by the Rust driver core.

use core::alloc::Layout;
use core::ffi::c_void;
use kernel::alloc::allocator::KVmalloc;
use kernel::alloc::flags::{__GFP_ZERO, GFP_KERNEL};
use kernel::alloc::{Allocator, NumaNode};
use kernel::bindings;

unsafe extern "C" {
}

/// Return true only when sleeping allocation and release are permitted.
#[no_mangle]
pub extern "C" fn nv_rs_clock_store_process_context() -> bool {
    // SAFETY: The scheduling adapter reads the current CPU context flags.
    unsafe { nv_rs_os_context() == 0 }
}

/// Allocate zeroed storage with the same backend as kvzalloc.
#[no_mangle]
pub extern "C" fn nv_rs_clock_store_alloc(bytes: usize) -> *mut c_void {
    if bytes == 0 || !nv_rs_clock_store_process_context() {
        return core::ptr::null_mut();
    }
    let layout = match Layout::from_size_align(bytes, 1) {
        Ok(layout) => layout,
        Err(_) => return core::ptr::null_mut(),
    };
    match KVmalloc::alloc(layout, GFP_KERNEL | __GFP_ZERO, NumaNode::NO_NODE) {
        Ok(buffer) => buffer.as_ptr().cast::<u8>().cast(),
        Err(_) => core::ptr::null_mut(),
    }
}

/// Release storage previously allocated by `nv_rs_clock_store_alloc`.
///
/// # Safety
/// `buffer` must be null or a live allocation from `nv_rs_clock_store_alloc`.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_clock_store_free(buffer: *mut c_void) -> i32 {
    if !nv_rs_clock_store_process_context() {
        return -(bindings::EWOULDBLOCK as i32);
    }
    // SAFETY: The caller supplies a live KVmalloc allocation or null.
    unsafe { bindings::kvfree(buffer.cast_const()) };
    0
}

// Direct same-crate calls to native Rust modules.
#[cfg(nv_rs_unified)]
use crate::scheduling_native::nv_rs_os_context;

// Standalone FFI declarations for individually compiled oracle and guest modules.
#[cfg(not(nv_rs_unified))]
unsafe extern "C" {
    fn nv_rs_os_context() -> u32;
}
