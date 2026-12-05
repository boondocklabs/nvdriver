// SPDX-License-Identifier: MIT

//! ARM64 Linux cross-DSO CFI for the freestanding RM table bridge.

use core::{
    arch::{asm, global_asm},
    ffi::c_void,
};

use super::{
    alloc_stack, callbacks, close, dispatch, enumerate, free_stack,
    freestanding::{cleanup_module, init_module},
    nvidia_get_rm_ops, open,
};

unsafe extern "C" {
    fn __ubsan_handle_cfi_check_fail_abort(
        diagnostic: *const c_void,
        target: *const c_void,
        vtable: usize,
    );
}

// Linux's CFI shadow indexes the check function by a 4 KiB kernel page.
// The branch is direct. Kbuild verifies that the bridge has no indirect calls.
global_asm!(
    ".pushsection .text.__cfi_check,\"ax\",%progbits",
    ".balign 4096",
    ".global __cfi_check",
    ".type __cfi_check,%function",
    "__cfi_check:",
    "b {checker}",
    ".size __cfi_check, . - __cfi_check",
    ".popsection",
    checker = sym check_target,
);

// Clang cross-DSO IDs are the first eight bytes of the MD5 of each Itanium
// C ABI type identifier, interpreted as little-endian. Use the exact C types
// from nv_modeset_abi.h and the kernel's init/exit signatures.
// The kernel calls init and exit through their section-specific addresses.
#[unsafe(link_section = ".ref.text")]
extern "C" fn check_target(id: u64, target: *const c_void, diagnostic: *const c_void) {
    let expected = match id {
        0x142d_eaa9_0cba_c8ce => nvidia_get_rm_ops as *const (), // _ZTSFjP23nvidia_modeset_rm_ops_tE
        0x03af_338e_d03e_2cdd => alloc_stack as *const (),       // _ZTSFiPP14nvidia_stack_sE
        0xab4a_0118_0d4c_b74d => free_stack as *const (),        // _ZTSFvP14nvidia_stack_sE
        0x34f4_2572_40b8_c0ee => enumerate as *const (),         // _ZTSFjP13nv_gpu_info_tE
        0xb8d6_5cb2_0a62_16f4 => open as *const (),              // _ZTSFijP14nvidia_stack_sE
        0x934d_95ee_c899_398e => close as *const (),             // _ZTSFvjP14nvidia_stack_sE
        0xfd34_3354_d6f3_99dc => dispatch as *const (),          // _ZTSFvP14nvidia_stack_sPvE
        0x732b_0c63_7879_fb4e => callbacks as *const (), // _ZTSFiPK26nvidia_modeset_callbacks_tE
        0x02b3_a43e_2924_2445 => init_module as *const (), // _ZTSFivE
        0x7e04_a0fb_7ad8_bcd5 => cleanup_module as *const (), // _ZTSFvvE
        _ => core::ptr::null(),
    };
    if !expected.is_null() && core::ptr::eq(target, expected.cast()) {
        return;
    }
    if !diagnostic.is_null() {
        // The enforcing kernel reports the target and terminates the call.
        unsafe { __ubsan_handle_cfi_check_fail_abort(diagnostic, target, 0) };
    }
    // Clang traps for a null diagnostic. Never return to a rejected call site,
    // even if a mismatched failure handler returns unexpectedly.
    unsafe { asm!("brk #0x5502", options(noreturn, nostack)) };
}
