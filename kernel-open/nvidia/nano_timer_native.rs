// SPDX-License-Identifier: MIT

//! Linux hrtimer and jiffy timers for the Rust event owners.

use core::{alloc::Layout, cell::UnsafeCell, ffi::c_void, ptr};
use kernel::{
    alloc::{
        allocator::Kmalloc,
        flags::{__GFP_ZERO, GFP_KERNEL},
        Allocator, KBox, NumaNode,
    },
    bindings,
    ffi::c_ulong,
    static_lock_class,
    types::Opaque,
};

unsafe extern "C" {



}

type Callback = unsafe extern "C" fn(*mut c_void);

struct State {
    stopping: bool,
    closed: bool,
}

struct Timer {
    highres: Opaque<bindings::hrtimer>,
    jiffy: Opaque<bindings::timer_list>,
    use_jiffies: bool,
    stop_lock: Opaque<bindings::mutex>,
    irq_lock: Opaque<bindings::spinlock_t>,
    state: UnsafeCell<State>,
    callback: Callback,
    payload: *mut c_void,
}

struct StateGuard<'a> {
    timer: &'a Timer,
    flags: c_ulong,
}

impl StateGuard<'_> {
    fn state(&mut self) -> &mut State {
        // SAFETY: The IRQ-saving lock grants exclusive access until drop.
        unsafe { &mut *self.timer.state.get() }
    }
}

impl Drop for StateGuard<'_> {
    fn drop(&mut self) {
        unsafe { nv_rs_thread_unlock(self.timer.irq_lock.get().cast(), self.flags) };
    }
}

struct StopGuard<'a>(&'a Timer);

impl Drop for StopGuard<'_> {
    fn drop(&mut self) {
        unsafe { bindings::mutex_unlock(self.0.stop_lock.get()) };
    }
}

impl Timer {
    fn lock_state(&self) -> StateGuard<'_> {
        StateGuard {
            timer: self,
            flags: unsafe { nv_rs_thread_lock(self.irq_lock.get().cast()) },
        }
    }

    fn lock_stop(&self) -> StopGuard<'_> {
        unsafe { bindings::mutex_lock(self.stop_lock.get()) };
        StopGuard(self)
    }

    fn cancel_sync(&self, _: &StopGuard<'_>) -> u32 {
        // SAFETY: A stop lock holder excludes other cancellations and the
        // stopping bit prevents rearming until the current callback finishes.
        let active = unsafe {
            if self.use_jiffies {
                bindings::timer_delete_sync(self.jiffy.get())
            } else {
                bindings::hrtimer_cancel(self.highres.get())
            }
        };
        u32::from(active != 0)
    }
}

unsafe extern "C" fn fire_highres(timer: *mut bindings::hrtimer) -> bindings::hrtimer_restart {
    // SAFETY: Only the embedded timer is registered with this function.
    let owner = kernel::container_of!(timer.cast::<Opaque<bindings::hrtimer>>(), Timer, highres);
    // The caller retains callback and payload until synchronous cancel.
    unsafe { ((*owner).callback)((*owner).payload) };
    bindings::hrtimer_restart::HRTIMER_NORESTART
}

unsafe extern "C" fn fire_jiffy(timer: *mut bindings::timer_list) {
    // SAFETY: Only the embedded timer is registered with this function.
    let owner = kernel::container_of!(timer.cast::<Opaque<bindings::timer_list>>(), Timer, jiffy);
    unsafe { ((*owner).callback)((*owner).payload) };
}

/// Allocate zeroed payload storage in process context.
#[no_mangle]
pub extern "C" fn nv_rs_nano_payload_alloc(bytes: usize) -> *mut c_void {
    if bytes == 0 || !unsafe { nv_rs_clock_store_process_context() } {
        return ptr::null_mut();
    }
    let Ok(layout) = Layout::from_size_align(bytes, 1) else {
        return ptr::null_mut();
    };
    Kmalloc::alloc(layout, GFP_KERNEL | __GFP_ZERO, NumaNode::NO_NODE)
        .map_or(ptr::null_mut(), |allocation| {
            allocation.as_ptr().cast::<u8>().cast()
        })
}

/// Free payload storage from nv_rs_nano_payload_alloc.
/// # Safety
/// The caller owns the allocation, or supplies null.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_nano_payload_free(payload: *mut c_void) {
    unsafe { bindings::kfree(payload.cast_const()) };
}

unsafe fn create(
    callback: Option<Callback>,
    payload: *mut c_void,
    out: *mut *mut c_void,
    jiffies: bool,
) -> i32 {
    if out.is_null() {
        return -(bindings::EINVAL as i32);
    }
    unsafe { out.write(ptr::null_mut()) };
    let Some(callback) = callback else {
        return -(bindings::EINVAL as i32);
    };
    if payload.is_null() {
        return -(bindings::EINVAL as i32);
    }
    if !unsafe { nv_rs_clock_store_process_context() } {
        return -(bindings::EWOULDBLOCK as i32);
    }
    let Ok(timer) = KBox::new(
        Timer {
            highres: Opaque::uninit(),
            jiffy: Opaque::uninit(),
            use_jiffies: jiffies,
            stop_lock: Opaque::uninit(),
            irq_lock: Opaque::uninit(),
            state: UnsafeCell::new(State {
                stopping: false,
                closed: false,
            }),
            callback,
            payload,
        },
        GFP_KERNEL,
    ) else {
        return -(bindings::ENOMEM as i32);
    };
    // SAFETY: The object is initialized at its stable heap address before publication.
    unsafe {
        bindings::__mutex_init(
            timer.stop_lock.get(),
            c"nv_rs_nano_stop_lock".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
        bindings::__spin_lock_init(
            timer.irq_lock.get(),
            c"nv_rs_nano_irq_lock".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
        if jiffies {
            bindings::timer_init_key(
                timer.jiffy.get(),
                Some(fire_jiffy),
                0,
                c"nv_rs_nano_jiffy".as_ptr().cast(),
                static_lock_class!().as_ptr(),
            );
        } else {
            bindings::hrtimer_setup(
                timer.highres.get(),
                Some(fire_highres),
                bindings::CLOCK_MONOTONIC as _,
                bindings::hrtimer_mode_HRTIMER_MODE_REL,
            );
        }
        out.write(KBox::into_raw(timer).cast());
    }
    0
}

/// Create a high resolution timer.
/// # Safety
/// A non-null out is writable. The callback and payload stay live through destroy.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_nano_create(
    callback: Option<Callback>,
    payload: *mut c_void,
    out: *mut *mut c_void,
) -> i32 {
    unsafe { create(callback, payload, out, false) }
}

/// Create a timer using Linux's jiffy clock.
/// # Safety
/// A non-null out is writable. The callback and payload stay live through destroy.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_nano_create_jiffy(
    callback: Option<Callback>,
    payload: *mut c_void,
    out: *mut *mut c_void,
) -> i32 {
    unsafe { create(callback, payload, out, true) }
}

/// Arm a live timer. May be called in interrupt context.
/// # Safety
/// A non-null pointer must be live and must not race destruction.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_nano_start(timer: *mut c_void, ns: u64) -> i32 {
    let Some(timer) = (unsafe { timer.cast::<Timer>().as_ref() }) else {
        return -(bindings::EINVAL as i32);
    };
    let mut guard = timer.lock_state();
    let state = guard.state();
    if state.closed || state.stopping {
        return -(bindings::EBUSY as i32);
    }
    unsafe {
        if timer.use_jiffies {
            // The stock path truncates to u32 microseconds before rounding to ticks.
            let ticks = bindings::__usecs_to_jiffies((ns / 1000) as u32);
            let now = (&raw const bindings::jiffies).read_volatile();
            bindings::mod_timer(timer.jiffy.get(), now.wrapping_add(ticks));
        } else {
            let ns = ns.min(i64::MAX as u64) as i64;
            bindings::hrtimer_start_range_ns(
                timer.highres.get(),
                ns,
                0,
                bindings::hrtimer_mode_HRTIMER_MODE_REL,
            );
        }
    }
    0
}

/// Stop a timer and report whether it was queued.
/// # Safety
/// A non-null timer must be live and a non-null output writable. The callback
/// must never call this function synchronously for its own timer.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_nano_cancel(timer: *mut c_void, was_active: *mut u32) -> i32 {
    if timer.is_null() || was_active.is_null() {
        return -(bindings::EINVAL as i32);
    }
    if !unsafe { nv_rs_clock_store_process_context() } {
        return -(bindings::EWOULDBLOCK as i32);
    }
    let timer = unsafe { &*timer.cast::<Timer>() };
    let stop = timer.lock_stop();
    {
        let mut irq = timer.lock_state();
        if irq.state().closed {
            return -(bindings::EINVAL as i32);
        }
        irq.state().stopping = true;
    }
    let active = timer.cancel_sync(&stop);
    timer.lock_state().state().stopping = false;
    drop(stop);
    unsafe { was_active.write(active) };
    0
}

/// Join any pending callback and destroy the timer.
/// # Safety
/// The caller must exclusively own the timer, with no other users or waiters.
/// The timer callback must never call this synchronously for its own timer.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_nano_destroy(timer: *mut c_void) -> i32 {
    if timer.is_null() {
        return -(bindings::EINVAL as i32);
    }
    if !unsafe { nv_rs_clock_store_process_context() } {
        return -(bindings::EWOULDBLOCK as i32);
    }
    let owner = unsafe { &*timer.cast::<Timer>() };
    let stop = owner.lock_stop();
    {
        let mut irq = owner.lock_state();
        irq.state().closed = true;
        irq.state().stopping = true;
    }
    owner.cancel_sync(&stop);
    drop(stop);
    unsafe { drop(KBox::from_raw(timer.cast::<Timer>())) };
    0
}

// Direct same-crate calls to native Rust modules.
#[cfg(nv_rs_unified)]
use crate::clock_store_native::nv_rs_clock_store_process_context;
#[cfg(nv_rs_unified)]
use crate::thread_state_native::nv_rs_thread_unlock;

// Direct same-crate calls to native Rust modules.
#[cfg(nv_rs_unified)]
use crate::thread_state_native::nv_rs_thread_lock;

// Standalone FFI declarations for individually compiled oracle and guest modules.
#[cfg(not(nv_rs_unified))]
unsafe extern "C" {
    fn nv_rs_clock_store_process_context() -> bool;
    fn nv_rs_thread_unlock(lock: *mut c_void, flags: c_ulong);
    fn nv_rs_thread_lock(lock: *mut c_void) -> c_ulong;
}
