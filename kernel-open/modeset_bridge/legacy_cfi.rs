// SPDX-License-Identifier: MIT

//! ARM64 Linux cross-DSO CFI for the freestanding RM table bridge.

use core::ffi::c_void;

use super::{
    alloc_stack, callbacks, close, dispatch, enumerate, free_stack,
    freestanding::{cleanup_module, init_module},
    nvidia_get_rm_ops, open,
};

#[path = "../bridge_legacy_cfi.rs"]
mod kernel_abi;

// Clang cross-DSO IDs are the first eight bytes of the MD5 of each Itanium
// C ABI type identifier, interpreted as little-endian. Use the exact C types
// from nv_modeset_abi.h and the kernel's init/exit signatures.
fn allows(id: u64, target: *const c_void) -> bool {
    let expected = match id {
        0x142d_eaa9_0cba_c8ce => nvidia_get_rm_ops as *const (), // _ZTSFjP23nvidia_modeset_rm_ops_tE
        0x03af_338e_d03e_2cdd => alloc_stack as *const (),       // _ZTSFiPP14nvidia_stack_sE
        0xab4a_0118_0d4c_b74d => free_stack as *const (),        // _ZTSFvP14nvidia_stack_sE
        0x34f4_2572_40b8_c0ee => enumerate as *const (),         // _ZTSFjP13nv_gpu_info_tE
        #[cfg(not(nv_rs_modeset_615))]
        0xb8d6_5cb2_0a62_16f4 => open as *const (),              // _ZTSFijP14nvidia_stack_sE
        #[cfg(nv_rs_modeset_615)]
        0x733b8249b67e2522 => open as *const (), // _ZTSFijP14nvidia_stack_shE
        #[cfg(not(nv_rs_modeset_615))]
        0x934d_95ee_c899_398e => close as *const (),             // _ZTSFvjP14nvidia_stack_sE
        #[cfg(nv_rs_modeset_615)]
        0xae17b9c725429810 => close as *const (), // _ZTSFvjP14nvidia_stack_shE
        0xfd34_3354_d6f3_99dc => dispatch as *const (),          // _ZTSFvP14nvidia_stack_sPvE
        0x732b_0c63_7879_fb4e => callbacks as *const (), // _ZTSFiPK26nvidia_modeset_callbacks_tE
        0x02b3_a43e_2924_2445 => init_module as *const (), // _ZTSFivE
        0x7e04_a0fb_7ad8_bcd5 => cleanup_module as *const (), // _ZTSFvvE
        _ => core::ptr::null(),
    };
    !expected.is_null() && core::ptr::eq(target, expected.cast())
}
