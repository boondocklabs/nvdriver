// SPDX-License-Identifier: MIT

//! Linux module parameters and registry option aliases.

use core::ptr;
use kernel::{bindings, ffi::c_char};

static mut GLOBAL_OPTIONS: *mut c_char = ptr::null_mut();
static mut DEVICE_OPTIONS: *mut c_char = ptr::null_mut();
static mut ENABLE_MSI: u32 = 1;
static mut FIRMWARE_PROVENANCE: bool = false;

macro_rules! param_metadata {
    ($id:ident, $entry:literal) => {
        #[used(compiler)]
        #[link_section = ".modinfo"]
        static $id: [u8; concat!($entry, "\0").len()] = {
            let bytes = concat!($entry, "\0").as_bytes();
            // SAFETY: The source has exactly the array length in this declaration.
            unsafe { *bytes.as_ptr().cast() }
        };
    };
}

// The module parameter C ABI provides charp ownership, both aliases for the
// global option, and the previous read-only sysfs permissions.
macro_rules! registry_param {
    ($id:ident, $name:literal, $ops:ident, $storage:ident) => {
        #[used(compiler)]
        #[link_section = "__param"]
        static $id: kernel::module_param::KernelParam =
            kernel::module_param::KernelParam::new(bindings::kernel_param {
                name: concat!($name, "\0").as_ptr().cast(),
                mod_: &raw mut bindings::__this_module,
                ops: &raw const bindings::$ops,
                perm: 0o400,
                level: -1,
                flags: 0,
                __bindgen_anon_1: bindings::kernel_param__bindgen_ty_1 {
                    arg: (&raw mut $storage).cast(),
                },
            });
    };
}

registry_param!(
    PARAM_GLOBAL,
    "registry_dwords",
    param_ops_charp,
    GLOBAL_OPTIONS
);
registry_param!(
    PARAM_GLOBAL_ALIAS,
    "NVreg_RegistryDwords",
    param_ops_charp,
    GLOBAL_OPTIONS
);
registry_param!(
    PARAM_PER_DEVICE,
    "NVreg_RegistryDwordsPerDevice",
    param_ops_charp,
    DEVICE_OPTIONS
);
registry_param!(PARAM_MSI, "NVreg_EnableMSI", param_ops_uint, ENABLE_MSI);
registry_param!(PARAM_PROVENANCE, "firmware_provenance", param_ops_bool, FIRMWARE_PROVENANCE);
param_metadata!(TYPE_PROVENANCE, "parmtype=firmware_provenance:bool");
param_metadata!(DESC_PROVENANCE, "parm=firmware_provenance:Record staged firmware SHA-256 and observed startup facts");

pub(crate) fn firmware_provenance() -> bool {
    // The loader publishes this read-only parameter before driver initialization.
    unsafe { FIRMWARE_PROVENANCE }
}

param_metadata!(TYPE_GLOBAL, "parmtype=registry_dwords:charp");
param_metadata!(TYPE_GLOBAL_ALIAS, "parmtype=NVreg_RegistryDwords:charp");
param_metadata!(
    TYPE_PER_DEVICE,
    "parmtype=NVreg_RegistryDwordsPerDevice:charp"
);
param_metadata!(TYPE_MSI, "parmtype=NVreg_EnableMSI:uint");
param_metadata!(
    DESC_GLOBAL,
    "parm=registry_dwords:Global registry DWORD configuration key=value;key=value"
);
param_metadata!(DESC_PER_DEVICE, "parm=NVreg_RegistryDwordsPerDevice:Per-PCI-function EnableMSI override for cold interrupt selection");
param_metadata!(
    DESC_MSI,
    "parm=NVreg_EnableMSI:Default cold interrupt policy (1 enables MSI/MSI-X selection)"
);

/// Borrow the load-time MSI parameters for a live driver call.
/// # Safety
/// Non-null outputs must be writable. Returned strings are module-owned.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_registry_msi_options(
    global: *mut *const c_char,
    per_device: *mut *const c_char,
) -> u32 {
    // These parameters are read-only after the module loader finishes.
    unsafe {
        if !global.is_null() {
            global.write(GLOBAL_OPTIONS);
        }
        if !per_device.is_null() {
            per_device.write(DEVICE_OPTIONS);
        }
        ENABLE_MSI
    }
}

pub(super) fn options() -> *const c_char {
    // These parameters are immutable after the module loader finishes.
    unsafe { GLOBAL_OPTIONS }
}
