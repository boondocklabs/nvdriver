// SPDX-License-Identifier: MIT

//! Deterministic telemetry for the QEMU EDU hwmon checks.

use super::{
    nv_rs_hwmon_init, nv_rs_hwmon_register_dev, nv_rs_hwmon_set_limits, nv_rs_hwmon_unregister_dev,
    nv_rs_hwmon_update, nv_rs_hwmon_update_sample, Metric, Sample,
};
use core::{
    ffi::c_void,
    sync::atomic::{AtomicU32, Ordering},
};
use kernel::bindings;

static POLLS: AtomicU32 = AtomicU32::new(0);

#[no_mangle]
unsafe extern "C" fn nv_rs_ga10x_hwmon_poll(gpu_id: u32, out: *mut Sample) -> i32 {
    let first = POLLS.fetch_add(1, Ordering::Relaxed) == 0;
    if first {
        // A newer mirror arrives during the stale poll.
        let mirror = Sample {
            valid_mask: Metric::Temperature.bit() | Metric::Pstate.bit(),
            temp_mc: 47000,
            pstate: 2,
            ..Sample::default()
        };
        unsafe { nv_rs_hwmon_update_sample(gpu_id, &mirror) };
    }
    unsafe {
        (&raw mut (*out).valid_mask).write(Metric::Temperature.bit() | Metric::Power.bit());
        (&raw mut (*out).temp_mc).write(if first { 46000 } else { 48000 });
        (&raw mut (*out).power_uw).write(52000000);
    }
    0
}

#[no_mangle]
extern "C" fn vm_hwmon_start(device: *mut c_void, gpu_id: u32) -> i32 {
    nv_rs_hwmon_init();
    let status = nv_rs_hwmon_register_dev(device, gpu_id);
    if status != 0 {
        return status;
    }
    if nv_rs_hwmon_register_dev(device, gpu_id) != -(bindings::EEXIST as i32) {
        nv_rs_hwmon_unregister_dev(device);
        return -(bindings::EINVAL as i32);
    }
    nv_rs_hwmon_update(gpu_id, 0, 0, 1020000, 1500, 2000, 150, 2);
    nv_rs_hwmon_set_limits(gpu_id, 125000, 83, 96);
    0
}
