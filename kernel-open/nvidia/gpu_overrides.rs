// SPDX-License-Identifier: MIT
//! Live GSP controls. Linux holds the module parameter mutex in set/get.
//! Workers release it before acquiring RMAPI (the reverse order is allowed).
use super::*;
use crate::nv_rs_core::gpu::{gsp_clk_offset as clk, hbm_clock as maps};
use crate::rmapi_ioctl_native::rmapi_globals::with_node_lock;
use core::sync::atomic::AtomicBool;
use kernel::{bindings as b, static_lock_class};

scalar!(
    ALLOW,
    allowed,
    "allow_laptop_tgp_override",
    bool,
    "bool",
    param_ops_bool,
    false,
    0o444,
    "Allow AC-only laptop TGP override within firmware limits"
);

static CONFIGURED: AtomicBool = AtomicBool::new(false);
static TGP_GEN: AtomicU32 = AtomicU32::new(0);
static mut CLOCK_WORK: b::delayed_work = unsafe { core::mem::zeroed() };
static mut POWER_WORK: b::delayed_work = unsafe { core::mem::zeroed() };

#[derive(Default)]
struct Job {
    sequence: u32,
    retries: u8,
}
struct Controls {
    live: bool,
    clock: Job,
    power: Job,
    target: u32,
    epoch: u32,
    budget: u32,
    failed: bool,
    gpc: i32,
    mem: i32,
    max: u32,
    maps: [[u8; 256]; 3],
    lengths: [usize; 3],
}
static mut STATE: Controls = unsafe { core::mem::zeroed() };

fn locked<T>(f: impl FnOnce(&mut Controls) -> T) -> T {
    // SAFETY: all accesses are serialized by this mutex, including sysfs callbacks.
    unsafe {
        b::kernel_param_lock(&raw mut bindings::__this_module);
        let result = f(&mut *(&raw mut STATE));
        b::kernel_param_unlock(&raw mut bindings::__this_module);
        result
    }
}
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Clock,
    Power,
}
impl Kind {
    fn work(self) -> *mut b::delayed_work {
        match self {
            Self::Clock => &raw mut CLOCK_WORK,
            Self::Power => &raw mut POWER_WORK,
        }
    }
    fn job(self, s: &mut Controls) -> &mut Job {
        match self {
            Self::Clock => &mut s.clock,
            Self::Power => &mut s.power,
        }
    }
    fn kick(self, s: &mut Controls) {
        let job = self.job(s);
        job.sequence = job.sequence.wrapping_add(1);
        job.retries = 0;
        if s.live {
            unsafe {
                b::mod_delayed_work_on(CPU, b::system_percpu_wq, self.work(), 0);
            }
        }
    }
    fn retry(self, s: &mut Controls, fresh: bool) {
        if !s.live {
            return;
        }
        let job = self.job(s);
        if fresh {
            job.retries = 0
        }
        let delay = match job.retries {
            0..=4 => 250u32 << job.retries,
            _ if self == Self::Power => 5000,
            _ => return,
        };
        if unsafe {
            b::queue_delayed_work_on(
                CPU,
                b::system_percpu_wq,
                self.work(),
                b::__msecs_to_jiffies(delay),
            )
        } {
            job.retries = job.retries.saturating_add(1)
        }
    }
}
const CPU: i32 = b::wq_misc_consts_WORK_CPU_UNBOUND as i32;
pub(crate) fn retry_clock() {
    locked(|s| Kind::Clock.retry(s, false))
}
pub(crate) fn retry_tgp(fresh: bool) {
    locked(|s| Kind::Power.retry(s, fresh))
}
pub(crate) fn configured() -> bool {
    CONFIGURED.load(Ordering::Acquire)
}
pub(crate) fn tgp_gen() -> u32 {
    TGP_GEN.load(Ordering::Acquire)
}
#[cfg(not(nv_rs_edu_guest))]
pub(crate) fn tgp_snapshot() -> crate::ga10x::LaptopTgpSnapshot {
    locked(|s| crate::ga10x::LaptopTgpSnapshot {
        gen_id: tgp_gen(),
        allow_override: allowed(),
        raw_target_mw: if allowed() { s.target } else { 0 },
        failclosed_epoch: s.epoch,
        budget_gen: s.budget,
    })
}

pub(crate) fn clock_targets(
    bdf: Option<crate::pci_adapter_native::Bdf>,
) -> (u32, clk::ClockOverrideTargets) {
    locked(|s| {
        let map = |i: usize| &s.maps[i][..s.lengths[i]];
        let target = match bdf {
            Some(id) => clk::resolve_clock_override_targets(
                id.domain,
                id.bus,
                id.slot,
                id.function,
                s.gpc,
                map(0),
                s.mem,
                map(1),
                s.max,
                map(2),
            ),
            None => clk::ClockOverrideTargets {
                gpc_offset_mhz: s.gpc,
                mem_offset_mhz: s.mem,
                gpc_max_mhz: s.max,
            },
        };
        (s.clock.sequence, target)
    })
}
pub(crate) fn transition(fresh: bool, failed: bool) {
    if !allowed() {
        return;
    }
    locked(|s| {
        if failed {
            s.epoch = s.epoch.wrapping_add(1)
        }
        let reset = fresh || failed != s.failed;
        s.failed = failed;
        if reset {
            s.budget = s.budget.wrapping_add(1);
            Kind::Power.kick(s)
        } else if failed {
            s.power.sequence = s.power.sequence.wrapping_add(1);
            Kind::Power.retry(s, false)
        }
    })
}
unsafe extern "C" fn run(work: *mut b::work_struct) {
    let kind = if work == unsafe { &raw mut CLOCK_WORK.work } {
        Kind::Clock
    } else {
        Kind::Power
    };
    let Some(seq) = locked(|s| s.live.then(|| kind.job(s).sequence)) else {
        return;
    };
    #[cfg(not(nv_rs_edu_guest))]
    {
        use crate::ga10x::{self, LaptopTgpSyncOutcome as Outcome};
        let result = with_node_lock(|| match kind {
            Kind::Clock if ga10x::sync_clock_overrides() => Outcome::Settled,
            Kind::Clock => Outcome::RetryApply,
            Kind::Power => ga10x::sync_laptop_tgp_overrides(),
        });
        locked(|s| {
            if kind.job(s).sequence != seq {
                return;
            }
            match result {
                Outcome::Settled => kind.job(s).retries = 0,
                other => kind.retry(s, other == Outcome::RetryApplyFresh),
            }
        });
    }
}
pub(crate) fn start() {
    for (kind, name) in [(Kind::Clock, c"nv_rs_clock"), (Kind::Power, c"nv_rs_tgp")] {
        let w = kind.work();
        unsafe {
            b::init_work_with_key(
                &raw mut (*w).work,
                Some(run),
                false,
                name.as_ptr().cast(),
                static_lock_class!().as_ptr(),
            );
            b::timer_init_key(
                &raw mut (*w).timer,
                Some(b::delayed_work_timer_fn),
                b::TIMER_IRQSAFE,
                name.as_ptr().cast(),
                static_lock_class!().as_ptr(),
            );
        }
    }
    locked(|s| {
        s.live = true;
        if configured() {
            Kind::Clock.kick(s)
        }
        if allowed() && s.target != 0 {
            Kind::Power.kick(s)
        }
    })
}
pub(crate) fn stop() {
    locked(|s| s.live = false);
    // A running worker can be waiting to take the parameter lock.
    unsafe {
        b::cancel_delayed_work_sync(&raw mut CLOCK_WORK);
        b::cancel_delayed_work_sync(&raw mut POWER_WORK);
    }
}

#[derive(Clone, Copy)]
enum Field {
    Gpc,
    Memory,
    Ceiling,
    Map(usize),
    Target,
}
impl Field {
    fn set(self, s: &mut Controls, val: &[u8]) -> Result<(), i32> {
        let invalid = -(b::EINVAL as i32);
        let number = || core::str::from_utf8(val.trim_ascii()).map_err(|_| invalid);
        match self {
            Self::Gpc => s.gpc = number()?.parse().map_err(|_| invalid)?,
            Self::Memory => s.mem = number()?.parse().map_err(|_| invalid)?,
            Self::Ceiling => {
                let v = number()?.parse().map_err(|_| invalid)?;
                if clk::clamp_gpc_clk_max_mhz(v) != v {
                    return Err(invalid);
                }
                s.max = v;
            }
            Self::Map(i) => {
                let val = val.trim_ascii();
                if val.len() >= 256 || !maps::valid_clock_map(val, i != 2) {
                    return Err(invalid);
                }
                for (dst, &byte) in s.maps[i].iter_mut().zip(val) {
                    unsafe { ptr::write_volatile(dst, byte) };
                }
                s.lengths[i] = val.len();
            }
            Self::Target => {
                let v = number()?.parse::<u32>().map_err(|_| invalid)?;
                if v > 1_000_000 {
                    return Err(invalid);
                }
                if v != 0 && s.live && !allowed() {
                    return Err(-(b::EPERM as i32));
                }
                s.target = v;
                s.budget = s.budget.wrapping_add(1);
                s.failed = false;
                TGP_GEN.fetch_add(1, Ordering::Release);
                Kind::Power.kick(s);
                return Ok(());
            }
        }
        CONFIGURED.store(
            s.gpc != 0 || s.mem != 0 || s.max != 0 || s.lengths != [0; 3],
            Ordering::Release,
        );
        Kind::Clock.kick(s);
        Ok(())
    }
}
unsafe extern "C" fn write_control(val: *const c_char, kp: *const b::kernel_param) -> i32 {
    if val.is_null() {
        return -(b::EINVAL as i32);
    }
    unsafe {
        let field = *(*kp).__bindgen_anon_1.arg.cast::<Field>();
        field
            .set(
                &mut *(&raw mut STATE),
                core::ffi::CStr::from_ptr(val.cast()).to_bytes(),
            )
            .err()
            .unwrap_or(0)
    }
}
unsafe extern "C" fn read_control(buf: *mut c_char, kp: *const b::kernel_param) -> i32 {
    unsafe {
        let s = &*(&raw const STATE);
        match *(*kp).__bindgen_anon_1.arg.cast::<Field>() {
            Field::Gpc => b::sprintf(buf, c"%d\n".as_ptr().cast(), s.gpc),
            Field::Memory => b::sprintf(buf, c"%d\n".as_ptr().cast(), s.mem),
            Field::Ceiling => b::sprintf(buf, c"%u\n".as_ptr().cast(), s.max),
            Field::Target => b::sprintf(
                buf,
                c"%u\n".as_ptr().cast(),
                if allowed() { s.target } else { 0u32 },
            ),
            Field::Map(i) => b::sprintf(
                buf,
                c"%.*s\n".as_ptr().cast(),
                s.lengths[i] as i32,
                s.maps[i].as_ptr(),
            ),
        }
    }
}
static OPS: b::kernel_param_ops = b::kernel_param_ops {
    set: Some(write_control),
    get: Some(read_control),
    ..unsafe { core::mem::zeroed() }
};
macro_rules! control {
    ($name:literal,$field:expr,$desc:literal) => {
        const _: () = {
            static FIELD: Field = $field;
            parameter!(
                $name,
                0o644,
                &OPS,
                (&raw const FIELD).cast_mut().cast(),
                $desc
            );
        };
    };
}
control!(
    "gpc_clk_offset_mhz",
    Field::Gpc,
    "Signed GPC clock offset in MHz"
);
control!(
    "mem_clk_offset_mhz",
    Field::Memory,
    "Signed memory clock offset in MHz"
);
control!(
    "gpc_clk_max_mhz",
    Field::Ceiling,
    "GPC clock ceiling in MHz (0 or 210..5000)"
);
control!(
    "gpc_clk_offset_map",
    Field::Map(0),
    "Per-BDF GPC offsets in MHz"
);
control!(
    "mem_clk_offset_map",
    Field::Map(1),
    "Per-BDF memory offsets in MHz"
);
control!(
    "gpc_clk_max_map",
    Field::Map(2),
    "Per-BDF GPC ceilings in MHz"
);
control!(
    "laptop_tgp_target_mw",
    Field::Target,
    "Laptop AC power target in mW (0 restores the OEM limit)"
);
