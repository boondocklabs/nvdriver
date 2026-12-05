// SPDX-License-Identifier: MIT

//! Linux clock primitives used by the nvdriver Rust core.

#[cfg(nv_rs_clock_host)]
use crate::bindings;
#[cfg(not(nv_rs_clock_host))]
use kernel::bindings;

/// Return the monotonic kernel time in nanoseconds.
#[unsafe(no_mangle)]
pub extern "C" fn nv_rs_clock_monotonic_ns() -> u64 {
    // SAFETY: ktime_get is safe outside NMI context; callers use process or
    // ordinary interrupt context. Linux ktime_t is nanoseconds.
    unsafe { bindings::ktime_get() as u64 }
}

/// Return the resolution of one kernel tick in nanoseconds.
#[unsafe(no_mangle)]
pub extern "C" fn nv_rs_clock_tick_resolution_ns() -> u64 {
    // The C adapter calculated jiffies_to_usecs(1) * NSEC_PER_USEC.
    // TICK_USEC is generated from this kernel's HZ value.
    (bindings::TICK_USEC as u64) * (bindings::NSEC_PER_USEC as u64)
}

/// Write wall clock seconds and microseconds to optional outputs.
///
/// # Safety
/// Non-null outputs must each point to a writable `u32`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nv_rs_clock_system_time(seconds: *mut u32, microseconds: *mut u32) {
    let mut now = core::mem::MaybeUninit::<bindings::timespec64>::uninit();
    // SAFETY: `now` is a writable timespec64 and the kernel initializes it.
    unsafe { bindings::ktime_get_real_ts64(now.as_mut_ptr()) };
    // SAFETY: The call above initializes the full timespec64.
    let now = unsafe { now.assume_init() };
    if !seconds.is_null() {
        // SAFETY: Caller supplies a writable output when non-null.
        unsafe { *seconds = now.tv_sec as u32 };
    }
    if !microseconds.is_null() {
        // SAFETY: Caller supplies a writable output when non-null.
        unsafe { *microseconds = (now.tv_nsec / bindings::NSEC_PER_USEC as isize) as u32 };
    }
}
