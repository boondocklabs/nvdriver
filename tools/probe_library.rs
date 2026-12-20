// SPDX-License-Identifier: MIT
//! Dynamic library loading shared by standalone driver probes.

use std::{
    ffi::{c_char, c_int, c_void, CStr},
    ptr::NonNull,
};

#[link(name = "dl")]
unsafe extern "C" {
    fn dlopen(name: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
    fn dlerror() -> *const c_char;
    #[allow(dead_code)]
    fn dlclose(handle: *mut c_void) -> c_int;
}

pub struct Library(NonNull<c_void>);

impl Library {
    /// Accept runtime-only CUDA installations without unversioned SDK symlinks.
    #[allow(dead_code)]
    pub fn cuda_runtime(name: &CStr) -> Result<Self, String> {
        let alternatives: &[&CStr] = match name.to_bytes() {
            b"libcublas.so.11" => &[c"libcublas.so.12", c"libcublas.so.13"],
            b"libcufft.so.10" => &[c"libcufft.so.11", c"libcufft.so.12"],
            b"libnvrtc.so.11.2" => &[c"libnvrtc.so.12", c"libnvrtc.so.13"],
            _ => &[],
        };
        let mut result = Self::open_path(name, false);
        for &path in alternatives {
            if result.is_ok() { break; }
            result = Self::open_path(path, false);
        }
        result
    }

    pub fn open_path(path: &CStr, global: bool) -> Result<Self, String> {
        // Callers keep the handle open while using the CUDA entry points.
        const RTLD_NOW: c_int = 2;
        const RTLD_GLOBAL: c_int = 0x100;
        let flags = RTLD_NOW | if global { RTLD_GLOBAL } else { 0 };
        let handle = unsafe { dlopen(path.as_ptr(), flags) };
        NonNull::new(handle).map(Self).ok_or_else(|| {
            let error = unsafe { dlerror() };
            if error.is_null() {
                format!("unable to load {}", path.to_string_lossy())
            } else {
                unsafe { CStr::from_ptr(error) }.to_string_lossy().into_owned()
            }
        })
    }

    pub fn symbol(&self, name: &CStr) -> Result<NonNull<c_void>, String> {
        NonNull::new(unsafe { dlsym(self.0.as_ptr(), name.as_ptr()) })
            .ok_or_else(|| format!("missing symbol: {}", name.to_string_lossy()))
    }

    /// All function pointers obtained through this loader must be unused after closing it.
    #[allow(dead_code)]
    pub unsafe fn close(self) {
        unsafe { dlclose(self.0.as_ptr()) };
    }
}
