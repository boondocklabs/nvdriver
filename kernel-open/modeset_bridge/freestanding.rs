// SPDX-License-Identifier: MIT

//! Linux module metadata for kernels built without the Rust kernel crate.

use super::{CInt, TRACE, c_char, c_void};

// The field order matches struct kernel_param in the Linux module loader.
#[repr(C)]
struct Parameter {
    name: *const c_char,
    module: *mut c_void,
    ops: *const c_void,
    perm: u16,
    level: i8,
    flags: u8,
    arg: *mut c_void,
}

const _: () = assert!(core::mem::size_of::<Parameter>() == 40);
const _: () = assert!(core::mem::offset_of!(Parameter, arg) == 32);

// SAFETY: The record is immutable. Linux synchronizes changes to the value it points to.
unsafe impl Sync for Parameter {}

unsafe extern "C" {
    static mut __this_module: u8;
    static param_ops_bool: u8;
}

#[used(compiler)]
#[unsafe(link_section = "__param")]
static DEBUG_TRACE: Parameter = Parameter {
    name: c"debug_trace".as_ptr(),
    module: (&raw mut __this_module).cast(),
    ops: (&raw const param_ops_bool).cast(),
    perm: 0o644,
    level: -1,
    flags: 0,
    arg: (&raw mut TRACE).cast(),
};

macro_rules! modinfo {
    ($name:ident, $value:literal) => {
        #[used(compiler)]
        #[unsafe(link_section = ".modinfo")]
        static $name: [u8; $value.len()] = *$value;
    };
}

modinfo!(LICENSE, b"license=Dual MIT/GPL\0");
modinfo!(
    DESCRIPTION,
    b"description=nvdriver RM symbol bridge for stock nvidia-modeset\0"
);

#[unsafe(no_mangle)]
#[unsafe(link_section = ".init.text")]
pub(super) extern "C" fn init_module() -> CInt {
    if unsafe { super::nv_rs_modeset_interface() } != super::FORM {
        return (-22).into();
    }
    info!("loaded (RM<->Modeset bridge, interface %u)\n", super::FORM);
    0.into()
}

#[unsafe(no_mangle)]
#[unsafe(link_section = ".exit.text")]
pub(super) extern "C" fn cleanup_module() {
    info!("unloaded\n");
}

// Keep the entry points reachable when objtool seals indirect branches.
#[used(compiler)]
#[unsafe(link_section = ".init.data")]
static INIT: extern "C" fn() -> CInt = init_module;

#[used(compiler)]
#[unsafe(link_section = ".exit.data")]
static EXIT: extern "C" fn() = cleanup_module;
