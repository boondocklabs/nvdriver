// SPDX-License-Identifier: MIT
//! Module parameter and lifecycle for the freestanding UVM bridge.

use super::{
    nv_rs_uvm_bridge_resources_drain, nv_rs_uvm_bridge_resources_init, uvm_platform::bindings as b,
    DEBUG_TRACE,
};

#[repr(transparent)]
struct Parameter(b::kernel_param);

// SAFETY: Linux serializes writes to the value. The descriptor is immutable.
unsafe impl Sync for Parameter {}

unsafe extern "C" {
    static mut __this_module: core::ffi::c_void;
}

#[used(compiler)]
#[unsafe(link_section = "__param")]
static TRACE: Parameter = Parameter(b::kernel_param {
    name: c"debug_trace".as_ptr(),
    mod_: &raw mut __this_module,
    ops: &raw const b::param_ops_bool,
    perm: 0o644,
    level: -1,
    flags: 0,
    __bindgen_anon_1: b::kernel_param__bindgen_ty_1 {
        arg: (&raw mut DEBUG_TRACE).cast(),
    },
});

macro_rules! modinfo {
    ($name:ident, $value:literal) => {
        #[used(compiler)]
        #[unsafe(link_section = ".modinfo")]
        static $name: [u8; $value.len()] = *$value;
    };
}

modinfo!(LICENSE, b"license=Dual MIT/GPL\0");
modinfo!(AUTHOR, b"author=nvidia-driver-rs\0");
modinfo!(
    DESCRIPTION,
    b"description=RM<->UVM nvUvmInterface* 580.178.04 symbol bridge for nvidia_rs.ko\0"
);
modinfo!(TRACE_TYPE, b"parmtype=debug_trace:bool\0");

#[cfg(nv_rs_uvm_kcfi_plain)]
use super::uvm_exports::c_types::CInt;
#[cfg(not(nv_rs_uvm_kcfi_plain))]
type CInt = i32;

#[unsafe(no_mangle)]
#[unsafe(link_section = ".init.text")]
pub(super) extern "C" fn init_module() -> CInt {
    nv_rs_uvm_bridge_resources_init();
    0.into()
}

#[unsafe(no_mangle)]
#[unsafe(link_section = ".exit.text")]
pub(super) extern "C" fn cleanup_module() {
    nv_rs_uvm_bridge_resources_drain();
}

// Keep the entry points visible to objtool's indirect branch target validation.
#[used(compiler)]
#[unsafe(link_section = ".init.data")]
static INIT: extern "C" fn() -> CInt = init_module;

#[used(compiler)]
#[unsafe(link_section = ".exit.data")]
static EXIT: extern "C" fn() = cleanup_module;
