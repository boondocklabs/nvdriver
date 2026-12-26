// SPDX-License-Identifier: MIT

//! RMAPI module parameters and NVIDIA-compatible aliases.

use kernel::{bindings as b, ffi::c_char, module_param::KernelParam};

#[no_mangle]
static mut nv_rs_rmapi_nice_auto: i32 = 1;
#[no_mangle]
static mut nv_rs_rmapi_desktop_boost: i32 = 1;
#[no_mangle]
static mut nv_rs_rmapi_pool_retain: i32 = 0;
#[no_mangle]
static mut nv_rs_rmapi_force_p2p: u32 = 0x11;
#[no_mangle]
static mut nv_rs_rmapi_gsp_abi: u32 = 620;
#[no_mangle]
static mut nv_rs_rmapi_compat_chardev: bool = false;
#[no_mangle]
static mut nv_rs_rmapi_strict_version: bool = cfg!(nv_rs_rmapi_edu);

#[cfg(nv_rs_rmapi_edu)]
const DEFAULT_VERSION: &core::ffi::CStr = c"580.178.04";
#[cfg(not(nv_rs_rmapi_edu))]
const DEFAULT_VERSION: &core::ffi::CStr = c"auto";

#[no_mangle]
static mut nv_rs_rmapi_driver_version: *mut c_char = DEFAULT_VERSION.as_ptr().cast_mut().cast();

unsafe extern "C" {
    fn nv_rs_rmapi_apply_gpu_nice_parameter(param: *mut i32, value: i32) -> i32;
}

unsafe extern "C" fn set_nice(value: *const c_char, param: *const b::kernel_param) -> i32 {
    let mut selected = 0;
    let ret = unsafe { b::kstrtoint(value, 0, &mut selected) };
    if ret != 0 {
        return ret;
    }
    if selected != 0 && selected != 1 {
        return -(b::EINVAL as i32);
    }
    unsafe { nv_rs_rmapi_apply_gpu_nice_parameter((*param).__bindgen_anon_1.arg.cast(), selected) }
}

static NICE_OPS: b::kernel_param_ops = b::kernel_param_ops {
    flags: 0,
    set: Some(set_nice),
    get: Some(b::param_get_int),
    free: None,
};

// Keep the kernel ABI for parameter names, aliases, sysfs permissions, and
// MODINFO. The driver keeps the parsed state in native Rust storage.
macro_rules! param {
    ($slot:ident, $name:literal, $storage:ident, $ops:expr, $perms:expr $(, $type:literal)? $(; $desc:literal)?) => {
        #[used(compiler)]
        #[link_section = "__param"]
        static $slot: KernelParam = KernelParam::new(b::kernel_param {
            name: concat!($name, "\0").as_ptr().cast(),
            mod_: &raw mut b::__this_module,
            ops: $ops,
            perm: $perms,
            level: -1,
            flags: 0,
            __bindgen_anon_1: b::kernel_param__bindgen_ty_1 {
                arg: (&raw mut $storage).cast(),
            },
        });
        const _: () = {
            $(
                #[used(compiler)]
                #[link_section = ".modinfo"]
                static TYPE: [u8; concat!("parmtype=", $name, ":", $type, "\0").len()] =
                    unsafe { *concat!("parmtype=", $name, ":", $type, "\0").as_ptr().cast() };
            )?
            $(
                #[used(compiler)]
                #[link_section = ".modinfo"]
                static DESCRIPTION: [u8; concat!("parm=", $name, ":", $desc, "\0").len()] =
                    unsafe { *concat!("parm=", $name, ":", $desc, "\0").as_ptr().cast() };
            )?
        };
    };
}

param!(GPU_NICE_AUTO, "gpu_nice_auto", nv_rs_rmapi_nice_auto, &raw const NICE_OPS, 0o644;
    "Automatically map Linux process nice (-20..+19) to GPU TSG priority (1=on, 0=off)");
param!(GPU_DESKTOP_BOOST, "gpu_desktop_boost", nv_rs_rmapi_desktop_boost, &raw const NICE_OPS, 0o644;
    "Protect interactive desktop/compositor GPU workloads with HIGH interleave (1=on, 0=off)");
#[cfg(all(nv_rs_unified, not(nv_rs_rmapi_edu)))]
static mut WB_LIMIT: i32 = -1;
#[cfg(all(nv_rs_unified, not(nv_rs_rmapi_edu)))]
unsafe extern "C" fn set_wb_limit(value: *const c_char, param: *const b::kernel_param) -> i32 {
    let mut mb = 0;
    let rc = unsafe { b::kstrtoint(value, 0, &mut mb) };
    if rc != 0 { return rc; }
    if mb < -1 { return -(b::EINVAL as i32); }
    // sysfs serializes access to the parameter backing storage.
    unsafe { (*param).__bindgen_anon_1.arg.cast::<i32>().write(mb) };
    crate::rmapi_ioctl_native::rmapi_pages::wb::set_limit(mb);
    0
}

#[cfg(all(nv_rs_unified, not(nv_rs_rmapi_edu)))]
static WB_OPS: b::kernel_param_ops = b::kernel_param_ops {
    flags: 0, set: Some(set_wb_limit), get: Some(b::param_get_int), free: None,
};
#[cfg(all(nv_rs_unified, not(nv_rs_rmapi_edu)))]
param!(WB_HIGHORDER, "wb_highorder_pool_mb", WB_LIMIT, &raw const WB_OPS, 0o644, "int";
    "MiB of reclaimable high-order WB pages (-1=256 on GSP-only R620+, 0=off)");

param!(POOL_RETAIN, "system_memory_pool_retain_mb", nv_rs_rmapi_pool_retain, &raw const b::param_ops_int, 0o644, "int";
    "MiB of freed order-zero system memory pages to retain in pool on client close (0=trim all, -1=disable trim)");
param!(
    NVREG_POOL_RETAIN,
    "NVreg_SystemMemoryPoolRetainMB",
    nv_rs_rmapi_pool_retain,
    &raw const b::param_ops_int,
    0o644,
    "int"
);
param!(FORCE_P2P, "force_p2p", nv_rs_rmapi_force_p2p, &raw const b::param_ops_uint, 0o444, "uint";
    "PCIe P2P override bitmask (default 0x11 = Read+Write; 0x211 = Read+Write+Atomics)");
param!(
    NVREG_FORCE_P2P,
    "NVreg_ForceP2P",
    nv_rs_rmapi_force_p2p,
    &raw const b::param_ops_uint,
    0o444,
    "uint"
);
param!(GSP_ABI, "gsp_abi", nv_rs_rmapi_gsp_abi, &raw const b::param_ops_uint, 0o444, "uint";
    "GSP-RM wire protocol ABI for Turing-Blackwell-Rubin (620=620.70.06/620.73.04 MCTP+NVDM default, 580=580.178.04); independent of driver_version");
static mut GSP_STRICT_ENABLED: bool = false;
param!(GSP_STRICT, "gsp_strict", GSP_STRICT_ENABLED, &raw const b::param_ops_bool, 0o444, "bool";
    "Fail GMCAPI boot if the GSP OOM report region cannot be set up (default 0)");

pub(crate) fn gsp_strict_enabled() -> bool {
    // SAFETY: the read-only module parameter is fixed before device initialization.
    unsafe { GSP_STRICT_ENABLED }
}

param!(COMPAT_MAJOR, "compat_chardev_major", nv_rs_rmapi_compat_chardev, &raw const b::param_ops_bool, 0o444, "bool";
    "Register stock major-195 /dev/nvidiactl (195:255) and /dev/nvidia<N> (195:N) nodes (default 0)");

#[cfg(nv_rs_rmapi_edu)]
param!(DRIVER_VERSION, "driver_version", nv_rs_rmapi_driver_version, &raw const b::param_ops_charp, 0o444, "charp";
    "Reported NVIDIA userspace driver version string (NV_RS_PCI_TEST_EDU default \"580.178.04\"; set \"auto\" to derive from gsp_abi and adopt valid client versions when strict_version_check=0)");
#[cfg(nv_rs_rmapi_edu)]
param!(STRICT_VERSION, "strict_version_check", nv_rs_rmapi_strict_version, &raw const b::param_ops_bool, 0o444, "bool";
    "Enforce strict stock NV_ESC_CHECK_VERSION_STR matching against driver_version (NV_RS_PCI_TEST_EDU default 1=strict stock, 0=permissive auto-negotiation)");
#[cfg(not(nv_rs_rmapi_edu))]
param!(DRIVER_VERSION, "driver_version", nv_rs_rmapi_driver_version, &raw const b::param_ops_charp, 0o444, "charp";
    "Reported NVIDIA userspace driver version string (default \"auto\": derives 620.73.04/580.178.04 from gsp_abi, and adopts valid client versions when strict_version_check=0; or set an explicit string)");
#[cfg(not(nv_rs_rmapi_edu))]
param!(STRICT_VERSION, "strict_version_check", nv_rs_rmapi_strict_version, &raw const b::param_ops_bool, 0o444, "bool";
    "Enforce strict stock NV_ESC_CHECK_VERSION_STR matching against driver_version (0=permissive auto-negotiation default, 1=strict stock)");
