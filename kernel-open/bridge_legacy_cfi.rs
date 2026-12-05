// SPDX-License-Identifier: MIT

//! Enforcing ARM64 Linux cross-DSO CFI entry and failure path.

use core::{
    arch::{asm, global_asm},
    ffi::c_void,
};

unsafe extern "C" {
    fn __ubsan_handle_cfi_check_fail_abort(
        diagnostic: *const c_void,
        target: *const c_void,
        vtable: usize,
    );
}

// Linux's CFI shadow indexes the check function by a 4 KiB kernel page.
// The branch is direct. Kbuild audits outgoing indirect calls separately.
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

// The parent checks the exact entry address, including init and exit.
#[unsafe(link_section = ".ref.text")]
extern "C" fn check_target(id: u64, target: *const c_void, diagnostic: *const c_void) {
    if super::allows(id, target) {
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
