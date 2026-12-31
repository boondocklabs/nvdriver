// SPDX-License-Identifier: MIT

//! Linux hwmon registration and the GPU telemetry cache.

use core::{
    cell::UnsafeCell,
    ffi::c_void,
    mem::{size_of, MaybeUninit},
    ptr,
    sync::atomic::{AtomicU32, AtomicU64, Ordering},
};
use kernel::{
    bindings,
    ffi::{c_char, c_long, c_ulong},
    module_param::KernelParam,
    static_lock_class,
    types::Opaque,
};

#[cfg(nv_rs_hwmon_guest)]
mod edu_hwmon_fixture;

const MAX_GPUS: usize = 32;
const MAX_POLL_MS: u32 = 60_000;
const MAX_SAMPLE_AGE_MS: u32 = 2_000;
const EINVAL: i32 = -(bindings::EINVAL as i32);
const ENODEV: i32 = -(bindings::ENODEV as i32);
const ENODATA: i32 = -(bindings::ENODATA as i32);
const EOPNOTSUPP: i32 = -(bindings::EOPNOTSUPP as i32);

unsafe extern "C" {
    fn nv_rs_rmapi_node_lock();
    fn nv_rs_rmapi_node_unlock();
    #[cfg(not(nv_rs_unified))]
    fn nv_rs_ga10x_hwmon_poll(gpu_id: u32, out: *mut Sample) -> i32;
    fn nv_rs_thread_lock(lock: *mut c_void) -> c_ulong;
    fn nv_rs_thread_unlock(lock: *mut c_void, flags: c_ulong);
    fn hwmon_device_register_with_info(
        dev: *mut c_void,
        name: *const c_char,
        drvdata: *mut c_void,
        info: *const ChipInfo,
        extra_groups: *const *const bindings::attribute_group,
    ) -> *mut c_void;
    fn hwmon_device_unregister(dev: *mut c_void);
}

// Same writable uint parameter as the old module. Linux's uint parameter
// setter stores one aligned word; readers access that word atomically.
static mut POLL_MS: u32 = 500;
#[used(compiler)]
#[link_section = "__param"]
static POLL_PARAM: KernelParam = KernelParam::new(bindings::kernel_param {
    name: c"hwmon_poll_ms".as_ptr().cast(),
    mod_: &raw mut bindings::__this_module,
    ops: &raw const bindings::param_ops_uint,
    perm: 0o644,
    level: -1,
    flags: 0,
    __bindgen_anon_1: bindings::kernel_param__bindgen_ty_1 {
        arg: (&raw mut POLL_MS).cast(),
    },
});

macro_rules! modinfo {
    ($id:ident, $entry:literal) => {
        #[used(compiler)]
        #[link_section = ".modinfo"]
        static $id: [u8; concat!($entry, "\0").len()] =
            unsafe { *concat!($entry, "\0").as_bytes().as_ptr().cast() };
    };
}
modinfo!(POLL_TYPE, "parmtype=hwmon_poll_ms:uint");
modinfo!(POLL_DESC, "parm=hwmon_poll_ms:Minimum interval (ms) between active GSP-RM hwmon polls on sysfs read (default 500, 0 = passive mirror only)");

#[cfg(nv_rs_unified)]
pub(crate) type Sample = crate::nv_rs_core::gpu::hwmon_telemetry::HwmonSample;
#[cfg(not(nv_rs_unified))]
#[repr(C)]
#[derive(Default)]
struct Sample {
    valid_mask: u32,
    temp_mc: i32,
    temp_max_mc: i32,
    temp_crit_mc: i32,
    power_uw: u64,
    power_cap_uw: u64,
    volt_mv: u32,
    gpc_mhz: u32,
    mem_mhz: u32,
    gpu_util_pct: u32,
    mem_util_pct: u32,
    pstate: u32,
    temp_hotspot_mc: i32,
    temp_mem_mc: i32,
    pin_valid_mask: u8,
    pin_source: u8,
    pin_guard_flags: u8,
    _pin_pad: u8,
    curr_pin_ma: [u32; 6],
    in_pin_mv: [u32; 6],
    pin_acq_age_ms: u32,
    source_time_ms: u32,
    source_deadline_ms: u32,
}
const _: () = assert!(size_of::<Sample>() == 128);

#[derive(Clone, Copy)]
#[repr(usize)]
enum Metric {
    Temperature,
    TemperatureMax,
    TemperatureCrit,
    Power,
    PowerCap,
    Voltage,
    GpcClock,
    MemClock,
    GpuUtilization,
    MemUtilization,
    Pstate,
    Hotspot,
    MemoryTemp,
    Pins,
}

impl Metric {
    const fn bit(self) -> u32 {
        1 << self as usize
    }
}

const METRICS: usize = Metric::Pins as usize + 1;
const STATIC_METRICS: u32 =
    Metric::TemperatureMax.bit() | Metric::TemperatureCrit.bit() | Metric::PowerCap.bit();
const LIVE_METRICS: u32 = ((1 << METRICS) - 1) & !STATIC_METRICS;

pub(crate) fn poll_ms() -> u32 {
    unsafe { AtomicU32::from_ptr(&raw mut POLL_MS) }
        .load(Ordering::Relaxed)
        .min(MAX_POLL_MS)
}

fn live_ttl() -> c_ulong {
    let interval = poll_ms();
    let age = if interval == 0 {
        MAX_SAMPLE_AGE_MS
    } else {
        (2 * interval + 1_000).min(MAX_SAMPLE_AGE_MS)
    };
    unsafe { bindings::__msecs_to_jiffies(age) }
}

#[cfg(nv_rs_unified)]
use crate::nv_rs_core::gpu::hwmon_telemetry::{VALID_SOURCE_AGE, VALID_LIMITS_LIVE};
#[cfg(not(nv_rs_unified))]
const VALID_SOURCE_AGE: u32 = 1 << 15;
#[cfg(not(nv_rs_unified))]
const VALID_LIMITS_LIVE: u32 = 1 << 14;

// Expand the provider's wrapping millisecond timestamps against CLOCK_MONOTONIC.
// A deadline of zero is reserved for samples with no source age.
fn source_date(sample: &Sample, ns: u64) -> (u32, u64) {
    const MS: u64 = 1_000_000;
    let now = ns / MS;
    let since = (now as u32).wrapping_sub(sample.source_time_ms) as i32;
    let measured = now.saturating_sub(since.max(0) as u64);
    let age = (ns - measured * MS).div_ceil(MS).min(60_000);
    let remaining = sample.source_deadline_ms.wrapping_sub(now as u32) as i32;
    let deadline = if remaining > 0 { (now + remaining as u64) * MS } else { 1 };
    (age as u32, deadline)
}

#[cfg(nv_rs_unified)]
use crate::pmu_bringup::HwmonChannel;

#[derive(Clone, Copy)]
struct Acquisition {
    pending: u64,
    acquired_ns: u64,
    value: Option<i64>,
}

impl Acquisition {
    const EMPTY: Self = Self { pending: 0, acquired_ns: 0, value: None };
}

struct Worker {
    parent: *mut bindings::device,
    admitted: bool,
    ready: bool,
    thermal1: bool,
    limits: Option<(i32, i32)>,
    samples: [Acquisition; 7],
}

impl Worker {
    const EMPTY: Self = Self {
        parent: ptr::null_mut(), admitted: false, ready: false, thermal1: false,
        limits: None, samples: [Acquisition::EMPTY; 7],
    };

    fn connected(&self) -> bool {
        if !self.admitted || self.parent.is_null() { return false; }
        // SAFETY: registration validated this PCI device and the slot lock
        // prevents unregister from releasing the parent during this read.
        unsafe {
            let pci = self.parent.cast::<u8>().sub(core::mem::offset_of!(bindings::pci_dev, dev))
                .cast::<bindings::pci_dev>();
            ptr::read_volatile(&raw const (*pci).error_state) != bindings::pci_channel_io_perm_failure
        }
    }

    #[cfg(nv_rs_unified)]
    fn reading(&self, channel: HwmonChannel) -> Option<i64> {
        if !self.ready || !self.connected() { return None; }
        let sample = &self.samples[channel as usize];
        // SAFETY: ktime_get is a read-only monotonic kernel clock.
        let now = unsafe { bindings::ktime_get() } as u64;
        if now.wrapping_sub(sample.acquired_ns) < u64::from(MAX_SAMPLE_AGE_MS) * 1_000_000 {
            sample.value
        } else {
            None
        }
    }
}

fn with_worker(parent: *mut bindings::device, f: impl FnOnce(&mut Snapshot)) {
    if parent.is_null() { return; }
    for slot in slots() {
        if slot.matches(0) { continue; }
        let mut guard = slot.sample();
        if !slot.matches(0) && guard.get().worker.parent == parent {
            f(guard.get());
            break;
        }
    }
}

fn worker_reset(parent: *mut bindings::device, admitted: bool) {
    with_worker(parent, |cache| {
        cache.worker = Worker { parent, admitted, ..Worker::EMPTY };
        cache.fan = [None; 2];
        cache.valid &= !Metric::Voltage.bit();
    });
}

pub(crate) fn worker_session_open(parent: *mut bindings::device) {
    worker_reset(parent, true);
}

pub(crate) fn worker_stop(parent: *mut bindings::device) {
    worker_reset(parent, false);
}

pub(crate) fn worker_ready(parent: *mut bindings::device) {
    with_worker(parent, |cache| cache.worker.ready = cache.worker.admitted);
}

#[cfg(nv_rs_unified)]
pub(crate) fn nv_rs_hwmon_publish_gv100_thermal_limits(
    pci: *mut c_void, max_mc: i32, crit_mc: i32, thermal1: bool,
) {
    // SAFETY: the calling PMU worker holds the PCI lease through publication.
    let dev = unsafe { crate::pci_adapter_native::nv_rs_pci_device(pci) };
    with_worker(dev.cast(), |cache| {
        let worker = &mut cache.worker;
        if worker.ready && worker.connected() && !crate::rmapi_engine::pci_is_removed(pci) {
            worker.limits = (max_mc > 0 && crit_mc >= max_mc).then_some((max_mc, crit_mc));
            worker.thermal1 = worker.limits.is_some() && thermal1;
            worker.samples[HwmonChannel::MaxAlarm as usize] = Acquisition::EMPTY;
        }
    });
}

#[cfg(nv_rs_unified)]
pub(crate) fn nv_rs_hwmon_worker_begin(gpu: u32, channel: HwmonChannel) -> u64 {
    static SEQUENCE: AtomicU64 = AtomicU64::new(0);
    let mut id = 0;
    with_gpu(gpu, |cache| {
        let worker = &mut cache.worker;
        if worker.connected() && (!matches!(channel, HwmonChannel::MaxAlarm) || worker.thermal1) {
            id = SEQUENCE.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
            worker.samples[channel as usize].pending = id;
        }
    });
    id
}

#[cfg(nv_rs_unified)]
pub(crate) fn nv_rs_hwmon_worker_update(
    gpu: u32, channel: HwmonChannel, id: u64, acquired_ns: u64, valid: bool, value: i64,
) {
    if id == 0 { return; }
    with_gpu(gpu, |cache| {
        let sample = &mut cache.worker.samples[channel as usize];
        if sample.pending != id { return; }
        let value = match channel {
            HwmonChannel::Hbm => i64::from(value as u8) * 1000,
            HwmonChannel::Power | HwmonChannel::PcieSlot | HwmonChannel::PcieExt =>
                i64::from(value as u32) * 1000,
            _ => value,
        };
        *sample = Acquisition { pending: 0, acquired_ns, value: valid.then_some(value) };
    });
}

pub(crate) fn invalidate_temp_limits(gpu: u32) {
    with_gpu(gpu, |cache| {
        let mask = Metric::TemperatureMax.bit() | Metric::TemperatureCrit.bit();
        cache.valid &= !mask;
        for which in [Metric::TemperatureMax, Metric::TemperatureCrit] {
            let i = which as usize;
            cache.values[i] = 0;
            cache.publications[i] = cache.publications[i].wrapping_add(1);
        }
    });
}

struct Snapshot {
    worker: Worker,
    last_reader: Option<c_ulong>,
    fan: [Option<u32>; 2],
    fan_stamp: c_ulong,
    session: u32,
    deadlines: [u64; METRICS],
    limits_live: bool,
    live_limits: u32,
    source: u8,
    last_alert: Option<c_ulong>,
    pin_mask: u8,
    currents: [u32; 6],
    voltages: [u32; 6],
    last_poll: Option<c_ulong>,
    stamp: [c_ulong; METRICS],
    publications: [u64; METRICS],
    valid: u32,
    values: [i64; METRICS],
}

impl Snapshot {
    const EMPTY: Self = Self {
        worker: Worker::EMPTY,
        last_reader: None,
        fan: [None; 2],
        fan_stamp: 0,
        session: 0,
        deadlines: [0; METRICS],
        limits_live: false,
        live_limits: 0,
        source: 0,
        last_alert: None,
        pin_mask: 0,
        currents: [0; 6],
        voltages: [0; 6],
        last_poll: None,
        stamp: [0; METRICS],
        publications: [0; METRICS],
        valid: 0,
        values: [0; METRICS],
    };

    fn publish_fan(&mut self, pwm: Option<u32>, rpm: Option<u32>, now: c_ulong) {
        self.fan = [pwm.map(|v| v.min(255)), rpm.map(|v| v.min(i32::MAX as u32))];
        self.fan_stamp = now;
    }

    fn fan_value(&mut self, index: usize, now: c_ulong, ttl: c_ulong) -> Result<i64, i32> {
        if now.wrapping_sub(self.fan_stamp) >= ttl {
            self.fan = [None; 2];
        }
        self.fan.get(index).copied().flatten().map(i64::from).ok_or(ENODATA)
    }

    fn apply(&mut self, sample: &Sample, mask: u32, now: c_ulong) {
        let mut mask = sample.valid_mask & mask & (LIVE_METRICS | STATIC_METRICS);
        let (age, deadline) = if sample.valid_mask & VALID_SOURCE_AGE != 0 {
            source_date(sample, unsafe { bindings::ktime_get() as u64 })
        } else { (0, 0) };
        let measured = now.wrapping_sub(unsafe { bindings::__msecs_to_jiffies(age) });
        if mask & Metric::Pins.bit() != 0 {
            mask &= !Metric::Pins.bit();
            if pins_mode() != 0 && sample.pin_acq_age_ms < 2000
                && sample.pin_valid_mask & 0x3f != 0 && matches!(sample.pin_source, 1 | 2)
                && (self.source == 0 || self.source == sample.pin_source)
            {
                // Bind labels for the lifetime of this registration. Pin freshness
                // starts at acquisition, even for samples mirrored from another poll.
                if sample.pin_source == 2 && sample.pin_guard_flags != 0
                    && self.last_alert.is_none_or(|last| now.wrapping_sub(last) >= unsafe { bindings::__msecs_to_jiffies(5000) })
                {
                    self.last_alert = Some(now);
                    kernel::pr_warn!("12VHPWR pin guard alert flags={:#x} mask={:#x} limit=9500 mA\n",
                        sample.pin_guard_flags, sample.pin_valid_mask);
                }
                self.source = sample.pin_source;
                self.pin_mask = sample.pin_valid_mask & 0x3f;
                self.currents = sample.curr_pin_ma;
                self.voltages = sample.in_pin_mv;
                self.stamp[Metric::Pins as usize] = now.wrapping_sub(
                    unsafe { bindings::__msecs_to_jiffies(sample.pin_acq_age_ms) });
                self.valid |= Metric::Pins.bit();
            }
        }
        // Preserve the signed representation used by Linux hwmon and the
        // previous atomic_t fields, including signed temperature readings.
        let values = [
            i64::from(sample.temp_mc),
            i64::from(sample.temp_max_mc),
            i64::from(sample.temp_crit_mc),
            sample.power_uw as i64,
            sample.power_cap_uw as i64,
            i64::from(sample.volt_mv as i32),
            i64::from(sample.gpc_mhz as i32),
            i64::from(sample.mem_mhz as i32),
            i64::from(sample.gpu_util_pct as i32),
            i64::from(sample.mem_util_pct as i32),
            i64::from(sample.pstate as i32),
            i64::from(sample.temp_hotspot_mc),
            i64::from(sample.temp_mem_mc),
        ];
        for (index, (current, incoming)) in self.values.iter_mut().zip(values).enumerate() {
            let bit = 1u32 << index;
            if mask & bit != 0 {
                *current = incoming;
                if bit != Metric::Pins.bit() {
                    self.stamp[index] = measured;
                    self.deadlines[index] = deadline;
                }
            }
        }
        self.valid |= mask;
    }

    fn check_session(&mut self, session: u32) {
        if self.session != session {
            for (i, deadline) in self.deadlines.iter_mut().enumerate() {
                if *deadline != 0 {
                    self.valid &= !(1 << i);
                    *deadline = 0;
                }
            }
            self.session = session;
        }
    }

    fn value(&mut self, metric: Metric, now: c_ulong, ttl: c_ulong) -> Result<i64, i32> {
        let index = metric as usize;
        let deadline = self.deadlines[index];
        if ((LIVE_METRICS | self.live_limits) & metric.bit() != 0
            && now.wrapping_sub(self.stamp[index]) >= ttl)
            || (deadline != 0 && unsafe { bindings::ktime_get() as u64 } >= deadline)
        {
            self.valid &= !metric.bit();
        }
        let value = self.values[index];
        if self.valid & metric.bit() == 0
            || (matches!(metric, Metric::Power | Metric::PowerCap) && value <= 0)
        {
            return Err(ENODATA);
        }
        Ok(value)
    }

    fn finish_poll(&mut self, rc: i32, fresh: &Sample, before: [u64; METRICS], now: c_ulong) {
        if self.limits_live {
            self.valid &= !self.live_limits;
            self.live_limits = 0;
            if rc == ENODEV || (rc == 0 && fresh.valid_mask & VALID_LIMITS_LIVE == 0) {
                self.limits_live = false;
            }
        }
        if rc != ENODEV {
            // Mirror publications that raced the poll take precedence
            // independently for each live metric.
            let covered = before
                .iter()
                .zip(self.publications)
                .enumerate()
                .filter(|(_, (previous, current))| **previous == *current)
                .fold(0, |mask, (index, _)| mask | (1u32 << index))
                & LIVE_METRICS;
            self.valid &= !covered;
            if rc == 0 {
                if fresh.valid_mask & VALID_LIMITS_LIVE != 0 {
                    self.limits_live = true;
                    self.live_limits = fresh.valid_mask & STATIC_METRICS;
                }
                self.apply(fresh, covered | STATIC_METRICS, now);
            }
        }
        self.last_poll = Some(now);
    }

    fn publish(&mut self, sample: &Sample, now: c_ulong) {
        self.live_limits &= !sample.valid_mask;
        let published = sample.valid_mask & LIVE_METRICS;
        for (index, sequence) in self.publications.iter_mut().enumerate() {
            if published & (1u32 << index) != 0 {
                *sequence = sequence.wrapping_add(1);
            }
        }
        self.apply(sample, u32::MAX, now);
    }

    fn recent(&self, ttl: c_ulong) -> bool {
        self.last_poll.is_some_and(|last| {
            // The signed difference is Linux time_before(), including wrap.
            (jiffies().wrapping_sub(last.wrapping_add(ttl)) as isize) < 0
        })
    }
}

#[derive(Clone, Copy)]
enum Registration {
    Free,
    Live {
        parent: *mut bindings::device,
        hwmon: *mut bindings::device,
    },
    Retiring {
        parent: *mut bindings::device,
    },
}

#[derive(Clone, Copy)]
enum PollSource {
    Gsp,
    #[cfg(all(nv_rs_unified, CONFIG_COMMON_CLK))]
    Gv11b(Option<core::ptr::NonNull<bindings::clk>>),
}

#[cfg(all(nv_rs_unified, CONFIG_COMMON_CLK))]
fn gv11b_sample(gpc_khz: Option<u32>) -> Sample {
    crate::nv_rs_core::gpu::gv11b_dvfs::build_gv11b_hwmon_sample(gpc_khz, None, None, 15_000)
}

struct Slot {
    #[cfg(nv_rs_unified)]
    observer: Opaque<bindings::delayed_work>,
    poll_lock: Opaque<bindings::mutex>,
    // Written before registration and unchanged until sysfs drains all readers.
    poll_source: UnsafeCell<PollSource>,
    sample_lock: Opaque<bindings::spinlock_t>,
    // An atomic filter avoids taking the IRQ-safe locks for unrelated GPUs.
    // Changing this key and updating the sample are serialized by sample_lock.
    key: AtomicU64,
    generation: AtomicU64,
    sample: UnsafeCell<Snapshot>,
    // Accessed only under REGISTRY_LOCK.
    registration: UnsafeCell<Registration>,
    // Set before hwmon registration; unregister drains sysfs readers before reuse.
    label: UnsafeCell<*const c_char>,
}

impl Slot {
    const fn new() -> Self {
        Self {
            #[cfg(nv_rs_unified)]
            observer: Opaque::uninit(),
            poll_lock: Opaque::uninit(),
            poll_source: UnsafeCell::new(PollSource::Gsp),
            sample_lock: Opaque::uninit(),
            key: AtomicU64::new(0),
            generation: AtomicU64::new(0),
            sample: UnsafeCell::new(Snapshot::EMPTY),
            registration: UnsafeCell::new(Registration::Free),
            label: UnsafeCell::new(c"nvdriver live TSENSE".as_ptr().cast()),
        }
    }

    fn sample(&self) -> SampleGuard<'_> {
        let flags = unsafe { nv_rs_thread_lock(self.sample_lock.get().cast()) };
        SampleGuard { slot: self, flags }
    }

    fn matches(&self, key: u64) -> bool {
        self.key.load(Ordering::Relaxed) == key
    }

    fn serves(&self, key: u64, ceiling: u64) -> bool {
        self.key.load(Ordering::Acquire) == key
            && self.generation.load(Ordering::Relaxed) <= ceiling
    }

    fn refresh(&self) {
        {
            let mut locked = self.sample();
            if !locked.get().worker.parent.is_null() { return; }
            locked.get().last_reader = Some(jiffies());
        }
        self.refresh_interval(poll_ms());
    }

    fn refresh_interval(&self, poll_ms: u32) {
        if poll_ms == 0 || self.key.load(Ordering::Acquire) == 0 {
            return;
        }
        let ttl = unsafe { bindings::__msecs_to_jiffies(poll_ms) };
        if self.sample().get().recent(ttl) {
            return;
        }
        let _poll = MutexGuard::lock(self.poll_lock.get());
        if self.sample().get().recent(ttl) {
            return;
        }

        #[cfg(all(nv_rs_unified, CONFIG_COMMON_CLK))]
        if let PollSource::Gv11b(clock) = unsafe { self.poll_source.get().read() } {
            let rate_khz = clock.map_or(0, |clock| {
                (unsafe { bindings::clk_get_rate(clock.as_ptr()) }) / 1000
            });
            let mut locked = self.sample();
            let cached = locked.get();
            let before = cached.publications;
            let fresh = gv11b_sample((rate_khz != 0).then_some(rate_khz.min(u32::MAX as _) as u32));
            cached.finish_poll(if rate_khz == 0 { ENODATA } else { 0 }, &fresh, before, jiffies());
            return;
        }

        // Lock order is poll_lock -> RMAPI -> sample_lock. The poll itself
        // may publish or mark a sample through the mirror callbacks.
        unsafe { nv_rs_rmapi_node_lock() };
        let (key, before) = {
            let mut sample = self.sample();
            (self.key.load(Ordering::Relaxed), sample.get().publications)
        };
        if let Some(gpu_id) = key.checked_sub(1) {
            #[cfg(nv_rs_unified)]
            let (rc, fresh, session) = {
                let gpu = gpu_id as u32;
                let session = crate::ga10x::rusd_session(gpu);
                let mut fresh = Sample::default();
                // SAFETY: the poll owns the RM node lock and holds no sample lock.
                let rc = unsafe { crate::poll_hwmon_locked(gpu, &mut fresh) };
                (rc, fresh, session)
            };
            #[cfg(not(nv_rs_unified))]
            let (rc, fresh, session) = {
                let mut fresh = Sample::default();
                let rc = unsafe { nv_rs_ga10x_hwmon_poll(gpu_id as u32, &mut fresh) };
                (rc, fresh, 0)
            };
            let mut locked = self.sample();
            if self.matches(key) {
                let sample = locked.get();
                sample.check_session(session);
                sample.finish_poll(rc, &fresh, before, jiffies());
                #[cfg(nv_rs_unified)]
                if sample.limits_live {
                    self.arm_observer();
                }
            }
        }
        unsafe { nv_rs_rmapi_node_unlock() };
    }

    #[cfg(nv_rs_unified)]
    fn arm_observer(&self) {
        let interval = poll_ms().min(500);
        // Called under sample_lock, which also clears the key before cancellation.
        if interval != 0 && self.key.load(Ordering::Relaxed) != 0 {
            unsafe {
                bindings::queue_delayed_work_on(
                    bindings::wq_misc_consts_WORK_CPU_UNBOUND as i32,
                    bindings::system_percpu_wq, self.observer.get(),
                    bindings::__msecs_to_jiffies(interval),
                );
            }
        }
    }

    fn read_metric(&self, metric: Metric) -> Result<i64, i32> {
        self.refresh();
        let mut sample = self.sample();
        if self.key.load(Ordering::Relaxed) == 0 {
            return Err(ENODATA);
        }
        #[cfg(nv_rs_unified)]
        if sample.get().deadlines[metric as usize] != 0 {
            let gpu = (self.key.load(Ordering::Relaxed) - 1) as u32;
            sample.get().check_session(crate::ga10x::rusd_session(gpu));
        }
        sample.get().value(metric, jiffies(), live_ttl())
    }
}

// A delayed observation keeps the RUSD change timestamps meaningful even
// when sysfs readers arrive more slowly than the source freshness bound.
#[cfg(nv_rs_unified)]
unsafe extern "C" fn observe(work: *mut bindings::work_struct) {
    // Slots have static storage. Unregister cancels the work before reuse.
    if let Some(slot) = slots().iter().find(|slot| {
        unsafe { (&raw mut (*slot.observer.get()).work) == work }
    }) {
        // Stop observing idle RUSD sources after five seconds without a reader (SD-4987).
        {
            let mut locked = slot.sample();
            let sample = locked.get();
            // SAFETY: msecs_to_jiffies is a pure time conversion.
            let idle = unsafe { bindings::__msecs_to_jiffies(5000) };
            if !sample.limits_live || sample.last_reader.is_none_or(|last| jiffies().wrapping_sub(last) >= idle) {
                return;
            }
        }
        slot.refresh_interval(poll_ms().min(500));
        let mut locked = slot.sample();
        if locked.get().limits_live {
            slot.arm_observer();
        }
    }
}

struct SampleGuard<'a> {
    slot: &'a Slot,
    flags: c_ulong,
}

impl SampleGuard<'_> {
    fn get(&mut self) -> &mut Snapshot {
        // The IRQ-safe spinlock covers every mutation and read of Snapshot.
        unsafe { &mut *self.slot.sample.get() }
    }
}

impl Drop for SampleGuard<'_> {
    fn drop(&mut self) {
        unsafe { nv_rs_thread_unlock(self.slot.sample_lock.get().cast(), self.flags) };
    }
}

struct MutexGuard(*mut bindings::mutex);

impl MutexGuard {
    fn lock(lock: *mut bindings::mutex) -> Self {
        unsafe { bindings::mutex_lock(lock) };
        Self(lock)
    }
}

impl Drop for MutexGuard {
    fn drop(&mut self) {
        unsafe { bindings::mutex_unlock(self.0) };
    }
}

// Only registration advances this counter, under REGISTRY_LOCK. A lookup
// that predates reuse must not publish into a successor, even at the same BDF.
static REGISTRATION: AtomicU64 = AtomicU64::new(0);
static mut REGISTRY_LOCK: Opaque<bindings::mutex> = Opaque::uninit();
static mut SLOTS: [Slot; MAX_GPUS] = [const { Slot::new() }; MAX_GPUS];

fn slots() -> &'static [Slot; MAX_GPUS] {
    // The array remains allocated for the lifetime of the module. Accesses
    // through shared references use the slot atomics and interior locks.
    unsafe { &*(&raw const SLOTS) }
}

fn jiffies() -> c_ulong {
    unsafe { ptr::read_volatile(&raw const bindings::jiffies) }
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_hwmon_init() {
    // Called once before the PCI driver or any guest fixture publishes slots.
    unsafe {
        bindings::__mutex_init(
            Opaque::cast_into(&raw const REGISTRY_LOCK),
            c"nv_rs_hwmon_registry".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
        for slot in slots() {
            #[cfg(nv_rs_unified)]
            {
                let work = slot.observer.get();
                work.write(core::mem::zeroed());
                bindings::init_work_with_key(
                    &raw mut (*work).work, Some(observe), false,
                    c"nv_rs_hwmon_observe".as_ptr().cast(), static_lock_class!().as_ptr(),
                );
                bindings::timer_init_key(
                    &raw mut (*work).timer, Some(bindings::delayed_work_timer_fn),
                    bindings::TIMER_IRQSAFE, c"nv_rs_hwmon_observe".as_ptr().cast(),
                    static_lock_class!().as_ptr(),
                );
            }
            bindings::__mutex_init(
                slot.poll_lock.get(),
                c"nv_rs_hwmon_poll".as_ptr().cast(),
                static_lock_class!().as_ptr(),
            );
            bindings::__spin_lock_init(
                slot.sample_lock.get(),
                c"nv_rs_hwmon_sample".as_ptr().cast(),
                static_lock_class!().as_ptr(),
            );
        }
    }
}

fn registry() -> MutexGuard {
    MutexGuard::lock(Opaque::cast_into(&raw const REGISTRY_LOCK))
}

fn key(gpu_id: u32) -> u64 {
    u64::from(gpu_id) + 1
}

// The Linux hwmon API is not in Rust's kernel bindings yet. The C table
// layouts and selectors below match include/linux/hwmon.h. The header probe
// accounts for the hwmon_ops.visible field added ahead of the callbacks.
const TEMPERATURE: u32 = 1;
const VOLTAGE: u32 = 2;
const CURRENT: u32 = 3;
const PIN_LABEL: u32 = 10;
const PIN_CRIT: u32 = 5;

fn pin_index(kind: u32, channel: i32) -> Option<usize> {
    if pins_mode() == 0 { return None; }
    match (kind, channel) {
        (CURRENT, 0..=5) => Some(channel as usize),
        (VOLTAGE, 1..=6) => Some((channel - 1) as usize),
        _ => None,
    }
}
const POWER: u32 = 4;
// hwmon_energy64 was inserted before humidity on newer kernels.
const FAN: u32 = if cfg!(nv_rs_hwmon_energy64) { 8 } else { 7 };
const PWM: u32 = FAN + 1;
const FAN_INPUT: u32 = 1;
const PWM_INPUT: u32 = 0;

fn fan_index(kind: u32, attr: u32, channel: i32) -> Option<usize> {
    match (kind, attr, channel) {
        (PWM, PWM_INPUT, 0) => Some(0),
        (FAN, FAN_INPUT, 0) => Some(1),
        _ => None,
    }
}
const TEMP_INPUT: u32 = 1;
const TEMP_MAX: u32 = 7;
const TEMP_CRIT: u32 = 9;
const TEMP_LABEL: u32 = 21;
const TEMP_MAX_ALARM: u32 = 16;
const POWER_INPUT: u32 = 9;
const POWER_LABEL: u32 = 22;
const POWER_AVERAGE: u32 = 1;
const POWER_CAP: u32 = 14;
const VOLTAGE_INPUT: u32 = 1;

fn metric(kind: u32, attr: u32) -> Option<Metric> {
    match (kind, attr) {
        (TEMPERATURE, TEMP_INPUT) => Some(Metric::Temperature),
        (TEMPERATURE, TEMP_MAX) => Some(Metric::TemperatureMax),
        (TEMPERATURE, TEMP_CRIT) => Some(Metric::TemperatureCrit),
        (POWER, POWER_AVERAGE) => Some(Metric::Power),
        (POWER, POWER_CAP) => Some(Metric::PowerCap),
        (VOLTAGE, VOLTAGE_INPUT) => Some(Metric::Voltage),
        _ => None,
    }
}

#[repr(C)]
struct Ops {
    #[cfg(nv_rs_hwmon_ops_visible)]
    visible: bindings::umode_t,
    is_visible: unsafe extern "C" fn(*const c_void, u32, u32, i32) -> bindings::umode_t,
    read: unsafe extern "C" fn(*mut bindings::device, u32, u32, i32, *mut c_long) -> i32,
    read_string: Option<
        unsafe extern "C" fn(*mut bindings::device, u32, u32, i32, *mut *const c_char) -> i32,
    >,
    write: Option<unsafe extern "C" fn(*mut bindings::device, u32, u32, i32, c_long) -> i32>,
}

#[repr(C)]
struct Channel {
    kind: u32,
    config: *const u32,
}

#[repr(C)]
struct ChipInfo {
    ops: *const Ops,
    info: *const *const Channel,
}

static mut OPS: Ops = Ops {
    #[cfg(nv_rs_hwmon_ops_visible)]
    visible: 0,
    is_visible,
    read,
    read_string: Some(read_string),
    write: None,
};
static mut TEMP_CHANNEL: Channel = Channel {
    kind: TEMPERATURE,
    config: [1 << TEMP_INPUT | 1 << TEMP_MAX | 1 << TEMP_CRIT | 1 << TEMP_MAX_ALARM | 1 << TEMP_LABEL,
        1 << TEMP_INPUT | 1 << TEMP_LABEL, 1 << TEMP_INPUT | 1 << TEMP_LABEL, 0].as_ptr(),
};
static mut VOLT_CHANNEL: Channel = Channel {
    kind: VOLTAGE,
    config: [1 << VOLTAGE_INPUT, V, V, V, V, V, V, 0].as_ptr(),
};
const V: u32 = 1 << VOLTAGE_INPUT | 1 << PIN_LABEL;
const C: u32 = V | 1 << PIN_CRIT;
static mut CURR_CHANNEL: Channel = Channel {
    kind: CURRENT,
    config: [C, C, C, C, C, C, 0].as_ptr(),
};
static mut POWER_CHANNEL: Channel = Channel {
    kind: POWER,
    config: [1 << POWER_AVERAGE | 1 << POWER_CAP | 1 << POWER_INPUT,
        1 << POWER_INPUT | 1 << POWER_LABEL, 1 << POWER_INPUT | 1 << POWER_LABEL, 0].as_ptr(),
};
static mut PWM_CHANNEL: Channel = Channel { kind: PWM, config: [1 << PWM_INPUT, 0].as_ptr() };
static mut FAN_CHANNEL: Channel = Channel { kind: FAN, config: [1 << FAN_INPUT, 0].as_ptr() };
static mut CHANNELS: [*const Channel; 7] = [
    &raw const PWM_CHANNEL,
    &raw const FAN_CHANNEL,
    &raw const TEMP_CHANNEL,
    &raw const POWER_CHANNEL,
    &raw const VOLT_CHANNEL,
    &raw const CURR_CHANNEL,
    ptr::null(),
];
static mut CHIP_INFO: ChipInfo = ChipInfo {
    ops: &raw const OPS,
    info: (&raw const CHANNELS).cast(),
};

unsafe extern "C" fn is_visible(
    data: *const c_void,
    kind: u32,
    attr: u32,
    channel: i32,
) -> bindings::umode_t {
    #[cfg(nv_rs_unified)]
    if matches!((kind, attr, channel), (POWER, POWER_INPUT, 0..=2) |
        (POWER, POWER_LABEL, 1..=2) | (TEMPERATURE, TEMP_MAX_ALARM, 0))
    {
        // SAFETY: registration supplied the static slot as hwmon driver data.
        let Some(slot) = (unsafe { data.cast::<Slot>().as_ref() }) else { return 0 };
        return if slot.sample().get().worker.parent.is_null() { 0 } else { 0o444 };
    }
    #[cfg(not(nv_rs_unified))]
    let _ = data;
    if fan_index(kind, attr, channel).is_some() || pin_index(kind, channel).is_some()
        || (kind == TEMPERATURE && (1..=2).contains(&channel) && matches!(attr, TEMP_INPUT | TEMP_LABEL))
        || (channel == 0 && (metric(kind, attr).is_some() || (kind == TEMPERATURE && attr == TEMP_LABEL))) {
        0o444
    } else {
        0
    }
}

unsafe extern "C" fn read_string(
    dev: *mut bindings::device,
    kind: u32,
    attr: u32,
    channel: i32,
    out: *mut *const c_char,
) -> i32 {
    let slot = unsafe { bindings::dev_get_drvdata(dev).cast::<Slot>().as_ref() };
    let Some(slot) = slot else { return EINVAL };
    if out.is_null() { return EINVAL; }
    let label = if kind == TEMPERATURE && attr == TEMP_LABEL {
        match channel {
            0 => unsafe { slot.label.get().read() },
            1 => c"hotspot".as_ptr().cast(),
            2 => c"mem".as_ptr().cast(),
            _ => return EOPNOTSUPP,
        }
    } else if kind == POWER && attr == POWER_LABEL && !slot.sample().get().worker.parent.is_null() {
        match channel {
            1 => c"pcie_slot_12v".as_ptr().cast(),
            2 => c"external_12v".as_ptr().cast(),
            _ => return EOPNOTSUPP,
        }
    } else if attr == PIN_LABEL {
        let Some(i) = pin_index(kind, channel) else { return EOPNOTSUPP };
        if slot.sample().get().source == 0 { slot.refresh(); }
        let labels = match slot.sample().get().source {
            2 => [c"12vhpwr_pin1", c"12vhpwr_pin2", c"12vhpwr_pin3", c"12vhpwr_pin4", c"12vhpwr_pin5", c"12vhpwr_pin6"],
            1 => [c"pwr_rail1", c"pwr_rail2", c"pwr_rail3", c"pwr_rail4", c"pwr_rail5", c"pwr_rail6"],
            _ => [c"pwr_ch1", c"pwr_ch2", c"pwr_ch3", c"pwr_ch4", c"pwr_ch5", c"pwr_ch6"],
        };
        labels[i].as_ptr().cast()
    } else { return EOPNOTSUPP };
    unsafe { out.write(label) };
    0
}

fn temperature_label(parent: *mut bindings::device) -> *const c_char {
    unsafe {
        if bindings::dev_is_pci(parent) {
            let pci = parent.cast::<u8>().sub(core::mem::offset_of!(bindings::pci_dev, dev))
                .cast::<bindings::pci_dev>();
            if (*pci).vendor == 0x10de && (*pci).device == 0x15f8 {
                return c"PH400 live TSENSE".as_ptr().cast();
            }
        }
    }
    c"nvdriver live TSENSE".as_ptr().cast()
}

unsafe extern "C" fn read(
    dev: *mut bindings::device,
    kind: u32,
    attr: u32,
    channel: i32,
    out: *mut c_long,
) -> i32 {
    let slot = unsafe { bindings::dev_get_drvdata(dev).cast::<Slot>().as_ref() };
    let Some(slot) = slot else { return EINVAL };
    #[cfg(nv_rs_unified)]
    {
        let mut guard = slot.sample();
        if slot.matches(0) { return ENODATA; }
        let worker = &guard.get().worker;
        if !worker.parent.is_null() {
            let channel_read = match (kind, attr, channel) {
                (TEMPERATURE, TEMP_INPUT, 0) => Some(HwmonChannel::Die),
                (TEMPERATURE, TEMP_INPUT, 1) => Some(HwmonChannel::Hotspot),
                (TEMPERATURE, TEMP_INPUT, 2) => Some(HwmonChannel::Hbm),
                (TEMPERATURE, TEMP_MAX_ALARM, 0) => Some(HwmonChannel::MaxAlarm),
                (POWER, POWER_INPUT, 0) => Some(HwmonChannel::Power),
                (POWER, POWER_INPUT, 1) => Some(HwmonChannel::PcieSlot),
                (POWER, POWER_INPUT, 2) => Some(HwmonChannel::PcieExt),
                (POWER, POWER_AVERAGE, 0) => return ENODATA,
                _ => None,
            };
            let limit = kind == TEMPERATURE && channel == 0 && matches!(attr, TEMP_MAX | TEMP_CRIT);
            if channel_read.is_some() || limit || matches!(kind, FAN | PWM | VOLTAGE) {
                if !worker.ready || !worker.connected() { return ENODATA; }
                if channel_read.is_some() || limit {
                    let value = if let Some(source) = channel_read {
                        worker.reading(source)
                    } else {
                        worker.limits.map(|(max, crit)| i64::from(if attr == TEMP_MAX { max } else { crit }))
                    };
                    let Some(value) = value else { return ENODATA };
                    // SAFETY: hwmon supplies a writable long for this read.
                    unsafe { out.write(value as c_long) };
                    return 0;
                }
            }
        }
    }
    if let Some(index) = fan_index(kind, attr, channel) {
        // Directly published fan samples must not trigger an active poll.
        let mut guard = slot.sample();
        if slot.matches(0) { return ENODATA; }
        let ttl = unsafe { bindings::__msecs_to_jiffies(2000) };
        return match guard.get().fan_value(index, jiffies(), ttl) {
            Ok(value) => { unsafe { out.write(value as c_long) }; 0 }
            Err(rc) => rc,
        };
    }
    if let Some(i) = pin_index(kind, channel) {
        slot.refresh();
        let mut guard = slot.sample();
        let sample = guard.get();
        let ttl = unsafe { bindings::__msecs_to_jiffies(2000) };
        if slot.matches(0) || sample.pin_mask & (1 << i) == 0
            || sample.value(Metric::Pins, jiffies(), ttl).is_err() { return ENODATA; }
        let value = match (kind, attr) {
            (VOLTAGE, VOLTAGE_INPUT) => sample.voltages[i],
            (CURRENT, 1) => sample.currents[i],
            (CURRENT, PIN_CRIT) if sample.source == 2 => 9500,
            _ => return ENODATA,
        };
        unsafe { out.write(value as c_long) };
        return 0;
    }
    let metric = match (kind, attr, channel) {
        (TEMPERATURE, TEMP_INPUT, 1) => Metric::Hotspot,
        (TEMPERATURE, TEMP_INPUT, 2) => Metric::MemoryTemp,
        (_, _, 0) => match metric(kind, attr) {
            Some(m) => m,
            None => return EOPNOTSUPP,
        },
        _ => return EINVAL,
    };
    let reading = slot.read_metric(metric);
    match reading {
        Ok(value) => {
            unsafe { out.write(value as c_long) };
            0
        }
        Err(error) => error,
    }
}

unsafe fn show(dev: *mut bindings::device, buf: *mut c_char, metric: Metric) -> isize {
    let slot = unsafe { bindings::dev_get_drvdata(dev).cast::<Slot>().as_ref() };
    let Some(slot) = slot else {
        return EINVAL as isize;
    };
    let reading = slot.read_metric(metric);
    match reading {
        Ok(value) => {
            let fmt = if matches!(metric, Metric::Pstate) {
                c"P%d\n"
            } else {
                c"%d\n"
            };
            unsafe { bindings::sysfs_emit(buf, fmt.as_ptr().cast(), value as i32) as isize }
        }
        Err(error) => error as isize,
    }
}

macro_rules! extra {
    ($attr:ident, $callback:ident, $name:literal, $metric:ident) => {
        unsafe extern "C" fn $callback(
            dev: *mut bindings::device,
            _: *mut bindings::device_attribute,
            buf: *mut c_char,
        ) -> isize {
            unsafe { show(dev, buf, Metric::$metric) }
        }
        static mut $attr: bindings::device_attribute = bindings::device_attribute {
            attr: bindings::attribute {
                name: concat!($name, "\0").as_ptr().cast(),
                mode: 0o444,
                ..unsafe { MaybeUninit::zeroed().assume_init() }
            },
            __bindgen_anon_1: bindings::device_attribute__bindgen_ty_1 {
                show: Some($callback),
            },
            ..unsafe { MaybeUninit::zeroed().assume_init() }
        };
    };
}

extra!(GPC_CLOCK, show_gpc, "gpc_clock_mhz", GpcClock);
extra!(MEM_CLOCK, show_mem, "mem_clock_mhz", MemClock);
extra!(GPU_UTIL, show_gpu_util, "gpu_util_pct", GpuUtilization);
extra!(MEM_UTIL, show_mem_util, "mem_util_pct", MemUtilization);
extra!(PSTATE, show_pstate, "pstate", Pstate);

static mut ATTRS: [*mut bindings::attribute; 6] = [
    unsafe { &raw mut GPC_CLOCK.attr },
    unsafe { &raw mut MEM_CLOCK.attr },
    unsafe { &raw mut GPU_UTIL.attr },
    unsafe { &raw mut MEM_UTIL.attr },
    unsafe { &raw mut PSTATE.attr },
    ptr::null_mut(),
];
static mut EXTRA_GROUP: bindings::attribute_group = bindings::attribute_group {
    __bindgen_anon_2: bindings::attribute_group__bindgen_ty_2 {
        attrs: (&raw mut ATTRS).cast(),
    },
    ..unsafe { MaybeUninit::zeroed().assume_init() }
};
static mut GROUPS: [*const bindings::attribute_group; 2] = [&raw const EXTRA_GROUP, ptr::null()];

#[no_mangle]
pub(crate) extern "C" fn nv_rs_hwmon_register_dev(parent: *mut c_void, gpu_id: u32) -> i32 {
    register_device(parent.cast(), gpu_id, PollSource::Gsp)
}

/// Register Tegra hwmon while the platform owner holds its clock enabled.
/// The caller unregisters and drains hwmon before releasing the clock.
#[cfg(all(nv_rs_unified, CONFIG_COMMON_CLK))]
pub(crate) unsafe fn register_gv11b(
    parent: *mut bindings::device,
    gpu_id: u32,
    clock: Option<core::ptr::NonNull<bindings::clk>>,
) -> i32 {
    register_device(parent, gpu_id, PollSource::Gv11b(clock))
}

fn register_device(parent: *mut bindings::device, gpu_id: u32, source: PollSource) -> i32 {
    if parent.is_null() {
        return EINVAL;
    }
    let _registry = registry();
    let mut free = None;
    for slot in slots() {
        match unsafe { slot.registration.get().read() } {
            Registration::Free if free.is_none() => free = Some(slot),
            Registration::Live {
                parent: existing, ..
            }
            | Registration::Retiring { parent: existing }
                if parent == existing =>
            {
                return -(bindings::EEXIST as i32)
            }
            _ => {}
        }
    }
    let Some(slot) = free else {
        return -(bindings::ENOSPC as i32);
    };
    {
        let mut locked = slot.sample();
        *locked.get() = Snapshot::EMPTY;
        // SAFETY: registration holds the parent and only PCI devices are cast.
        if unsafe { bindings::dev_is_pci(parent) } {
            // SAFETY: parent is the embedded dev of the PCI device just checked.
            let pci = unsafe { &*parent.cast::<u8>().sub(core::mem::offset_of!(bindings::pci_dev, dev))
                .cast::<bindings::pci_dev>() };
            if pci.vendor == 0x10de && matches!(pci.device, 0x1dba | 0x1db4) {
                locked.get().worker.parent = parent;
            }
        }
        #[cfg(all(nv_rs_unified, CONFIG_COMMON_CLK))]
        if matches!(source, PollSource::Gv11b(_)) {
            locked.get().publish(&gv11b_sample(None), jiffies());
        }
        unsafe { slot.poll_source.get().write(source) };
        let Some(generation) = REGISTRATION.load(Ordering::Relaxed).checked_add(1) else {
            return -(bindings::EOVERFLOW as i32);
        };
        slot.generation.store(generation, Ordering::Relaxed);
        slot.key.store(key(gpu_id), Ordering::Release);
        REGISTRATION.store(generation, Ordering::Release);
    }
    unsafe { slot.label.get().write(temperature_label(parent)) };
    let hwmon = unsafe {
        hwmon_device_register_with_info(
            parent.cast(),
            c"nvdriver".as_ptr().cast(),
            ptr::from_ref(slot).cast_mut().cast(),
            &raw const CHIP_INFO,
            (&raw const GROUPS).cast(),
        )
    };
    let encoded = hwmon.addr() as isize;
    if (-(bindings::MAX_ERRNO as isize)..0).contains(&encoded) {
        let _sample = slot.sample();
        slot.key.store(0, Ordering::Release);
        return encoded as i32;
    }
    unsafe {
        slot.registration.get().write(Registration::Live {
            parent,
            hwmon: hwmon.cast(),
        })
    };
    drop(_registry);
    #[cfg(nv_rs_unified)]
    crate::rmapi_node::nv_rs_rmapi_hwmon_registered(gpu_id);
    0
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_hwmon_unregister_dev(parent: *mut c_void) {
    unregister_device(parent.cast());
}

pub(crate) fn unregister_device(parent: *mut bindings::device) {
    if parent.is_null() {
        return;
    }
    let retiring = {
        let _registry = registry();
        slots().iter().find_map(|slot| {
            if let Registration::Live {
                parent: existing,
                hwmon,
            } = unsafe { slot.registration.get().read() }
            {
                if existing == parent {
                    let _sample = slot.sample();
                    slot.key.store(0, Ordering::Release);
                    unsafe {
                        slot.registration
                            .get()
                            .write(Registration::Retiring { parent })
                    };
                    return Some((slot, hwmon));
                }
            }
            None
        })
    };
    if let Some((slot, hwmon)) = retiring {
        // Sysfs drains readers before the slot can be assigned to a new GPU.
        // Holding REGISTRY_LOCK across unregister would block other operations.
        unsafe { hwmon_device_unregister(hwmon.cast()) };
        #[cfg(nv_rs_unified)]
        unsafe { bindings::cancel_delayed_work_sync(slot.observer.get()) };
        let _registry = registry();
        unsafe { slot.registration.get().write(Registration::Free) };
    }
}

pub(crate) fn update_fan(gpu: u32, pwm: Option<u32>, rpm: Option<u32>) {
    with_gpu(gpu, |cache| {
        if cache.worker.parent.is_null() || cache.worker.connected() {
            cache.publish_fan(pwm, rpm, jiffies());
        }
    });
}

fn with_gpu(gpu_id: u32, mut update: impl FnMut(&mut Snapshot)) {
    let ceiling = REGISTRATION.load(Ordering::Acquire);
    let key = key(gpu_id);
    for slot in slots() {
        if slot.serves(key, ceiling) {
            let mut sample = slot.sample();
            // Recheck under the lock in case unregister recycled the slot.
            if slot.serves(key, ceiling) {
                update(sample.get());
                return;
            }
        }
    }
}

#[cfg(not(nv_rs_unified))]
#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_hwmon_update_sample(gpu_id: u32, sample: *const Sample) {
    // SAFETY: the standalone adapter provides a live sample or null.
    if let Some(sample) = unsafe { sample.as_ref() } {
        publish_sample(gpu_id, sample);
    }
}

pub(crate) fn publish_sample(gpu_id: u32, sample: &Sample) {
    if sample.valid_mask != 0 {
        with_gpu(gpu_id, |current| current.publish(sample, jiffies()));
    }
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_hwmon_mark_polled(gpu_id: u32) {
    with_gpu(gpu_id, |current| current.last_poll = Some(jiffies()));
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_hwmon_update(
    gpu_id: u32,
    temp_c: u32,
    power_mw: u32,
    volt_uv: u32,
    gpc_mhz: u32,
    mem_mhz: u32,
    gpu_util_pct: u32,
    mem_util_pct: u32,
) {
    let mut sample = Sample {
        valid_mask: Metric::GpuUtilization.bit() | Metric::MemUtilization.bit(),
        gpu_util_pct: gpu_util_pct.min(100),
        mem_util_pct: mem_util_pct.min(100),
        ..Sample::default()
    };
    if (1..=150).contains(&temp_c) {
        sample.temp_mc = (temp_c as i32).wrapping_mul(1000);
        sample.valid_mask |= Metric::Temperature.bit();
    }
    if power_mw > 0 {
        sample.power_uw = u64::from(power_mw) * 1000;
        sample.valid_mask |= Metric::Power.bit();
    }
    if volt_uv >= 1000 {
        sample.volt_mv = volt_uv / 1000;
        sample.valid_mask |= Metric::Voltage.bit();
    }
    if gpc_mhz > 0 {
        sample.gpc_mhz = gpc_mhz.min(i32::MAX as u32);
        sample.valid_mask |= Metric::GpcClock.bit();
    }
    if mem_mhz > 0 {
        sample.mem_mhz = mem_mhz.min(i32::MAX as u32);
        sample.valid_mask |= Metric::MemClock.bit();
    }
    publish_sample(gpu_id, &sample);
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_hwmon_set_limits(gpu_id: u32, power_cap_mw: u32, max_c: u32, crit_c: u32) {
    let mut sample = Sample::default();
    if power_cap_mw != 0 {
        sample.power_cap_uw = u64::from(power_cap_mw) * 1000;
        sample.valid_mask |= Metric::PowerCap.bit();
    }
    if max_c != 0 {
        sample.temp_max_mc = (max_c.min((i32::MAX / 1000) as u32) as i32).wrapping_mul(1000);
        sample.valid_mask |= Metric::TemperatureMax.bit();
    }
    if crit_c != 0 {
        sample.temp_crit_mc = (crit_c.min((i32::MAX / 1000) as u32) as i32).wrapping_mul(1000);
        sample.valid_mask |= Metric::TemperatureCrit.bit();
    }
    publish_sample(gpu_id, &sample);
}


/// Clear a stale live reading and invalidate polls that raced the change.
fn invalidate_live(gpu: u32, metric: Metric) {
    with_gpu(gpu, |current| {
        current.valid &= !metric.bit();
        current.values[metric as usize] = 0;
        let publication = &mut current.publications[metric as usize];
        *publication = publication.wrapping_add(1);
    });
}

pub(crate) fn invalidate_mem_clock(gpu: u32) {
    invalidate_live(gpu, Metric::MemClock);
}

pub(crate) fn invalidate_voltage(gpu: u32) {
    invalidate_live(gpu, Metric::Voltage);
}

pub(crate) fn bound_source(gpu_id: u32) -> u8 {
    let mut source = 0;
    with_gpu(gpu_id, |sample| source = sample.source);
    source
}
#[cfg(nv_rs_unified)]
pub(crate) use crate::gpu_owner_native::params::pins_mode;
#[cfg(not(nv_rs_unified))]
fn pins_mode() -> u32 { 0 }
