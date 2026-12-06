// SPDX-License-Identifier: MIT

//! Enforcing Clang cross-DSO CFI for the ARM64 UVM bridge.

use core::{arch::global_asm, ffi::c_void, ptr};

use super::abi::{NvProcessorUuid, NV_STATUS};

#[path = "../bridge_legacy_cfi.rs"]
mod kernel_abi;
#[path = "legacy_cfi_targets.rs"]
mod targets;

fn allows(id: u64, target: *const c_void) -> bool {
    targets::matches(id, target)
}

#[repr(C)]
struct SourceLocation {
    file: *const core::ffi::c_char,
    line: u32,
    column: u32,
}

#[repr(C)]
struct TypeDescriptor {
    kind: u16,
    info: u16,
    name: [u8; b"'NV_STATUS (const NvProcessorUuid *)'\0".len()],
}

#[repr(C)]
struct CheckDiagnostic {
    kind: u8,
    location: SourceLocation,
    signature: *const TypeDescriptor,
}

// The source location and descriptor are read-only static data.
unsafe impl Sync for CheckDiagnostic {}

static ISR_TYPE: TypeDescriptor = TypeDescriptor {
    kind: u16::MAX,
    info: 0,
    name: *b"'NV_STATUS (const NvProcessorUuid *)'\0",
};

static ISR_DIAGNOSTIC: CheckDiagnostic = CheckDiagnostic {
    kind: 4, // Clang CFI ICall
    location: SourceLocation {
        file: c"uvm_gpu.rs".as_ptr(),
        line: 0,
        column: 0,
    },
    signature: ptr::from_ref(&ISR_TYPE),
};

// MD5("_ZTSFjPK7nv_uuidE") in Clang's cross-DSO encoding.
const ISR_TYPE_ID: u64 = 0x2c74_56c7_4397_b8c8;

// Preserve the exact target and argument across __cfi_slowpath_diag().
// Kbuild permits only this trampoline's indirect branch in the module.
global_asm!(
    ".pushsection .text.nv_rs_uvm_legacy_call_isr,\"ax\",%progbits",
    ".global nv_rs_uvm_legacy_call_isr",
    ".type nv_rs_uvm_legacy_call_isr,%function",
    "nv_rs_uvm_legacy_call_isr:",
    ".if {dynamic_scs}",
    ".cfi_startproc",
    ".endif",
    // PACIASP also supplies a BTI call landing pad when PAC is enabled.
    ".if {pac}",
    "hint #25", // paciasp
    // The dynamic patcher replaces the instruction before this DWARF row.
    ".if {dynamic_scs}",
    ".cfi_negate_ra_state",
    ".endif",
    ".elseif {bti}",
    "hint #34", // bti c
    ".endif",
    ".if {scs}",
    "str x30, [x18], #8",
    ".endif",
    "stp x29, x30, [sp, #-32]!",
    ".if {dynamic_scs}",
    ".cfi_def_cfa_offset 32",
    ".cfi_offset x29, -32",
    ".cfi_offset x30, -24",
    ".endif",
    "mov x29, sp",
    "stp x19, x20, [sp, #16]",
    ".if {dynamic_scs}",
    ".cfi_offset x19, -16",
    ".cfi_offset x20, -8",
    ".endif",
    "mov x19, x0",
    "mov x20, x1",
    "movz x0, #({type_id} & 0xffff)",
    "movk x0, #(({type_id} >> 16) & 0xffff), lsl #16",
    "movk x0, #(({type_id} >> 32) & 0xffff), lsl #32",
    "movk x0, #(({type_id} >> 48) & 0xffff), lsl #48",
    "mov x1, x19",
    "adrp x2, {diag}",
    "add x2, x2, :lo12:{diag}",
    "bl __cfi_slowpath_diag",
    "mov x0, x20",
    "blr x19",
    "ldp x19, x20, [sp, #16]",
    ".if {dynamic_scs}",
    ".cfi_restore x19",
    ".cfi_restore x20",
    ".endif",
    "ldp x29, x30, [sp], #32",
    ".if {dynamic_scs}",
    ".cfi_def_cfa_offset 0",
    ".cfi_restore x29",
    ".cfi_restore x30",
    ".endif",
    // Restore the shadow copy of LR, then authenticate it using the
    // restored SP. This matches Clang's combined PAC and static SCS.
    ".if {scs}",
    "ldr x30, [x18, #-8]!",
    ".endif",
    ".if {pac}",
    "hint #29", // autiasp
    ".if {dynamic_scs}",
    ".cfi_negate_ra_state",
    ".endif",
    ".endif",
    "ret",
    ".if {dynamic_scs}",
    ".cfi_endproc",
    ".endif",
    ".size nv_rs_uvm_legacy_call_isr, . - nv_rs_uvm_legacy_call_isr",
    ".popsection",
    type_id = const ISR_TYPE_ID,
    diag = sym ISR_DIAGNOSTIC,
    pac = const (cfg!(nv_rs_bridge_cfi_pac) as u8),
    bti = const (cfg!(nv_rs_bridge_cfi_bti) as u8),
    scs = const (cfg!(nv_rs_bridge_cfi_scs) as u8),
    dynamic_scs = const (cfg!(nv_rs_bridge_cfi_dynamic_scs) as u8),
);

unsafe extern "C" {
    pub(super) fn nv_rs_uvm_legacy_call_isr(
        target: unsafe extern "C" fn(*const NvProcessorUuid) -> NV_STATUS,
        uuid: *const NvProcessorUuid,
    ) -> NV_STATUS;
}
