// SPDX-License-Identifier: MIT
//! Mock libcuda.so.1. Stop at context creation, after recording the selected device.
#![allow(non_snake_case)]

use std::ffi::{c_char, c_void, CStr};

#[used]
#[cfg_attr(target_os = "macos", unsafe(link_section = "__DATA,__mod_init_func"))]
#[cfg_attr(not(target_os = "macos"), unsafe(link_section = ".init_array"))]
static LOADED: extern "C" fn() = {
    extern "C" fn loaded() {
        eprintln!("cuda_loaded");
    }
    loaded
};

#[unsafe(no_mangle)]
pub extern "C" fn cuInit(_: u32) -> i32 {
    0
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cuDeviceGet(dev: *mut i32, ordinal: i32) -> i32 {
    eprintln!("ordinal:{ordinal}");
    // SAFETY: CUDA callers provide writable storage for one device ordinal.
    unsafe { dev.write(ordinal) }
    0
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cuDeviceGetByPCIBusId(dev: *mut i32, bdf: *const c_char) -> i32 {
    // SAFETY: the probe passes the requested bus identifier as a C string.
    let input = unsafe { CStr::from_ptr(bdf) };
    eprintln!("requested:{}", input.to_string_lossy());
    if input != c"0000:0a:00.0" {
        return 101;
    }
    // SAFETY: as in cuDeviceGet.
    unsafe { dev.write(7) }
    0
}

#[unsafe(no_mangle)]
pub extern "C" fn cuCtxCreate_v2(_: *mut *mut c_void, _: u32, dev: i32) -> i32 {
    eprintln!("context:{dev}");
    999
}

type Ptr = *mut c_void;
macro_rules! unused {
    ($($name:ident($($arg:ty),*);)*) => {
        $(
            #[unsafe(no_mangle)]
            pub extern "C" fn $name($(_: $arg),*) -> i32 {
                std::process::abort()
            }
        )*
    };
}

unused! {
    cuDeviceGetAttribute(*mut i32, i32, i32);
    cuCtxDestroy_v2(Ptr);
    cuCtxSynchronize();
    cuStreamCreate(*mut Ptr, u32);
    cuStreamDestroy_v2(Ptr);
    cuStreamSynchronize(Ptr);
    cuMemAllocManaged(*mut u64, usize, u32);
    cuMemFree_v2(u64);
    cuMemAdvise(u64, usize, i32, i32);
    cuMemPrefetchAsync(u64, usize, i32, Ptr);
    cuMemRangeGetAttribute(Ptr, usize, i32, u64, usize);
    cuMemRangeGetAttributes(*mut Ptr, *mut usize, *mut i32, usize, u64, usize);
    cuModuleLoadData(*mut Ptr, *const c_void);
    cuModuleUnload(Ptr);
    cuModuleGetFunction(*mut Ptr, Ptr, *const c_char);
    cuLaunchKernel(Ptr, u32, u32, u32, u32, u32, u32, u32, Ptr, *mut Ptr, *mut Ptr);
}
