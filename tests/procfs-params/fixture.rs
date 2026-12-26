// SPDX-License-Identifier: MIT
use core::{ffi::{c_char, c_void}, ptr};
use gpu_owner_native::params::*;
type SeqFile = c_void;

mod bindings {
    use super::*;
    unsafe extern "C" { pub fn printf(fmt: *const c_char, ...) -> i32; }
    pub unsafe fn __seq_puts(_: *mut SeqFile, text: *const c_char) {
        unsafe { printf(c"%s".as_ptr(), text) };
    }
}
fn option() -> String { std::env::args().nth(1).unwrap() }
fn arg(index: usize, radix: u32) -> u32 {
    u32::from_str_radix(&std::env::args().nth(index).unwrap(), radix).unwrap()
}
mod gpu_owner_native {
    pub mod params {
        use super::super::*;
        pub fn nv_rs_dev_uid() -> u32 {
            match option().as_str() {
                "devnode-mode" => arg(3, 10),
                "device-file-options" => 1000,
                _ => 0,
            }
        }
        pub fn nv_rs_dev_gid() -> u32 {
            match option().as_str() {
                "devnode-mode" => arg(4, 10),
                "device-file-options" => 44,
                _ => 0,
            }
        }
        pub fn nv_rs_dev_mode() -> u32 {
            match option().as_str() {
                "devnode-mode" => arg(2, 8),
                "device-file-options" => 0o7660,
                "device-file-zero" => 0,
                _ => 0o666,
            }
        }
        pub fn p2p_topology() -> u32 { u32::from(option() == "options") }
        pub fn ro_mode() -> u32 { u32::from(option() == "options") }
        pub fn nv_rs_nvlink_enabled() -> bool { option() != "options" }
    }
}
mod rmapi_ioctl_native {
    pub fn active_driver_version() -> [u8; 64] {
        let mut out = [0; 64];
        let mode = super::option();
        let major = mode.strip_prefix("stock-options-").unwrap_or("580");
        out[..3].copy_from_slice(major.as_bytes());
        out[3] = b'.';
        out
    }
}
mod pci_adapter_native {
    pub fn resize_enabled() -> bool { super::option() == "default" }
}
unsafe fn nv_rs_unpriv_profiling() -> bool { option() == "default" }
unsafe fn nv_rs_ga10x_gsp_enabled() -> bool { true }
unsafe fn nv_rs_registry_msi_options(global: *mut *const c_char, local: *mut *const c_char) -> u32 {
    if option() == "options" {
        unsafe {
            *global = c"RMForceP2PType=2;RmLogonRC=0".as_ptr();
            *local = c"pci=0000:01:00.0;EnableMSI=0".as_ptr();
        }
        0
    } else { 1 }
}
fn main() {
    unsafe {
        match option().as_str() {
            "devnode-mode" => println!("0{:o}", initial_mode()),
            "warnings-readme" => { show_warnings(ptr::null_mut(), ptr::null_mut()); }
            "patches-readme" => { show_patches(ptr::null_mut(), ptr::null_mut()); }
            _ => { show_params(ptr::null_mut(), ptr::null_mut()); }
        }
    }
}
