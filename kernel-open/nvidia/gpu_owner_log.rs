// SPDX-License-Identifier: MIT

//! GPU owner telemetry messages.

use core::ffi::c_void;
use kernel::bindings;

unsafe extern "C" {
    fn nv_rs_pci_device(pci: *mut c_void) -> *mut c_void;
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_gsp_falcon_stop_error(pci: *mut c_void, status: u32) {
    let dev = unsafe { nv_rs_pci_device(pci) };
    if !dev.is_null() {
        unsafe {
            bindings::_dev_err(
                dev.cast(),
                c"GSP Falcon stop failed (NvStatus 0x%08x)\n".as_ptr().cast(),
                status,
            );
        }
    }
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_hbm_clock_log(
    from_khz: u32,
    to_khz: u32,
    from_ndiv: u32,
    to_ndiv: u32,
    lock_us: u32,
) {
    unsafe {
        bindings::_printk(c"\x016nvidia_rs: GV100 HBM2 clock unlocked: %u.%u MHz -> %u.%u MHz (NDIV %u -> %u, locked in %u us)\n".as_ptr().cast(), from_khz / 1000, from_khz % 1000 / 100,
            to_khz / 1000, to_khz % 1000 / 100,
            from_ndiv, to_ndiv, lock_us)
    };
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_hbm_clock_arch_log(
    arch_id: u32,
    from_khz: u32,
    to_khz: u32,
    from_ndiv: u32,
    to_ndiv: u32,
    lock_us: u32,
) {
    let name = match arch_id {
        1 => c"GP100 HBM2",
        3 => c"GA100 HBM2e",
        _ => c"GV100 HBM2",
    };
    unsafe {
        bindings::_printk(c"\x016nvidia_rs: %s clock tuned: %u.%u MHz -> %u.%u MHz (NDIV %u -> %u, locked in %u us)\n".as_ptr().cast(), name.as_ptr(),
            from_khz / 1000, from_khz % 1000 / 100,
            to_khz / 1000, to_khz % 1000 / 100,
            from_ndiv, to_ndiv, lock_us)
    };
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_pmu_power_log(gpu_id: u32, stage: u32, a: u32, b: u32, c: u32) {
    unsafe {
        bindings::_printk(
            c"\x016nvidia_rs: GV100 PMU power gpu=0x%08x stage=%u a=0x%x b=0x%x c=0x%x\n"
                .as_ptr()
                .cast(),
            gpu_id,
            stage,
            a,
            b,
            c,
        )
    };
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_gddr5x_timing_log(
    profile: u32,
    from_t0: u32,
    to_t0: u32,
    from_t1: u32,
    to_t1: u32,
) {
    unsafe {
        bindings::_printk(c"\x016nvidia_rs: Pascal GDDR5X timings applied (profile=%u): t0 %u -> %u, t1 %u -> %u\n".as_ptr().cast(), profile, from_t0, to_t0, from_t1, to_t1)
    };
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_p0_boost_log(gpc_from_khz: u32, gpc_to_khz: u32, xbar_to_khz: u32) {
    unsafe {
        bindings::_printk(
            c"\x016nvidia_rs: GV100 P0 boost active: GPC %u.%u -> %u.%u MHz, XBAR %u.%u MHz\n"
                .as_ptr()
                .cast(),
            gpc_from_khz / 1000,
            gpc_from_khz % 1000 / 100,
            gpc_to_khz / 1000,
            gpc_to_khz % 1000 / 100,
            xbar_to_khz / 1000,
            xbar_to_khz % 1000 / 100,
        )
    };
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_volt_scale_log(
    gpu_id: u32,
    load_st: u32,
    get_st: u32,
    set_st: u32,
    boot_uv: u32,
    target_uv: u32,
    pwm_before: u32,
    pwm_after: u32,
) {
    unsafe {
        bindings::_printk(c"\x016nvidia_rs: GV100 PMU VOLT gpu=0x%08x load=0x%x get=0x%x set=0x%x uv=%u->%u vid0_pwm1=0x%08x->0x%08x\n".as_ptr().cast(), gpu_id, load_st, get_st, set_st, boot_uv, target_uv, pwm_before, pwm_after)
    };
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_pmgr_power_log(
    gpu_id: u32,
    load_st: u32,
    poll_st: u32,
    ch0_mw: u32,
    ch7_mw: u32,
) {
    unsafe {
        bindings::_printk(
            c"\x016nvidia_rs: GV100 PMU PMGR gpu=0x%08x load=0x%x poll=0x%x ch0=%u mW ch7=%u mW\n"
                .as_ptr()
                .cast(),
            gpu_id,
            load_st,
            poll_st,
            ch0_mw,
            ch7_mw,
        )
    };
}

#[cfg(nv_rs_unified)]
pub(crate) fn nv_rs_ada_tpc_unlock_log(
    gpu_id: u32, status: u8, plm: u32, active_tpcs: u32, candidate_tpcs: u32, detail: u32,
) {
    // SAFETY: all arguments are promoted unsigned integers matching printk.
    unsafe {
        bindings::_printk(
            c"\x016nvidia_rs: Ada TPC RECONF gpu=0x%08x status=%u plm=0x%08x active_tpc=%u cand_tpc=%u detail=0x%08x\n".as_ptr().cast(),
            gpu_id, u32::from(status), plm, active_tpcs, candidate_tpcs, detail,
        );
    }
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_ada_tensor_unlock_log(gpu_id: u32, status: u8, plm: u32, ss0: u32, ss1: u32) {
    unsafe {
        bindings::_printk(c"\x016nvidia_rs: Tensor FP32-acc speed-select gpu=0x%08x status=%u plm=0x%08x ss0=0x%08x ss1=0x%08x\n".as_ptr().cast(), gpu_id, u32::from(status), plm, ss0, ss1)
    };
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_nvlink_boot_log(
    gpu_id: u32,
    booted: bool,
    status: u32,
    dlcmd_mask: u32,
    safe_mask: u32,
    cmd0_pll: u32,
    cmd0_phy: u32,
) {
    unsafe {
        bindings::_printk(c"\x016nvidia_rs: GV100 NVLink MINION gpu=0x%08x booted=%u status=0x%08x dlcmd_mask=0x%02x safe_mask=0x%02x pll0=0x%08x phy0=0x%08x\n".as_ptr().cast(), gpu_id, u32::from(booted), status, dlcmd_mask, safe_mask, cmd0_pll, cmd0_phy)
    };
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_nvlink_link_log(
    gpu_a: u32,
    link_a: u32,
    gpu_b: u32,
    link_b: u32,
    state_a: u32,
    state_b: u32,
) {
    unsafe {
        bindings::_printk(c"\x016nvidia_rs: GV100 NVLink ACTIVE gpu=0x%08x:L%u <-> gpu=0x%08x:L%u (state=%u/%u)\n".as_ptr().cast(), gpu_a, link_a, gpu_b, link_b, state_a, state_b)
    };
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_nvlink_hshub_log(
    gpu_id: u32,
    peer_id: u32,
    link_mask: u32,
    cfg0: u32,
    cfg1: u32,
    cfg2: u32,
) {
    unsafe {
        bindings::_printk(c"\x016nvidia_rs: GV100 NVLink HSHUB gpu=0x%08x peer=%u mask=0x%02x cfg0=0x%08x cfg1=0x%08x cfg2=0x%08x\n".as_ptr().cast(), gpu_id, peer_id, link_mask, cfg0, cfg1, cfg2)
    };
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_hbm_clock_backoff_log(
    from_khz: u32,
    to_khz: u32,
    from_ndiv: u32,
    to_ndiv: u32,
    lock_us: u32,
    reason_mask: u32,
) {
    let mut reasons = [0u8; 96];
    let mut used = 0usize;
    for (bit, reason) in [
        (1, c"FBPA DRAM ECC DBE"),
        (2, c"FBPA DRAM ECC SBE"),
        (3, c"CE scrub timeout"),
        (4, c"ECC poison Xid"),
    ] {
        if reason_mask & (1 << bit) != 0 {
            let separator = if used == 0 { c"" } else { c", " };
            let count = unsafe {
                bindings::scnprintf(
                    reasons.as_mut_ptr().add(used).cast(),
                    reasons.len().saturating_sub(used),
                    c"%s%s".as_ptr().cast(),
                    separator.as_ptr(),
                    reason.as_ptr(),
                )
            };
            used = used.wrapping_add(count as usize);
        }
    }
    if used == 0 {
        unsafe {
            bindings::scnprintf(
                reasons.as_mut_ptr().cast(),
                reasons.len(),
                c"unknown (0x%x)".as_ptr().cast(),
                reason_mask,
            );
        }
    }
    unsafe {
        bindings::_printk(
            c"\x014nvidia_rs: GV100 HBM2 adaptive backoff: %u.%u MHz -> %u.%u MHz (NDIV %u -> %u, locked in %u us, reason: %s)\n".as_ptr().cast(),
            from_khz / 1000, from_khz % 1000 / 100, to_khz / 1000, to_khz % 1000 / 100,
            from_ndiv, to_ndiv, lock_us, reasons.as_ptr(),
        );
    }
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_gp100_plan_default_log(_pci: *mut core::ffi::c_void, reason: u32, a: u32, b: u32) {
    unsafe { bindings::_printk(c"\x016nvidia_rs: GP100 plan choice reason=%u a=%u b=%u\n".as_ptr().cast(), reason, a, b) };
}
#[no_mangle]
pub(crate) extern "C" fn nv_rs_gp100_runtime_fallback_log(_pci: *mut core::ffi::c_void, reason: u32, a: u32, b: u32, c: u32, _name: *const u8) {
    unsafe { bindings::_printk(c"\x014nvidia_rs: GP100 runtime fallback reason=%u a=%u b=%u c=%u\n".as_ptr().cast(), reason, a, b, c) };
}
#[no_mangle]
pub(crate) extern "C" fn nv_rs_gp100_pwr_log(_pci: *mut core::ffi::c_void, kind: u32, a: u32, b: u32, c: u32, d: u32, e: u32, f: u32) {
    unsafe { bindings::_printk(c"\x016nvidia_rs: GP100 power kind=%u %u %u %u %u %u %u\n".as_ptr().cast(), kind, a, b, c, d, e, f) };
}
#[no_mangle]
pub(crate) extern "C" fn nv_rs_gp100_pmgr_log(_pci: *mut core::ffi::c_void, kind: u32, a: u32, b: u32, c: u32) {
    unsafe { bindings::_printk(c"\x016nvidia_rs: GP100 PMGR kind=%u a=%u b=%u c=%u\n".as_ptr().cast(), kind, a, b, c) };
}
#[no_mangle]
pub(crate) extern "C" fn nv_rs_gp100_cap_log(_pci: *mut core::ffi::c_void, kind: u32, a: u32, b: u32, c: u32) {
    unsafe { bindings::_printk(c"\x014nvidia_rs: GP100 cap kind=%u a=%u b=%u c=%u\n".as_ptr().cast(), kind, a, b, c) };
}
#[no_mangle]
pub(crate) extern "C" fn nv_rs_gp100_limit_log(_pci: *mut core::ffi::c_void, event: u32, a: u32, b: u32, c: u32) {
    unsafe { bindings::_printk(c"\x014nvidia_rs: GP100 limit event=%u a=%u b=%u c=%u\n".as_ptr().cast(), event, a, b, c) };
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_vram_arena_full_log(_pci: *mut core::ffi::c_void, used_kib: u32, left_kib: u32, request: u32) {
    unsafe { bindings::_printk(c"\x014nvidia_rs: VRAM arena full used=%u KiB left=%u KiB request=%u\n".as_ptr().cast(), used_kib, left_kib, request) };
}
#[no_mangle]
pub(crate) extern "C" fn nv_rs_xid_like_log(_pci: *mut core::ffi::c_void, kind: u32, a: u32, b: u32, c: u32, d: u32, e: u32, f: u32) {
    unsafe { bindings::_printk(c"\x014nvidia_rs: Xid-like kind=%u %x %x %x %x %x %x\n".as_ptr().cast(), kind, a, b, c, d, e, f) };
}

pub(crate) fn legacy_firmware_request_failed(what: &core::ffi::CStr, error: i32) {
    unsafe {
        bindings::_printk(c"\x013nvidia_rs: %s: %d\n".as_ptr().cast(), what.as_ptr(), error);
    }
}

pub(crate) fn nv_rs_hbm_clock_quiesce_abort_log(
    gpu_id: u32, reason: u32, active_ndiv: u32, detail: u32, dbe_urgent: u32, streak: u32,
) {
    let why = match reason {
        1 => c"previous PFIFO scheduler hold still pending",
        2 => c"instability tracking slot busy",
        3 => c"RMAPI lock contended",
        4 => c"NV_PFIFO_SCHED_DISABLE pause failed",
        5 if dbe_urgent != 0 => c"NV_PGRAPH_STATUS did not drain within 250 ms",
        5 => c"NV_PGRAPH_STATUS did not drain within 50 ms",
        6 => c"pre-write quiescence check busy",
        7 => c"NV_PGRAPH_STATUS read failed",
        _ => c"unknown abort reason",
    };
    unsafe {
        bindings::_printk(c"\x014nvidia_rs: GV100 HBM2 active-quiesce backoff deferred (gpu=0x%08x active_ndiv=%u dbe=%u attempt=%u detail=0x%08x: %s)\n".as_ptr().cast(),
            gpu_id, active_ndiv, dbe_urgent, streak, detail, why.as_ptr());
    }
}
