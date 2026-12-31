// SPDX-License-Identifier: MIT

//! Linux state shared by the native RMAPI components.

use core::{
    ffi::c_void,
    mem, ptr,
    sync::atomic::{AtomicIsize, Ordering},
};
use kernel::{bindings as b, static_lock_class};

use super::{gpu_node, nv_rs_runtime_engines, GpuNode, MAX_GPUS};

#[no_mangle]
static mut nv_rs_rmapi_state: *mut c_void = ptr::null_mut();
#[no_mangle]
static mut nv_rs_compat_class: *mut b::class = ptr::null_mut();
#[no_mangle]
static mut nv_rs_compat_gpu_registered: bool = false;
#[no_mangle]
static mut nv_rs_rmapi_gpu_nodes: [GpuNode; MAX_GPUS] =
    [const { unsafe { mem::MaybeUninit::zeroed().assume_init() } }; MAX_GPUS];

#[no_mangle]
static mut nv_rs_rmapi_lock: b::mutex = unsafe { mem::MaybeUninit::zeroed().assume_init() };
#[no_mangle]
static mut nv_rs_rmapi_alloc_lock: b::mutex = unsafe { mem::MaybeUninit::zeroed().assume_init() };
#[no_mangle]
static mut nv_rs_rmapi_userd_revoke_lock: b::mutex =
    unsafe { mem::MaybeUninit::zeroed().assume_init() };
#[no_mangle]
static mut nv_rs_rmapi_userd_lock: b::mutex = unsafe { mem::MaybeUninit::zeroed().assume_init() };
#[no_mangle]
static mut nv_rs_sysmem_pool_lock: b::mutex = unsafe { mem::MaybeUninit::zeroed().assume_init() };
// An extra slot serializes a context outside the live table.
static mut IRQ_STATE: [b::spinlock_t; MAX_GPUS + 1] = unsafe { mem::zeroed() };
static mut ECC_LOCK: b::spinlock_t = unsafe { mem::MaybeUninit::zeroed().assume_init() };
static mut FAN_LOCK: b::spinlock_t = unsafe { mem::MaybeUninit::zeroed().assume_init() };
static mut SEM_LOCK: b::spinlock_t = unsafe { mem::MaybeUninit::zeroed().assume_init() };
static mut VERSION_LOCK: b::mutex = unsafe { mem::MaybeUninit::zeroed().assume_init() };

#[no_mangle]
static mut nv_rs_rmapi_gpu_dev_lock: b::spinlock_t =
    unsafe { mem::MaybeUninit::zeroed().assume_init() };
#[no_mangle]
static mut nv_rs_rmapi_owner_wq: b::wait_queue_head =
    unsafe { mem::MaybeUninit::zeroed().assume_init() };

/// Initialize the locks before publishing any RMAPI device or registering PCI.
pub(super) unsafe fn init() {
    unsafe {
        b::__mutex_init(
            &raw mut nv_rs_rmapi_lock,
            c"nv_rs_rmapi_lock".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
        b::__mutex_init(
            &raw mut nv_rs_rmapi_alloc_lock,
            c"nv_rs_rmapi_alloc_lock".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
        b::__mutex_init(
            &raw mut nv_rs_rmapi_userd_revoke_lock,
            c"nv_rs_rmapi_userd_revoke_lock".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
        b::__mutex_init(
            &raw mut nv_rs_rmapi_userd_lock,
            c"nv_rs_rmapi_userd_lock".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
        b::__mutex_init(
            &raw mut nv_rs_sysmem_pool_lock,
            c"nv_rs_sysmem_pool_lock".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
        b::__mutex_init(
            &raw mut VERSION_LOCK,
            c"nv_rs_version_lock".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
        for slot in 0..=MAX_GPUS {
            b::__spin_lock_init(
                &raw mut IRQ_STATE[slot],
                c"nv_rs_live_irq_state".as_ptr().cast(),
                static_lock_class!().as_ptr(),
            );
        }
        b::__spin_lock_init(
            &raw mut ECC_LOCK,
            c"nv_rs_live_ecc_lock".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
        b::__spin_lock_init(
            &raw mut FAN_LOCK,
            c"nv_rs_live_fan_lock".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
        b::__spin_lock_init(
            &raw mut SEM_LOCK,
            c"nv_rs_fast_semsurf_lock".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
        b::__spin_lock_init(
            &raw mut nv_rs_rmapi_gpu_dev_lock,
            c"nv_rs_rmapi_gpu_dev_lock".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
        b::__init_waitqueue_head(
            &raw mut nv_rs_rmapi_owner_wq,
            c"nv_rs_rmapi_owner_wq".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
        super::rmapi_trace::init();
    }
}

#[cfg(nv_rs_unified)]
pub(crate) fn with_node_lock<T>(f: impl FnOnce() -> T) -> T {
    lock_node();
    let result = f();
    // SAFETY: the lock acquired above remains held across the closure.
    unsafe { unlock_node() };
    result
}

// Keep the four entry points distinct so lock probes can pair each successful
// acquisition with its release, including interrupted and failed attempts.
#[inline(never)]
#[no_mangle]
pub(crate) extern "C" fn nv_rs_rmapi_node_lock() {
    lock_node()
}

pub(super) fn lock_node() {
    WAITERS.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    unsafe { b::mutex_lock(&raw mut nv_rs_rmapi_lock) };
    WAITERS.fetch_sub(1, core::sync::atomic::Ordering::Relaxed);
    #[cfg(all(nv_rs_unified, not(CONFIG_PREEMPT_RT)))]
    super::rmapi_events::completion_irq::invalidate();
}

#[cfg(nv_rs_unified)]
#[inline(never)]
#[no_mangle]
pub(crate) fn nv_rs_rmapi_node_lock_interruptible() -> i32 {
    // Reuse the ioctl waiters counter and completion-cache invalidation.
    match super::NodeLock::lock() {
        Ok(guard) => {
            // The caller's RmapiGuard now owns the matching node unlock.
            mem::forget(guard);
            0
        }
        Err(error) => error,
    }
}

#[inline(never)]
#[no_mangle]
pub(crate) extern "C" fn nv_rs_rmapi_node_trylock() -> i32 {
    let acquired = unsafe { b::mutex_trylock(&raw mut nv_rs_rmapi_lock) };
    #[cfg(all(nv_rs_unified, not(CONFIG_PREEMPT_RT)))]
    if acquired != 0 {
        super::rmapi_events::completion_irq::invalidate();
    }
    acquired
}

#[inline(never)]
#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_node_unlock() {
    unsafe { unlock_node() }
}

pub(super) unsafe fn unlock_node() {
    #[cfg(all(nv_rs_unified, not(nv_rs_rmapi_edu)))]
    // SAFETY: caller owns the RM node mutex and all node borrows have ended.
    unsafe { crate::rmapi_node::nv_rs_rmapi_commit_client_vram() };
    unsafe { b::mutex_unlock(&raw mut nv_rs_rmapi_lock) };
}

// Leaf mutex serializing the shared driver version, including PREEMPT_RT.
#[no_mangle]
pub(crate) extern "C" fn nv_rs_version_lock() {
    unsafe { b::mutex_lock(&raw mut VERSION_LOCK) };
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_version_unlock() {
    unsafe { b::mutex_unlock(&raw mut VERSION_LOCK) };
}

pub(crate) fn ram_pages() -> u64 {
    let count = (&raw mut b::_totalram_pages).cast::<isize>();
    unsafe { AtomicIsize::from_ptr(count) }.load(Ordering::Relaxed) as u64
}

pub(crate) fn nv_rs_rmapi_memory_max_pages() -> u64 {
    // The caller holds RMAPI while looking through the published slots.
    let mut live = 0u64;
    for minor in 0..MAX_GPUS {
        live = live.wrapping_add(u64::from(unsafe { (*gpu_node(minor)).live }));
    }
    const BASE_PAGES: u64 = (256 << 20) >> b::PAGE_SHIFT;
    let base = live.max(1).wrapping_mul(BASE_PAGES);
    if unsafe { nv_rs_runtime_engines() } {
        // Allocations and pins still share the combined limit (SD-162).
        base.max(nv_rs_rmapi_total_max_pages())
    } else {
        base
    }
}

pub(crate) fn nv_rs_rmapi_total_max_pages() -> u64 {
    let total = ram_pages();
    total.wrapping_sub(total / 8)
}

pub(crate) unsafe fn nv_rs_live_irq_state_lock_acquire(slot: u32) {
    #[cfg(CONFIG_PREEMPT_RT)]
    unsafe { b::spin_lock(&raw mut IRQ_STATE[(slot as usize).min(MAX_GPUS)]) };
    #[cfg(not(CONFIG_PREEMPT_RT))]
    unsafe { b::_raw_spin_lock((&raw mut IRQ_STATE[(slot as usize).min(MAX_GPUS)]).cast()) };
}
pub(crate) unsafe fn nv_rs_live_irq_state_lock_release(slot: u32) {
    #[cfg(CONFIG_PREEMPT_RT)]
    unsafe { b::spin_unlock(&raw mut IRQ_STATE[(slot as usize).min(MAX_GPUS)]) };
    #[cfg(not(CONFIG_PREEMPT_RT))]
    unsafe { b::_raw_spin_unlock((&raw mut IRQ_STATE[(slot as usize).min(MAX_GPUS)]).cast()) };
}
pub(crate) unsafe fn nv_rs_live_ecc_lock_acquire() {
    #[cfg(CONFIG_PREEMPT_RT)]
    unsafe { b::spin_lock(&raw mut ECC_LOCK) };
    #[cfg(not(CONFIG_PREEMPT_RT))]
    unsafe { b::_raw_spin_lock((&raw mut ECC_LOCK).cast()) };
}
pub(crate) unsafe fn nv_rs_live_ecc_lock_release() {
    #[cfg(CONFIG_PREEMPT_RT)]
    unsafe { b::spin_unlock(&raw mut ECC_LOCK) };
    #[cfg(not(CONFIG_PREEMPT_RT))]
    unsafe { b::_raw_spin_unlock((&raw mut ECC_LOCK).cast()) };
}
pub(crate) unsafe fn fan_lock_acquire() {
    #[cfg(CONFIG_PREEMPT_RT)]
    unsafe { b::spin_lock(&raw mut FAN_LOCK) };
    #[cfg(not(CONFIG_PREEMPT_RT))]
    unsafe { b::_raw_spin_lock((&raw mut FAN_LOCK).cast()) };
}
pub(crate) unsafe fn fan_lock_release() {
    #[cfg(CONFIG_PREEMPT_RT)]
    unsafe { b::spin_unlock(&raw mut FAN_LOCK) };
    #[cfg(not(CONFIG_PREEMPT_RT))]
    unsafe { b::_raw_spin_unlock((&raw mut FAN_LOCK).cast()) };
}
pub(crate) unsafe fn nv_rs_fast_semsurf_lock_acquire() {
    #[cfg(CONFIG_PREEMPT_RT)]
    unsafe { b::spin_lock(&raw mut SEM_LOCK) };
    #[cfg(not(CONFIG_PREEMPT_RT))]
    unsafe { b::_raw_spin_lock((&raw mut SEM_LOCK).cast()) };
}
pub(crate) unsafe fn nv_rs_fast_semsurf_lock_release() {
    #[cfg(CONFIG_PREEMPT_RT)]
    unsafe { b::spin_unlock(&raw mut SEM_LOCK) };
    #[cfg(not(CONFIG_PREEMPT_RT))]
    unsafe { b::_raw_spin_unlock((&raw mut SEM_LOCK).cast()) };
}
pub(crate) static WAITERS: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
pub(crate) fn nv_rs_rmapi_lock_is_contended() -> bool {
    WAITERS.load(core::sync::atomic::Ordering::Relaxed) != 0
}
