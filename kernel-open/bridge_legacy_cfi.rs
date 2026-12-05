// SPDX-License-Identifier: MIT

//! ARM64 Linux cross-DSO CFI entry and failure path.

use core::{
    arch::{asm, global_asm},
    ffi::c_void,
};

unsafe extern "C" {
    #[cfg_attr(
        nv_rs_bridge_cfi_permissive,
        link_name = "__ubsan_handle_cfi_check_fail"
    )]
    #[cfg_attr(
        not(nv_rs_bridge_cfi_permissive),
        link_name = "__ubsan_handle_cfi_check_fail_abort"
    )]
    fn cfi_failure(diagnostic: *const c_void, target: *const c_void, vtable: usize);
}

// Linux's CFI shadow indexes the check function by kernel page.
const PAGE_SIZE: usize = if cfg!(nv_rs_bridge_cfi_64k) {
    64 * 1024
} else if cfg!(nv_rs_bridge_cfi_16k) {
    16 * 1024
} else {
    4 * 1024
};

global_asm!(
    ".pushsection .text.__cfi_check,\"ax\",%progbits",
    ".balign {page_size}",
    ".global __cfi_check",
    ".type __cfi_check,%function",
    "__cfi_check:",
    ".if {bti}",
    "hint #34", // bti c
    ".endif",
    "b {checker}",
    ".size __cfi_check, . - __cfi_check",
    ".popsection",
    checker = sym check_target,
    page_size = const PAGE_SIZE,
    bti = const (cfg!(nv_rs_bridge_cfi_bti) as u8),
);

// The parent checks the exact entry address, including init and exit.
#[unsafe(link_section = ".ref.text")]
extern "C" fn check_target(id: u64, target: *const c_void, diagnostic: *const c_void) {
    if super::allows(id, target) {
        return;
    }
    if !diagnostic.is_null() {
        // Linux reports the target and returns only in its permissive mode.
        unsafe { cfi_failure(diagnostic, target, 0) };
        #[cfg(nv_rs_bridge_cfi_permissive)]
        return;
    }
    // Clang traps for a null diagnostic in both modes. Also trap if an
    // enforcing kernel's failure handler returns unexpectedly.
    unsafe { asm!("brk #0x5502", options(noreturn, nostack)) };
}
