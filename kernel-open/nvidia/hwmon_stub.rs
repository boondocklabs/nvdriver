// SPDX-License-Identifier: MIT

//! Telemetry sinks for kernels built without the Linux hwmon subsystem.

use core::ffi::c_void;
#[cfg(nv_rs_unified)]
type Sample = crate::nv_rs_core::gpu::hwmon_telemetry::HwmonSample;
#[cfg(not(nv_rs_unified))]
type Sample = c_void;

#[no_mangle]
pub(crate) extern "C" fn nv_rs_hwmon_init() {}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_hwmon_register_dev(_: *mut c_void, _: u32) -> i32 {
    0
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_hwmon_unregister_dev(_: *mut c_void) {}

#[cfg(nv_rs_unified)]
pub(crate) fn publish_sample(_: u32, _: &Sample) {}

#[cfg(not(nv_rs_unified))]
#[no_mangle]
pub(crate) extern "C" fn nv_rs_hwmon_update_sample(_: u32, _: *const Sample) {}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_hwmon_mark_polled(_: u32) {}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_hwmon_update(_: u32, _: u32, _: u32, _: u32, _: u32, _: u32, _: u32, _: u32) {}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_hwmon_set_limits(_: u32, _: u32, _: u32, _: u32) {}

pub(crate) fn bound_source(_: u32) -> u8 { 0 }
pub(crate) fn poll_ms() -> u32 { 0 }
pub(crate) fn pins_mode() -> u32 { 0 }

pub(crate) fn invalidate_mem_clock(_: u32) {}
pub(crate) fn invalidate_voltage(_: u32) {}

pub(crate) fn update_fan(_: u32, _: Option<u32>, _: Option<u32>) {}

pub(crate) fn invalidate_temp_limits(_: u32) {}
pub(crate) fn worker_session_open(_: *mut kernel::bindings::device) {}
pub(crate) fn worker_stop(_: *mut kernel::bindings::device) {}
pub(crate) fn worker_ready(_: *mut kernel::bindings::device) {}
#[cfg(nv_rs_unified)]
pub(crate) fn nv_rs_hwmon_publish_gv100_thermal_limits(_: *mut c_void, _: i32, _: i32, _: bool) {}
#[cfg(nv_rs_unified)]
pub(crate) fn nv_rs_hwmon_worker_begin(_: u32, _: crate::pmu_bringup::HwmonChannel) -> u64 { 0 }
#[cfg(nv_rs_unified)]
pub(crate) fn nv_rs_hwmon_worker_update(_: u32, _: crate::pmu_bringup::HwmonChannel, _: u64, _: u64, _: bool, _: i64) {}
