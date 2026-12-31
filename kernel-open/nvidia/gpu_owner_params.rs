// SPDX-License-Identifier: MIT

//! Load-time and live GPU owner parameters, with their Linux sysfs ABI.

use core::{
    mem::MaybeUninit,
    ptr,
    sync::atomic::{AtomicU32, Ordering},
};
use kernel::{bindings, ffi::c_char, module_param::KernelParam};

macro_rules! metadata {
    ($id:ident, $key:literal, $name:literal, $value:literal) => {
        #[used(compiler)]
        #[link_section = ".modinfo"]
        static $id: [u8; concat!($key, $name, ":", $value, "\0").len()] = unsafe {
            *concat!($key, $name, ":", $value, "\0")
                .as_bytes()
                .as_ptr()
                .cast()
        };
    };
}

macro_rules! parameter {
    ($name:literal, $mode:expr, $ops:expr, $argument:expr, $desc:literal $(, $type:literal)?) => {
        const _: () = {
            #[used(compiler)]
            #[link_section = "__param"]
            static PARAM: KernelParam = KernelParam::new(bindings::kernel_param {
                name: concat!($name, "\0").as_ptr().cast(),
                mod_: &raw mut bindings::__this_module,
                ops: $ops,
                perm: $mode,
                level: -1,
                flags: 0,
                __bindgen_anon_1: bindings::kernel_param__bindgen_ty_1 { arg: $argument },
            });
            $(metadata!(TYPE, "parmtype=", $name, $type);)?
            metadata!(DESC, "parm=", $name, $desc);
        };
    };
}

macro_rules! scalar {
    ($storage:ident, $get:ident, $name:literal, $ty:ty, $type:literal, $ops:ident,
     $default:expr, $mode:expr, $desc:literal) => {
        static mut $storage: $ty = $default;
        parameter!(
            $name,
            $mode,
            &raw const bindings::$ops,
            (&raw mut $storage).cast(),
            $desc,
            $type
        );

        #[cfg(not(nv_rs_unified))]
        #[no_mangle]
        pub(crate) extern "C" fn $get() -> $ty {
            unsafe { ptr::read_volatile(&raw const $storage) }
        }

        #[cfg(nv_rs_unified)]
        pub(crate) fn $get() -> $ty {
            unsafe { ptr::read_volatile(&raw const $storage) }
        }
    };
}

unsafe fn copy_map(map: *const u8, output: *mut u8, capacity: usize, writable: bool) -> usize {
    if output.is_null() || capacity == 0 {
        return 0;
    }
    if writable {
        unsafe { bindings::kernel_param_lock(&raw mut bindings::__this_module) };
    }
    let count = unsafe { bindings::strnlen(map.cast(), 256) }.min(capacity);
    for index in 0..count {
        // The caller owns output; copy only the bytes before the NUL, as in
        // the existing map ABI. The parameter mutex covers mutable strings.
        unsafe { output.add(index).write_volatile(map.add(index).read()) };
    }
    if writable {
        unsafe { bindings::kernel_param_unlock(&raw mut bindings::__this_module) };
    }
    count
}

macro_rules! map {
    ($storage:ident, $param:ident, $get:ident, $name:literal, $mode:expr, $ops:expr, $desc:literal $(, $type:literal)?) => {
        static mut $storage: [u8; 256] = [0; 256];
        static mut $param: bindings::kparam_string = bindings::kparam_string {
            maxlen: 256,
            string: (&raw mut $storage).cast(),
        };
        parameter!(
            $name,
            $mode,
            $ops,
            (&raw mut $param).cast(),
            $desc $(, $type)?
        );

        #[no_mangle]
        pub(crate) unsafe extern "C" fn $get(out: *mut u8, cap: usize) -> usize {
            unsafe { copy_map((&raw const $storage).cast(), out, cap, $mode & 0o200 != 0) }
        }
    };
}

static HBM_GENERATION: AtomicU32 = AtomicU32::new(0);
static HBM_MAP_GENERATION: AtomicU32 = AtomicU32::new(0);

unsafe extern "C" fn set_hbm(value: *const c_char, param: *const bindings::kernel_param) -> i32 {
    let rc = unsafe { bindings::param_set_uint(value, param) };
    if rc == 0 {
        HBM_GENERATION.fetch_add(1, Ordering::Release);
    }
    rc
}

unsafe extern "C" fn set_hbm_map(
    value: *const c_char,
    param: *const bindings::kernel_param,
) -> i32 {
    let rc = unsafe { bindings::param_set_copystring(value, param) };
    if rc == 0 {
        HBM_MAP_GENERATION.fetch_add(1, Ordering::Release);
    }
    rc
}

static HBM_OPS: bindings::kernel_param_ops = bindings::kernel_param_ops {
    set: Some(set_hbm),
    get: Some(bindings::param_get_uint),
    ..unsafe { MaybeUninit::zeroed().assume_init() }
};

static HBM_MAP_OPS: bindings::kernel_param_ops = bindings::kernel_param_ops {
    set: Some(set_hbm_map),
    get: Some(bindings::param_get_string),
    ..unsafe { MaybeUninit::zeroed().assume_init() }
};

#[no_mangle]
pub(crate) extern "C" fn nv_rs_v100_hbm_ndiv_gen() -> u32 {
    HBM_GENERATION.load(Ordering::Acquire)
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_v100_hbm_ndiv_map_gen() -> u32 {
    HBM_MAP_GENERATION.load(Ordering::Acquire)
}

scalar!(
    HARDWARE_INVENTORY,
    nv_rs_hardware_inventory,
    "hardware_inventory",
    bool,
    "bool",
    param_ops_bool,
    false,
    0o400,
    "Log a read-only register inventory at first open"
);

scalar!(RTD3_ENABLE, rtd3_enabled, "rtd3_enable", bool, "bool", param_ops_bool, false, 0o444,
    "Allow runtime suspend after the last client closes");
scalar!(RTD3_DELAY, rtd3_delay, "rtd3_delay_ms", u32, "uint", param_ops_uint, 500, 0o444,
    "Idle delay in milliseconds before runtime suspend");

static mut OPEN_TRACE: bool = false;
parameter!(
    "open_trace",
    0o644,
    &raw const bindings::param_ops_bool,
    (&raw mut OPEN_TRACE).cast(),
    "Print first-open path trace notes for bring-up diagnostics (default: 0)",
    "bool"
);

#[no_mangle]
pub(crate) extern "C" fn nv_rs_open_trace_enabled() -> i32 {
    i32::from(unsafe { ptr::read_volatile(&raw const OPEN_TRACE) })
}

scalar!(DEV_UID, nv_rs_dev_uid, "NVreg_DeviceFileUID", u32, "uint", param_ops_uint, 0, 0o444, "Device node owner for udev");
scalar!(DEV_GID, nv_rs_dev_gid, "NVreg_DeviceFileGID", u32, "uint", param_ops_uint, 0, 0o444, "Device node group for udev");
scalar!(DEV_MODE, nv_rs_dev_mode, "NVreg_DeviceFileMode", u32, "uint", param_ops_uint, 0o666, 0o444, "Device node permissions");

#[cfg(nv_rs_unified)]
pub(crate) fn initial_mode() -> u16 {
    let mode = (nv_rs_dev_mode() & 0o666) as u16;
    if mode == 0 || nv_rs_dev_uid() != 0 || nv_rs_dev_gid() != 0 {
        0o600
    } else {
        mode
    }
}

scalar!(BRINGUP, nv_rs_bringup_level, "bringup", u32, "uint", param_ops_uint, 0, 0o400, "Faithful first-open stage bring-up bound (stage::pre_init -> stage::init -> stage::load): 0 software-only gate (no register writes), 1 MC engine enable, 2 adds timer init, 3 pre-stage engine reset first, 4 adds BAR2 setup, 5 adds NVDEC HS Falcon run + reset, 6 adds PFIFO host load + unload, 7 adds Graphics InitLocked/StateLoad/StateUnload with BAR2 bound, 8 adds OBJACR Load/Unload on SEC2/PMU, 9 adds LS PMU/SEC2/FECS/GPCCS + golden GR context + reverse-order unload");

scalar!(BRINGUP_BAR1, nv_rs_bringup_bar1, "bringup_bar1", bool, "bool", param_ops_bool, false, 0o400, "With bringup >= 4: during first-open stage::load while BAR2 is bound, run BAR1 KernelBus PostLoad setup, proof mapping, and unbind (notes 4231xxxx). Off: levels 1 to 9 make no BAR1 access");

scalar!(GTT, gtt, "gtt", bool, "bool", param_ops_bool, false, 0o444, "Allow eligible allocations to spill to DMA-mapped system pages");
scalar!(GTT_SIZE, gtt_size, "NVreg_GTTsize", u32, "uint", param_ops_uint, 0, 0o444, "GTT budget in MiB, zero uses the system allocation limits");
scalar!(GTT_EVICT, gtt_evict, "gtt_evict", bool, "bool", param_ops_bool, false, 0o444, "Allow experimental eviction of unmapped VRAM with gtt");
scalar!(GTT_MAPPED, gtt_evict_mapped, "gtt_evict_mapped", bool, "bool", param_ops_bool, false, 0o444, "Allow experimental migration of idle CUDA mappings with gtt_evict");
scalar!(RUNTIME_ENGINES, nv_rs_runtime_engines, "runtime_engines", bool, "bool", param_ops_bool, !cfg!(nv_rs_owner_edu), 0o400, "Run faithful first-open stages through Level 9 + BAR1 and keep engines live across RM API / UVM sessions (default: 1); tears down on remove");

scalar!(COMPLETION_HARDIRQ, nv_rs_completion_hardirq, "completion_hardirq", bool, "bool", param_ops_bool, true, 0o400, "Use hard IRQ delivery for eligible GSP GR0 completions (0=threaded)");
scalar!(COMPLETION_COALESCE_NS, nv_rs_completion_coalesce_ns, "completion_coalesce_ns", u32, "uint", param_ops_uint, 3_000, 0o400, "Hard IRQ completion wake delay in ns (default=3000, 0=immediate, max=10000)");


scalar!(
    UVM_PMA_WINDOW,
    nv_rs_uvm_pma_window_enabled,
    "uvm_pma_window",
    bool,
    "bool",
    param_ops_bool,
    false,
    0o444,
    "Carve a separate PMA window for the UVM compatibility bridge on legacy GPUs"
);

scalar!(
    LIVE_PCI_IRQ,
    nv_rs_live_pci_irq,
    "live_pci_irq",
    bool,
    "bool",
    param_ops_bool,
    true,
    0o444,
    "Storm-guarded PCI IRQ arming in LiveEngine (default on; pass 0 to disable)"
);

#[cfg(nv_rs_unified)]
static mut S2IDLE_KEEP_GPU: i32 = 0;
#[cfg(nv_rs_unified)]
parameter!(
    "s2idle_keep_gpu", 0o644, &raw const bindings::param_ops_int, (&raw mut S2IDLE_KEEP_GPU).cast(),
    "Keep GPU power during suspend-to-idle (0 off, 1 for CUDA users on AC, 2 always and refuse S3)", "int"
);
#[cfg(nv_rs_unified)]
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub(crate) enum SleepSave {
    Off = 0,
    Cuda = 1,
    All = 2,
}

#[cfg(nv_rs_unified)]
static mut SLEEP_SAVE_VRAM: SleepSave = SleepSave::Off;

#[cfg(nv_rs_unified)]
unsafe extern "C" fn set_sleep_save_vram(value: *const c_char, param: *const bindings::kernel_param) -> i32 {
    let mode = if value.is_null() {
        SleepSave::Cuda
    } else {
        // SAFETY: the Linux module parameter callback supplies a NUL-terminated value.
        let bytes = unsafe { core::ffi::CStr::from_ptr(value.cast()) }.to_bytes();
        if bytes.first().is_some_and(u8::is_ascii_digit) {
            // Old bool settings such as "02" must never enable a broader mode.
            match bytes.strip_suffix(b"\n").unwrap_or(bytes) {
                [b'0'] => SleepSave::Off,
                [b'1'] => SleepSave::Cuda,
                [b'2'] => SleepSave::All,
                _ => return -(bindings::EINVAL as i32),
            }
        } else {
            let mut on = false;
            // SAFETY: make a local parameter descriptor so the Linux bool
            // parser can update only the temporary, never the enum storage.
            let mut local = unsafe { param.read() };
            local.__bindgen_anon_1.arg = (&raw mut on).cast();
            // SAFETY: the parameter and temporary stay live through the callback.
            let rc = unsafe { bindings::param_set_bool(value, &local) };
            if rc != 0 {
                return rc;
            }
            if on { SleepSave::Cuda } else { SleepSave::Off }
        }
    };
    // SAFETY: this parameter's sole writer runs under the module parameter lock.
    unsafe { ptr::write(&raw mut SLEEP_SAVE_VRAM, mode) };
    0
}

#[cfg(nv_rs_unified)]
static SLEEP_SAVE_OPS: bindings::kernel_param_ops = bindings::kernel_param_ops {
    flags: bindings::KERNEL_PARAM_OPS_FL_NOARG,
    set: Some(set_sleep_save_vram),
    get: Some(bindings::param_get_int),
    free: None,
};

#[cfg(nv_rs_unified)]
parameter!(
    "sleep_save_vram", 0o644, &raw const SLEEP_SAVE_OPS, (&raw mut SLEEP_SAVE_VRAM).cast(),
    "Save video memory and GSP state during suspend and hibernation (0 off, 1 for CUDA users, 2 for any user, GB20x with 580 or AD10x with 615, experimental)", "int"
);

#[cfg(all(nv_rs_unified, CONFIG_PM))]
pub(crate) fn s2idle_keep_gpu() -> i32 {
    // SAFETY: the parameter lock serializes sysfs writes.
    unsafe {
        bindings::kernel_param_lock(&raw mut bindings::__this_module);
        let keep = ptr::read(&raw const S2IDLE_KEEP_GPU);
        bindings::kernel_param_unlock(&raw mut bindings::__this_module);
        keep
    }
}

#[cfg(all(nv_rs_unified, CONFIG_PM))]
pub(crate) fn sleep_save_vram() -> SleepSave {
    // SAFETY: the parameter lock serializes sysfs writes.
    unsafe {
        bindings::kernel_param_lock(&raw mut bindings::__this_module);
        let save = ptr::read(&raw const SLEEP_SAVE_VRAM);
        bindings::kernel_param_unlock(&raw mut bindings::__this_module);
        save
    }
}

#[cfg(nv_rs_unified)]
static mut GSP_SLEEP_SELFTEST: bool = false;
#[cfg(nv_rs_unified)]
parameter!(
    "gsp_sleep_selftest", 0o444, &raw const bindings::param_ops_bool, (&raw mut GSP_SLEEP_SELFTEST).cast(),
    "After boot, save and resume GSP-RM for a development self-test (Turing/GB20x on 580, Turing/GA10x/AD10x on 615 or 620, default off)", "bool"
);
#[cfg(nv_rs_unified)]
pub(crate) fn gsp_sleep_selftest() -> bool {
    // SAFETY: The parameter is immutable after module initialization.
    unsafe { ptr::read_volatile(&raw const GSP_SLEEP_SELFTEST) }
}

scalar!(
    GP100_COLD_POST,
    nv_rs_gp100_cold_post,
    "gp100_cold_post",
    bool,
    "bool",
    param_ops_bool,
    false,
    0o400,
    "Opt-in cold GP100 VBIOS DEVINIT before VRAM discovery (default off; one attempt per device)"
);
#[cfg(nv_rs_unified)]
static mut RI_INFOROM: bool = true;
#[cfg(nv_rs_unified)]
parameter!(
    "ri_inforom", 0o444, &raw const bindings::param_ops_bool, (&raw mut RI_INFOROM).cast(),
    "Mount the VBIOS RI InfoROM on Pascal except P100 PCIe 16 GB (default true)", "bool"
);

#[cfg(nv_rs_unified)]
pub(crate) fn ri_inforom() -> bool {
    // SAFETY: the parameter is read-only after module initialization.
    unsafe { ptr::read_volatile(&raw const RI_INFOROM) }
}

scalar!(PASCAL_TLB_ACK, nv_rs_pascal_tlb_ack, "pascal_tlb_ack", u32, "uint", param_ops_uint, 1, 0o400, "Pascal MMU TLB invalidate: wait for PRI FIFO room and empty acknowledgement (default 1); 0 uses legacy idle-MMU timeout behavior");

scalar!(GP100_SIGNED_GR, nv_rs_gp100_signed_gr, "gp100_signed_gr", bool, "bool", param_ops_bool, false, 0o400,
    "Verify the 580.178.04 graphics firmware on Tesla P100 PCIe 16 GB before normal startup (default off)");
scalar!(GP102_EVENTS, nv_rs_gp102_events, "gp102_events", u32, "uint", param_ops_uint, 3, 0o444,
    "GP102 MSI runtime interrupts (1 non-stall RM events, 2 PGRAPH stalls, default 3)");
scalar!(
    GP100_COLD_FB,
    nv_rs_gp100_cold_fb,
    "gp100_cold_fb",
    u32,
    "uint",
    param_ops_uint,
    7,
    0o400,
    "P100 FBPA groups after cold POST on 10de:15f8 (1, 2, 4, default 7, 0 disables, 0x80 reads only)"
);
scalar!(
    GP100_GATING,
    nv_rs_gp100_gating,
    "gp100_gating",
    u32,
    "uint",
    param_ops_uint,
    0,
    0o400,
    "GP100 runtime parameter"
);
scalar!(
    GM107_ELCG,
    nv_rs_gm107_elcg,
    "gm107_elcg",
    u32,
    "uint",
    param_ops_uint,
    0,
    0o444,
    "GM107 engine-level clock gating (0=off, 1=enable all 24 slots, 2=stock, 3=init only)"
);
scalar!(
    LOCK_PARK,
    nv_rs_rmapi_lock_park_enabled,
    "lock_park",
    bool,
    "bool",
    param_ops_bool,
    false,
    0o644,
    "Allow other RM calls while GSP-RM answers control 0x2080a0d1 (default off)"
);
scalar!(
    GM107_CG,
    nv_rs_gm107_cg,
    "gm107_cg",
    u32,
    "uint",
    param_ops_uint,
    0,
    0o444,
    "GM107 clock gating (0=off, 1=BLCG, 2=active-core BLCG+SLCG, 3=all powered, restored on teardown)"
);
scalar!(
    GP100_EVENTS,
    nv_rs_gp100_events,
    "gp100_events",
    u32,
    "uint",
    param_ops_uint,
    3,
    0o400,
    "GP100 runtime parameter"
);
scalar!(
    GP100_PMU_RTOS,
    nv_rs_gp100_pmu_rtos,
    "gp100_pmu_rtos",
    u32,
    "uint",
    param_ops_uint,
    u32::MAX,
    0o400,
    "GP100 runtime parameter"
);
scalar!(
    GP100_PMU_QUERY,
    nv_rs_gp100_pmu_query,
    "gp100_pmu_query",
    u32,
    "uint",
    param_ops_uint,
    0,
    0o400,
    "GP100 runtime parameter"
);
scalar!(
    GP100_PMU_STEP,
    nv_rs_gp100_pmu_step,
    "gp100_pmu_step",
    u32,
    "uint",
    param_ops_uint,
    u32::MAX,
    0o400,
    "GP100 runtime parameter"
);
scalar!(
    GP100_PMU_POINT,
    nv_rs_gp100_pmu_point,
    "gp100_pmu_point",
    u32,
    "uint",
    param_ops_uint,
    0,
    0o400,
    "GP100 runtime parameter"
);
scalar!(
    GP100_PMU_HOLD_S,
    nv_rs_gp100_pmu_hold_s,
    "gp100_pmu_hold_s",
    u32,
    "uint",
    param_ops_uint,
    90,
    0o400,
    "GP100 runtime parameter"
);
scalar!(
    GP100_PMU_IDLE_S,
    nv_rs_gp100_pmu_idle_s,
    "gp100_pmu_idle_s",
    u32,
    "uint",
    param_ops_uint,
    4,
    0o400,
    "GP100 quiet seconds before idle clocks (0 disables dynamic idle)"
);
scalar!(
    GP100_PWR_SENSOR,
    nv_rs_gp100_pwr_sensor,
    "gp100_pwr_sensor",
    u32,
    "uint",
    param_ops_uint,
    0,
    0o400,
    "GP100 runtime parameter"
);
scalar!(
    GP100_PMGR,
    nv_rs_gp100_pmgr,
    "gp100_pmgr",
    u32,
    "uint",
    param_ops_uint,
    1,
    0o400,
    "GP100 runtime parameter"
);
scalar!(
    GP100_PWR_CAP,
    nv_rs_gp100_pwr_cap,
    "gp100_pwr_cap",
    u32,
    "uint",
    param_ops_uint,
    0,
    0o400,
    "GP100 runtime parameter"
);
scalar!(
    GP100_UTIL,
    nv_rs_gp100_util,
    "gp100_util",
    u32,
    "uint",
    param_ops_uint,
    0,
    0o400,
    "GP100 runtime parameter"
);
scalar!(
    GP100_PMU_MARGIN,
    nv_rs_gp100_pmu_margin,
    "gp100_pmu_margin",
    u32,
    "uint",
    param_ops_uint,
    0,
    0o400,
    "GP100 runtime parameter"
);
scalar!(
    GP100_PMU_PERF,
    nv_rs_gp100_pmu_perf,
    "gp100_pmu_perf",
    u32,
    "uint",
    param_ops_uint,
    u32::MAX,
    0o400,
    "GP100 runtime parameter"
);
scalar!(
    GP100_PMU_PLAN_TOP,
    nv_rs_gp100_pmu_plan_top,
    "gp100_pmu_plan_top",
    u32,
    "uint",
    param_ops_uint,
    0,
    0o400,
    "GP100 runtime parameter"
);
scalar!(
    GP100_PMU_SAMPLE,
    nv_rs_gp100_pmu_sample,
    "gp100_pmu_sample",
    u32,
    "uint",
    param_ops_uint,
    1,
    0o400,
    "GP100 runtime parameter"
);
scalar!(
    GP100_PMU_CTRL,
    nv_rs_gp100_pmu_ctrl,
    "gp100_pmu_ctrl",
    u32,
    "uint",
    param_ops_uint,
    1,
    0o400,
    "GP100 PMU frequency feedback (0 off, 1 on)"
);
scalar!(
    GP100_PMU_HUB,
    nv_rs_gp100_pmu_hub,
    "gp100_pmu_hub",
    u32,
    "uint",
    param_ops_uint,
    u32::MAX,
    0o400,
    "GP100 runtime parameter"
);
scalar!(
    GP100_PMU_GUARD_TEST,
    nv_rs_gp100_pmu_guard_test,
    "gp100_pmu_guard_test",
    u32,
    "uint",
    param_ops_uint,
    0,
    0o400,
    "GP100 runtime parameter"
);
scalar!(
    GP100_PMU_GUARD_TEST_RAIL,
    nv_rs_gp100_pmu_guard_test_rail,
    "gp100_pmu_guard_test_rail",
    u32,
    "uint",
    param_ops_uint,
    0,
    0o400,
    "GP100 runtime parameter"
);
scalar!(
    GP100_PMU_PWM_CAP,
    nv_rs_gp100_pmu_pwm_cap,
    "gp100_pmu_pwm_cap",
    u32,
    "uint",
    param_ops_uint,
    0,
    0o400,
    "GP100 runtime parameter"
);
scalar!(
    GP100_PMU_VID_FLOOR,
    nv_rs_gp100_pmu_vid_floor,
    "gp100_pmu_vid_floor",
    u32,
    "uint",
    param_ops_uint,
    0,
    0o400,
    "GP100 runtime parameter"
);

scalar!(P100_HBM_NDIV, nv_rs_p100_hbm_ndiv, "p100_hbm_ndiv", u32, "uint", param_ops_uint, 0, 0o644, "Opt-in GP100 (Tesla P100 / CMP 100-100) HBM2 PLL NDIV target (default 0=stock 715.5MHz; range 45..66 at 13.5MHz/step; restored on teardown, #1 #170)");

scalar!(GA100_HBM_NDIV, nv_rs_ga100_hbm_ndiv, "ga100_hbm_ndiv", u32, "uint", param_ops_uint, 0, 0o644, "Opt-in GA100 (A100 / CMP 170HX) HBM2e PLL NDIV target (default 0=leave the device clock unchanged; requires unlocked PLM WRITE_L0; range 30..80 at 27MHz/step; restored on teardown, #170)");

scalar!(V100_P0_GPC_NDIV, nv_rs_v100_p0_gpc_ndiv, "v100_p0_gpc_ndiv", u32, "uint", param_ops_uint, 511, 0o644, "Live GV100/V100 dynamic P0 GPC NDIV (511=auto from VBIOS, 0=boot clock)");
scalar!(V100_PMU_VOLT, nv_rs_v100_pmu_volt, "v100_pmu_volt", bool, "bool", param_ops_bool, true, 0o444, "Enable GV100 PMU voltage selection from VBIOS tables");
scalar!(IDLE_PCIE_GEN, nv_rs_idle_pcie_gen, "idle_pcie_gen", bool, "bool", param_ops_bool, false, 0o644, "Opt-in PCIe Gen1 downstep during low power and restore on wake");


static mut V100_P0_VOLT_UV: u32 = 0;
parameter!("v100_p0_volt_uv", 0o444, &raw const bindings::param_ops_uint,
    (&raw mut V100_P0_VOLT_UV).cast(), "Live GV100/V100 PMU VOLT LOGIC rail target voltage in uV (0=auto V/F curve, clamped to [800000, 1050000] uV and rounded up in 6250 uV steps)", "uint");

#[cfg(not(nv_rs_unified))]
#[no_mangle]
pub(crate) extern "C" fn nv_rs_v100_p0_volt_uv() -> u32 {
    v100_p0_volt_uv()
}

#[cfg(nv_rs_unified)]
pub(crate) use self::v100_p0_volt_uv as nv_rs_v100_p0_volt_uv;

pub(crate) fn v100_p0_volt_uv() -> u32 {
    let raw = unsafe { ptr::read_volatile(&raw const V100_P0_VOLT_UV) };
    if raw == 0 {
        0
    } else {
        raw.clamp(800000, 1050000)
    }
}

scalar!(V100_FAN_CONTROL, nv_rs_v100_fan_control, "v100_fan_control", bool, "bool", param_ops_bool, true, 0o444, "GV100 PMU fan control using the board VBIOS curve");
scalar!(V100_POWER_BALANCE, nv_rs_v100_power_balance, "v100_power_balance", bool, "bool", param_ops_bool, false, 0o444, "GV100 startup VOLT groups without a voltage increase, CLK groups 1 through 5, PERF LOAD and class-5 VF status");
scalar!(V100_PMU_POWER, nv_rs_v100_pmu_power, "v100_pmu_power", bool, "bool", param_ops_bool, false, 0o444, "GV100: force PMU PERF/PMGR groups from VBIOS even when INA3221 is present; automatically fall back when it is absent (#136/#484)");

scalar!(FORCE_PCIE_GEN, nv_rs_force_pcie_gen, "force_pcie_gen", u32, "uint", param_ops_uint, 0, 0o644, "Opt-in PCIe link-speed override (0=untouched default, 2=Gen2 5GT/s, 3=Gen3 8GT/s, 4=Gen4 16GT/s for CMP/P10x/legacy hosts, #168)");

scalar!(IDLE_PSTATE, nv_rs_idle_pstate, "idle_pstate", bool, "bool", param_ops_bool, false, 0o644, "Opt-in built-in headless idle P-state power governor (default 0; 1 steps GPC to low-power idle after idle_pstate_delay_s, #169)");

scalar!(
    IDLE_PSTATE_DELAY_S,
    nv_rs_idle_pstate_delay_s,
    "idle_pstate_delay_s",
    u32,
    "uint",
    param_ops_uint,
    5,
    0o644,
    "Consecutive idle seconds before idle_pstate steps down clocks (default 5, #169)"
);

scalar!(
    IDLE_PSTATE_GPC_KHZ,
    nv_rs_idle_pstate_gpc_khz,
    "idle_pstate_gpc_khz",
    u32,
    "uint",
    param_ops_uint,
    0,
    0o644,
    "Explicit idle GPC clock floor in kHz for idle_pstate=1 (0=safe 555 MHz arch default, #169)"
);

scalar!(VRAM_LIMIT_MB, nv_rs_vram_limit_mb, "vram_limit_mb", u32, "uint", param_ops_uint, 0, 0o444, "Opt-in downward VRAM ceiling in MiB (0=full detected hardware VRAM; clamps unlocked CMP/bad-upper-HBM boards safely, #174)");

scalar!(GDDR5X_TIMING_PROFILE, nv_rs_gddr5x_timing_profile, "gddr5x_timing_profile", u32, "uint", param_ops_uint, 0, 0o644, "Opt-in Pascal GP102/GP104 GDDR5X runtime memory-timing profile (0=stock default, 1=mild t0=20/t1=5, 2=aggressive t0=16/t1=4; restored on teardown, #171)");

scalar!(NVLINK, nv_rs_nvlink_enabled, "nvlink", bool, "bool", param_ops_bool, true, 0o444, "Automatically bring up GV100 NVLink 2.0 (MINION + AN0 discovery + ACTIVE + HSHUB) on all NVLink GPUs (default: 1)");

scalar!(GM107_GDDR5_PROFILE, nv_rs_gm107_gddr5_profile, "gm107_gddr5_profile", u32, "uint", param_ops_uint, 0, 0o444, "Quadro K2200 GDDR5 sub-timing profile (0=stock, 1=mild, 2=tight, 3=aggressive)");
scalar!(UNLOCK_ADA_TPC, nv_rs_unlock_ada_tpc, "unlock_ada_tpc", bool, "bool", param_ops_bool, false, 0o444, "Opt-in experimental Ada pre-GSP RECONF-cut TPC reactivation (default 0)");
scalar!(ADA_TPC_DROP_MS, nv_rs_ada_tpc_drop_ms, "ada_tpc_drop_ms", u32, "uint", param_ops_uint, 335, 0o444, "Delay before restoring Ada GPC_OVR to stock for SEC2 WPR1 lock (50..1000 ms, default 335)");
scalar!(UNLOCK_ADA_TENSOR, nv_rs_unlock_ada_tensor, "unlock_ada_tensor", bool, "bool", param_ops_bool, false, 0o444, "Opt-in Turing/Ampere/Ada pre-GSP SM speed-select FP32-accumulate Tensor Core unlock (alias: unlock_tensor_fp32_acc; default: 0)");

scalar!(DYN_BAR1_P2P, nv_rs_dyn_bar1_p2p, "dyn_bar1_p2p", bool, "bool", param_ops_bool, true, 0o444, "Enable Dynamic BAR1 P2P (RMDynBar1P2PEnable=1 + RMDisableFeatureDisablement=1) in GSP-RM registry (default: 1)");

scalar!(DISABLE_ECC, nv_rs_disable_ecc, "disable_ecc", bool, "bool", param_ops_bool, false, 0o444, "Zero-reboot dynamic ECC disable toggle for RMAPI/UVM/GSP-RM without flashing InfoROM (default: 0)");

scalar!(UNPRIV_PROFILING, nv_rs_unpriv_profiling, "unpriv_profiling", bool, "bool", param_ops_bool, true, 0o444, "Allow non-root userspace CUPTI/ncu/nsys hardware performance counters (RMRestrictProfilingToAdminUsers=0; default: 1)");

parameter!("unlock_tensor_fp32_acc", 0o444, &raw const bindings::param_ops_bool,
    (&raw mut UNLOCK_ADA_TENSOR).cast(), "Opt-in Turing/Ampere/Ada pre-GSP SM speed-select FP32-accumulate Tensor Core unlock (SS0=0x88888888, SS1=0x8; default: 0)", "bool");

static mut V100_HBM_NDIV: u32 = 0;
parameter!("v100_hbm_ndiv", 0o644, &raw const HBM_OPS,
    (&raw mut V100_HBM_NDIV).cast(), "Live GV100/V100 HBM2 PLL NDIV target (runtime-writable via sysfs; default 0=stock 877.5MHz safe across all silicon bins; opt-in 82=1107MHz V100S +26%, 80=1080MHz +23%, 78=1053MHz +20%, 67=905MHz)");
#[no_mangle]
pub(crate) extern "C" fn nv_rs_v100_hbm_ndiv() -> u32 {
    unsafe { ptr::read_volatile(&raw const V100_HBM_NDIV) }
}

map!(V100_HBM_NDIV_MAP, V100_HBM_NDIV_MAP_PARAM, nv_rs_v100_hbm_ndiv_map_copy,
    "v100_hbm_ndiv_map", 0o644, &raw const HBM_MAP_OPS, "Optional per-PCI-BDF GV100 HBM2 NDIV overrides, e.g. '0000:81:00.0=67,82:00.0=82' (runtime-writable via sysfs)");

map!(P100_HBM_NDIV_MAP, P100_HBM_NDIV_MAP_PARAM, nv_rs_p100_hbm_ndiv_map_copy, "p100_hbm_ndiv_map", 0o644, &raw const bindings::param_ops_string, "Optional per-PCI-BDF GP100 HBM2 NDIV overrides, e.g. '0000:01:00.0=58,02:00.0=0' (runtime-writable via sysfs, #1 #170)", "string");

map!(GA100_HBM_NDIV_MAP, GA100_HBM_NDIV_MAP_PARAM, nv_rs_ga100_hbm_ndiv_map_copy, "ga100_hbm_ndiv_map", 0o644, &raw const bindings::param_ops_string, "Optional per-PCI-BDF GA100 HBM2e NDIV overrides, e.g. '0000:01:00.0=70,02:00.0=0' (runtime-writable via sysfs, #170)", "string");

map!(V100_P0_GPC_NDIV_MAP, V100_P0_GPC_NDIV_MAP_PARAM, nv_rs_v100_p0_gpc_ndiv_map_copy, "v100_p0_gpc_ndiv_map", 0o644, &raw const bindings::param_ops_string, "Optional per-PCI-BDF GV100 P0 GPC NDIV overrides, e.g. '0000:81:00.0=172,82:00.0=190' (runtime-writable via sysfs)", "string");

map!(FORCE_PCIE_GEN_MAP, FORCE_PCIE_GEN_MAP_PARAM, nv_rs_force_pcie_gen_map_copy, "force_pcie_gen_map", 0o644, &raw const bindings::param_ops_string, "Optional per-PCI-BDF PCIe link-speed overrides, e.g. '0000:01:00.0=2,02:00.0=3' (0 disables on that BDF, #168)", "string");

map!(VRAM_LIMIT_MB_MAP, VRAM_LIMIT_MB_MAP_PARAM, nv_rs_vram_limit_mb_map_copy, "vram_limit_mb_map", 0o444, &raw const bindings::param_ops_string, "Optional per-PCI-BDF downward VRAM ceiling in MiB, e.g. '0000:41:00.0=40960,42:00.0=0' (0=full detected hardware VRAM, #174)", "string");

map!(GDDR5X_TIMING_MAP, GDDR5X_TIMING_MAP_PARAM, nv_rs_gddr5x_timing_map_copy, "gddr5x_timing_map", 0o644, &raw const bindings::param_ops_string, "Optional per-PCI-BDF Pascal GDDR5X timing profile overrides, e.g. '0000:01:00.0=1,02:00.0=0' (runtime-writable via sysfs, #171)", "string");

scalar!(
    UVM_SYSMEM_GPU_CACHE,
    nv_rs_uvm_sysmem_gpu_cache,
    "uvm_sysmem_gpu_cache",
    u32,
    "uint",
    param_ops_uint,
    1,
    0o400,
    "Pascal UVM system memory GPU cache policy"
);

scalar!(
    GP107_PMU_RUNTIME_CLOCK_CONTROL,
    nv_rs_gp107_pmu_runtime_clock_control,
    "gp107_pmu_runtime_clock_control",
    bool,
    "bool",
    param_ops_bool,
    true,
    0o400,
    "GP107 runtime clock control"
);

scalar!(UNLOCK_NVENC_SESSIONS, nv_rs_unlock_nvenc_sessions, "unlock_nvenc_sessions", bool, "bool", param_ops_bool, true, 0o444, "Remove the GeForce concurrent NVENC session limit on GSP-RM GPUs");
scalar!(DISABLE_CUDA_P2, nv_rs_disable_cuda_p2, "disable_cuda_p2", bool, "bool", param_ops_bool, false, 0o444, "Keep P0 memory clocks during CUDA compute on GSP-RM GPUs");

#[cfg(nv_rs_unified)]
#[path = "gpu_overrides.rs"]
pub(crate) mod overrides;

unsafe extern "C" fn set_mode(val: *const c_char, kp: *const bindings::kernel_param) -> i32 {
    if val.is_null() { return -(bindings::EINVAL as i32); }
    let value = unsafe { core::ffi::CStr::from_ptr(val.cast()) }.to_bytes().trim_ascii();
    let [mode @ b'0'..=b'2'] = value else { return -(bindings::EINVAL as i32); };
    unsafe { (*kp).__bindgen_anon_1.arg.cast::<u32>().write(u32::from(*mode - b'0')) };
    0
}

static MODE_OPS: bindings::kernel_param_ops = bindings::kernel_param_ops {
    set: Some(set_mode),
    get: Some(bindings::param_get_uint),
    ..unsafe { core::mem::zeroed() }
};
static mut PINS: u32 = 0;
static mut RO: u32 = 0;
parameter!("hwmon_12vhpwr_pins", 0o444, &MODE_OPS, (&raw mut PINS).cast(), "Pin monitoring (0 off, 1 allowlisted I2C and PMGR, 2 force I2C probe and PMGR)");
parameter!("enable_pcie_relaxed_ordering", 0o444, &MODE_OPS, (&raw mut RO).cast(), "PCIe relaxed ordering (0 stock, 1 check quirks, 2 force)");
parameter!("NVreg_EnablePCIERelaxedOrderingMode", 0o444, &MODE_OPS, (&raw mut RO).cast(), "Alias for enable_pcie_relaxed_ordering");
pub(crate) fn pins_mode() -> u32 { unsafe { PINS } }
pub(crate) fn ro_mode() -> u32 { unsafe { RO } }

scalar!(P2P_TOPOLOGY, p2p_topology, "NVreg_GrdmaPciTopoCheckOverride", u32, "uint", param_ops_uint, 0, 0o444,
    "PCI topology check for dma-buf importers (0 warn, 1 allow silently, 2 refuse)");
scalar!(DYNAMIC_IMPORT, dynamic_import, "dmabuf_p2p_dynamic", bool, "bool", param_ops_bool, false, 0o444, "Allow verified unpinned P2P importers that drain on invalidation");

scalar!(PASCAL_UNVERIFIED, nv_rs_pascal_cold_post_unverified, "pascal_cold_post_unverified", bool, "bool", param_ops_bool, false, 0o400, "Opt in to Pascal cold POST on unverified GP102, GP104 except GTX 1080, GP106, GP107 and GP108 boards beyond the verified GTX 1080 Ti, Tesla P40, GTX 1070, Tesla P4 and Quadro P400");
scalar!(UVM_R620_FAULTS, nv_rs_uvm_r620_faults_param, "uvm_r620_faults", u32, "uint", param_ops_uint, 0, 0o444, "GA10x/AD10x GSP-RM replayable faults: 0 off, 2 cancel-only, 3 service pageable HMM faults when supported (modes 2 and 3 require uvm_kchan=1)");
scalar!(UVM_KCHAN, nv_rs_uvm_kchan_enabled, "uvm_kchan", bool, "bool", param_ops_bool, false, 0o444, "Create the GA10x/AD10x UVM kernel channel under GSP-RM");
