// SPDX-License-Identifier: MIT

//! Telemetry sinks for kernels built without the Linux hwmon subsystem.

use core::ffi::c_void;

#[no_mangle]
extern "C" fn nv_rs_hwmon_init() {}

#[no_mangle]
extern "C" fn nv_rs_hwmon_register_dev(_: *mut c_void, _: u32) -> i32 {
    0
}

#[no_mangle]
extern "C" fn nv_rs_hwmon_unregister_dev(_: *mut c_void) {}

#[no_mangle]
extern "C" fn nv_rs_hwmon_update_sample(_: u32, _: *const c_void) {}

#[no_mangle]
extern "C" fn nv_rs_hwmon_mark_polled(_: u32) {}

#[no_mangle]
extern "C" fn nv_rs_hwmon_update(_: u32, _: u32, _: u32, _: u32, _: u32, _: u32, _: u32, _: u32) {}

#[no_mangle]
extern "C" fn nv_rs_hwmon_set_limits(_: u32, _: u32, _: u32, _: u32) {}
