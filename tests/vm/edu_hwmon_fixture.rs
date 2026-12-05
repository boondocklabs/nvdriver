// SPDX-License-Identifier: MIT

//! Deterministic telemetry for the QEMU EDU hwmon checks.

use super::{
    nv_rs_hwmon_init, nv_rs_hwmon_register_dev, nv_rs_hwmon_set_limits, nv_rs_hwmon_unregister_dev,
    nv_rs_hwmon_update, nv_rs_hwmon_update_sample, Metric, Sample, Snapshot, ENODATA, ENODEV,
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

fn verify_cache() -> bool {
    use Metric::{Power, Temperature, TemperatureMax, Voltage};
    let mut state = Snapshot::EMPTY;
    let partial = Sample {
        valid_mask: Voltage.bit(),
        volt_mv: 1010,
        ..Sample::default()
    };
    let mirror_temp = Sample {
        valid_mask: Temperature.bit(),
        temp_mc: 47000,
        ..Sample::default()
    };
    let reading = Sample {
        valid_mask: Temperature.bit() | TemperatureMax.bit() | Power.bit(),
        temp_mc: 48000,
        temp_max_mc: 83000,
        power_uw: 52_000_000,
        ..Sample::default()
    };
    let before = state.publications;
    state.publish(&mirror_temp, 100);
    state.finish_poll(0, &reading, before, 100);
    if state.value(Temperature, 100, 20) != Ok(47000)
        || state.value(Power, 100, 20) != Ok(52_000_000)
        || state.value(TemperatureMax, 100, 20) != Ok(83000)
    {
        return false;
    }

    state.publish(&partial, 119);
    if state.value(Temperature, 120, 20) != Err(ENODATA)
        || state.value(Voltage, 120, 20) != Ok(1010)
        || state.value(Temperature, 100, 20) != Err(ENODATA)
    {
        return false;
    }

    state.publish(&mirror_temp, 125);
    state.finish_poll(ENODEV, &reading, state.publications, 126);
    if state.value(Temperature, 127, 20) != Ok(47000) || state.value(Power, 127, 20) != Err(ENODATA)
    {
        return false;
    }

    let before = state.publications;
    state.publish(&mirror_temp, 130);
    state.finish_poll(-(bindings::EIO as i32), &reading, before, 130);
    if state.value(Temperature, 131, 20) != Ok(47000)
        || state.value(Voltage, 131, 20) != Err(ENODATA)
        || state.value(Power, 131, 20) != Err(ENODATA)
        || state.value(TemperatureMax, 131, 20) != Ok(83000)
    {
        return false;
    }

    state.finish_poll(0, &reading, state.publications, 132);
    if state.value(Temperature, 132, 20) != Ok(48000) {
        return false;
    }
    state.finish_poll(0, &partial, state.publications, 133);
    state.value(Temperature, 133, 20) == Err(ENODATA)
        && state.value(TemperatureMax, 133, 20) == Ok(83000)
        && state.value(Voltage, 133, 20) == Ok(1010)
}

#[no_mangle]
extern "C" fn vm_hwmon_start(device: *mut c_void, gpu_id: u32) -> i32 {
    if !verify_cache() {
        return -(bindings::EINVAL as i32);
    }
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
