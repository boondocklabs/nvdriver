// SPDX-License-Identifier: MIT

//! DMA-fence ownership, NVKMS semaphore waiters, and PRIME polling.

use core::{
    ffi::c_void,
    mem::{self, offset_of, MaybeUninit},
    ptr,
    sync::atomic::{AtomicI32, Ordering},
};
use kernel::{bindings as b, static_lock_class};

use crate::{
    gem::{self, FenceContextLock, Gem, FENCE_CTX, PRIME_FENCE_CTX},
    nv_rs_drm_fence_workqueue, ops, registry, trace::{self, Sem},
};

const EAGAIN: i32 = -(b::EAGAIN as i32);
const EINVAL: i32 = -(b::EINVAL as i32);
const ENODEV: i32 = -(b::ENODEV as i32);
const ENOMEM: i32 = -(b::ENOMEM as i32);
const EALREADY: i32 = -(b::EALREADY as i32);
const ECANCELED: i32 = -(b::ECANCELED as i32);
const ETIMEDOUT: i32 = -(b::ETIMEDOUT as i32);
pub(super) const MAX_TIMEOUT_MS: u32 = 5000;
const UNBOUND_CPU: i32 = b::wq_misc_consts_WORK_CPU_UNBOUND as i32;

#[repr(C)]
struct Fence {
    base: b::dma_fence,
    lock: b::spinlock_t,
    previous: *mut Fence,
    next: *mut Fence,
    linked: bool,
    context: *mut Gem,
    semsurf: *mut c_void,
    waiter: *mut c_void,
    timeout_work: b::delayed_work,
    release_work: b::work_struct,
    sem_index: u64,
    wait_value: u64,
    timeout_ms: u32,
    deadline: usize,
    done: bool,
    timeout_armed: bool,
}

struct FenceOps(b::dma_fence_ops);

// The DRM fence core never mutates this callback table.
unsafe impl Sync for FenceOps {}

static FENCE_OPS: FenceOps = FenceOps(b::dma_fence_ops {
    get_driver_name: Some(driver_name),
    get_timeline_name: Some(timeline_name),
    release: Some(release),
    #[cfg(not(nv_rs_dma_fence_init64))]
    use_64bit_seqno: true,
    ..unsafe { mem::zeroed() }
});

static mut ACTIVE_LOCK: MaybeUninit<b::spinlock_t> = MaybeUninit::uninit();
static mut ACTIVE: *mut Fence = ptr::null_mut();

pub(super) fn init() {
    unsafe {
        b::__spin_lock_init(
            (&raw mut ACTIVE_LOCK).cast(),
            c"nv_rs_drm_active_fences".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
    }
}

struct IrqGuard {
    lock: *mut b::raw_spinlock_t,
    flags: usize,
}

impl IrqGuard {
    unsafe fn lock(lock: *mut b::spinlock_t) -> Self {
        // raw_spinlock_t is at offset zero of spinlock_t on the target kernel.
        let lock = lock.cast();
        let flags = unsafe { b::_raw_spin_lock_irqsave(lock) };
        Self { lock, flags }
    }
}

impl Drop for IrqGuard {
    fn drop(&mut self) {
        unsafe { b::_raw_spin_unlock_irqrestore(self.lock, self.flags) };
    }
}

unsafe fn insert(fence: *mut Fence) {
    unsafe {
        let _active = IrqGuard::lock((&raw mut ACTIVE_LOCK).cast());
        (*fence).next = ACTIVE;
        if !ACTIVE.is_null() {
            (*ACTIVE).previous = fence;
        }
        (*fence).linked = true;
        ACTIVE = fence;
    }
}

unsafe fn remove_locked(fence: *mut Fence) {
    unsafe {
        if !(*fence).linked {
            return;
        }
        let previous = (*fence).previous;
        let next = (*fence).next;
        if previous.is_null() {
            ACTIVE = next;
        } else {
            (*previous).next = next;
        }
        if !next.is_null() {
            (*next).previous = previous;
        }
        (*fence).linked = false;
    }
}

unsafe fn fence_get(fence: *mut Fence) {
    unsafe { b::refcount_inc(&raw mut (*fence).base.refcount.refcount) };
}

unsafe fn fence_put(fence: *mut Fence) {
    unsafe { put_base(fence.cast()) };
}

pub(super) unsafe fn put_base(fence: *mut b::dma_fence) {
    unsafe {
        let refs = &raw mut (*fence).refcount;
        if b::refcount_dec_and_test(&raw mut (*refs).refcount) {
            b::dma_fence_release(refs);
        }
    }
}

unsafe fn try_fence_get(fence: *mut Fence) -> bool {
    unsafe {
        try_get(&raw mut (*fence).base.refcount.refcount)
    }
}

pub(super) unsafe fn try_get(refs: *mut b::refcount_t) -> bool {
    unsafe {
        let count = AtomicI32::from_ptr(&raw mut (*refs).refs.counter);
        let mut current = count.load(Ordering::Relaxed);
        loop {
            match current {
                0 => return false,
                n if n < 0 => return true, // Linux has already saturated this count.
                i32::MAX => {
                    b::refcount_warn_saturate(
                        refs,
                        b::refcount_saturation_type_REFCOUNT_ADD_NOT_ZERO_OVF,
                    );
                    return true;
                }
                _ => match count.compare_exchange_weak(
                    current,
                    current + 1,
                    Ordering::Relaxed,
                    Ordering::Relaxed,
                ) {
                    Ok(_) => return true,
                    Err(value) => current = value,
                },
            }
        }
    }
}

unsafe extern "C" fn driver_name(_: *mut b::dma_fence) -> *const kernel::ffi::c_char {
    c"NVIDIA".as_ptr().cast()
}

unsafe extern "C" fn timeline_name(_: *mut b::dma_fence) -> *const kernel::ffi::c_char {
    c"nvidia.semsurf".as_ptr().cast()
}

unsafe extern "C" fn release_work(work: *mut b::work_struct) {
    unsafe {
        let fence = work
            .byte_sub(offset_of!(Fence, release_work))
            .cast::<Fence>();
        gem::put_object((*fence).context.cast());
        b::dma_fence_free(&raw mut (*fence).base);
        b::module_put(&raw mut b::__this_module);
    }
}

unsafe extern "C" fn release(base: *mut b::dma_fence) {
    unsafe {
        let fence = base.cast::<Fence>();
        {
            let _active = IrqGuard::lock((&raw mut ACTIVE_LOCK).cast());
            remove_locked(fence);
        }
        let queue = nv_rs_drm_fence_workqueue();
        let queue = if queue.is_null() { b::system_percpu_wq } else { queue };
        b::queue_work_on(UNBOUND_CPU, queue, &raw mut (*fence).release_work);
    }
}

// DRM keeps only the greatest sequence on a timeline when merging fences.
// The semaphore target determines completion order, regardless of creation order.
unsafe fn init_fence(fence: *mut Fence, context: u64, sequence: u64) {
    unsafe {
        #[cfg(nv_rs_dma_fence_init64)]
        let init = b::dma_fence_init64;
        #[cfg(not(nv_rs_dma_fence_init64))]
        let init = b::dma_fence_init;
        init(
            &raw mut (*fence).base,
            &raw const FENCE_OPS.0,
            &raw mut (*fence).lock,
            context,
            sequence,
        );
    }
}

unsafe fn setup(ctx: *mut Gem, sequence: u64, worker: b::work_func_t) -> Result<*mut Fence, i32> {
    // SAFETY: the caller holds the GEM and we retain it before publishing the fence.
    unsafe {
        if !b::try_module_get(&raw mut b::__this_module) {
            return Err(ENODEV);
        }
        let fence = b::__kmalloc_noprof(mem::size_of::<Fence>(), b::GFP_KERNEL | b::__GFP_ZERO)
            .cast::<Fence>();
        if fence.is_null() {
            b::module_put(&raw mut b::__this_module);
            return Err(ENOMEM);
        }
        b::__spin_lock_init(
            &raw mut (*fence).lock,
            c"nv_rs_drm_fence".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
        b::init_work_with_key(
            &raw mut (*fence).timeout_work.work,
            worker,
            false,
            c"nv_rs_drm_fence_timeout".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
        b::timer_init_key(
            &raw mut (*fence).timeout_work.timer,
            Some(b::delayed_work_timer_fn),
            b::TIMER_IRQSAFE,
            c"nv_rs_drm_fence_timer".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
        b::init_work_with_key(
            &raw mut (*fence).release_work,
            Some(release_work),
            false,
            c"nv_rs_drm_fence_release".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
        b::refcount_inc(&raw mut (*ctx).base.refcount.refcount);
        (*fence).context = ctx;
        (*fence).semsurf = (*ctx).semsurf;
        (*fence).sem_index = (*ctx).fence_sem_index;
        (*fence).wait_value = sequence;
        init_fence(fence, (*ctx).fence_ctx_id, sequence);
        Ok(fence)
    }
}

unsafe fn from_timeout_work(work: *mut b::work_struct) -> *mut Fence {
    unsafe {
        work.byte_sub(offset_of!(Fence, timeout_work) + offset_of!(b::delayed_work, work))
            .cast()
    }
}

fn jiffies() -> usize {
    unsafe { ptr::read_volatile(&raw const b::jiffies) }
}

unsafe fn queue_timeout(fence: *mut Fence, millis: u32) -> bool {
    unsafe {
        let queue = nv_rs_drm_fence_workqueue();
        !queue.is_null()
            && b::queue_delayed_work_on(
                UNBOUND_CPU,
                queue,
                &raw mut (*fence).timeout_work,
                b::__msecs_to_jiffies(millis),
            )
    }
}

unsafe fn signal_once(fence: *mut Fence, error: i32) {
    unsafe {
        if error != 0 {
            (*fence).base.error = error;
        }
        b::dma_fence_signal(&raw mut (*fence).base);
    }
}

unsafe fn trace_fence(fence: *mut Fence, event: Sem, status: i32) {
    // SAFETY: caller holds a reference. These fields are fixed before publication.
    unsafe {
        trace::semsurf(
            event, (*fence).base.context, (*fence).sem_index,
            (*fence).wait_value, (*fence).base.seqno, status,
        );
    }
}

unsafe extern "C" fn waiter_fired(context: *mut c_void, error: i32) {
    // SAFETY: registration retains a reference until this callback or successful cancellation.
    unsafe {
        let fence = context.cast::<Fence>();
        let (done, armed) = {
            let _locked = IrqGuard::lock(&raw mut (*fence).lock);
            (*fence).waiter = ptr::null_mut();
            ((&raw mut (*fence).done).replace(true), (*fence).timeout_armed)
        };
        trace_fence(fence, Sem::FenceSignal, if done { EALREADY } else { error });
        if !done {
            signal_once(fence, error);
        }
        if armed && b::cancel_delayed_work(&raw mut (*fence).timeout_work) {
            fence_put(fence); // Timer reference.
        }
        fence_put(fence); // Waiter reference.
    }
}

unsafe fn report_timeout(fence: *mut Fence, sample: Result<u64, i32>) {
    // SAFETY: the timer reference pins the GEM and its immutable diagnostic fields.
    unsafe {
        let held = sample.ok();
        let status = sample.err().unwrap_or(ETIMEDOUT);
        trace::semsurf(
            Sem::FenceTimeout, (*fence).base.context, (*fence).sem_index,
            (*fence).wait_value, held.unwrap_or(0), status,
        );
        if b::__printk_ratelimit(c"nv_rs_semsurf_timeout".as_ptr().cast()) != 0 {
            macro_rules! warn {
                ($value:expr) => {
                    kernel::pr_warn!(
                        "nvidia_rs_drm: semaphore surface fence {}:{} timed out after {} ms (index {} reaching {}, holds {})\n",
                        (*fence).base.context, (*fence).base.seqno, (*fence).timeout_ms,
                        (*fence).sem_index, (*fence).wait_value, $value,
                    )
                };
            }
            match held {
                Some(v) => warn!(v),
                None => warn!("unknown"),
            }
        }
        trace::timeout(i64::from(ETIMEDOUT), (*fence).timeout_ms);
    }
}

#[derive(Clone, Copy)]
enum Force {
    Removed,
    Expired,
    Canceled,
}

unsafe extern "C" fn timeout_work(work: *mut b::work_struct) {
    // SAFETY: only the scheduled semaphore timer enters here with its timer reference.
    unsafe { force_complete(from_timeout_work(work), Force::Expired) };
}

unsafe fn force_complete(fence: *mut Fence, reason: Force) {
    // SAFETY: the worker or its successful canceller owns the timer reference.
    // The fence lock gives exactly one path ownership of an outstanding waiter.
    unsafe {
        // The GPU can be ahead of a queued callback. Take a single sample
        // outside the fence lock, since semsurf_read can take RM locks.
        let sample = if matches!(reason, Force::Expired) && !(*fence).semsurf.is_null() {
            let done = {
                let _locked = IrqGuard::lock(&raw mut (*fence).lock);
                (*fence).done
            };
            if done {
                fence_put(fence);
                return;
            }
            let mut value = 0;
            match (ops().semsurf_read)((*fence).semsurf, (*fence).sem_index, &mut value) {
                0 => Ok(value),
                error => Err(error),
            }
        } else {
            Err(ENODEV)
        };
        // A callback that ran during the read owns the result.
        let (already_done, waiter) = {
            let _locked = IrqGuard::lock(&raw mut (*fence).lock);
            let previous = (&raw mut (*fence).done).replace(true);
            let waiter = (&raw mut (*fence).waiter).replace(ptr::null_mut());
            (previous, waiter)
        };
        if !already_done {
            if !waiter.is_null() && (ops().semsurf_cancel_waiter)((*fence).semsurf, waiter) {
                fence_put(fence); // The modeset backend removed the waiter.
            }
            let status = match reason {
                Force::Removed => ENODEV,
                Force::Expired if sample.is_ok_and(|held| held >= (*fence).wait_value) => 0,
                _ => ETIMEDOUT,
            };
            signal_once(fence, status);
            match reason {
                Force::Expired if status != 0 => report_timeout(fence, sample),
                Force::Removed | Force::Expired => trace_fence(fence, Sem::FenceSignal, status),
                Force::Canceled => trace_fence(fence, Sem::FenceSignal, ECANCELED),
            }
        }
        fence_put(fence); // Timer reference.
    }
}

unsafe fn read_prime(context: *mut Gem) -> Result<u32, i32> {
    unsafe {
        // Page-backed semaphores stay pinned by the GEM through detach.
        // VRAM readers must finish before the BAR mapping is revoked.
        let _access = if (*context).host_pages {
            None
        } else {
            let Some(guard) = super::atomic::KmsAccess::enter((*context).device) else {
                return Err(ENODEV);
            };
            Some(guard)
        };
        let memory = (*context).memory;
        let offset = (*context).fence_sem_index.wrapping_mul(16);
        if memory.is_null() || offset.checked_add(4).is_none_or(|end| end > (*memory).size) {
            return Err(ENODEV);
        }
        let base = gem::mapped_address(memory);
        if base.is_null() {
            return Err(ENODEV);
        }
        let address = base.byte_add(offset as usize);
        if (*memory).is_vidmem != 0 {
            let gate = &(*memory).bar1_gate;
            if !gem::pin_bar1(gate) {
                return Err(if gate.load(Ordering::Acquire) & 4 != 0 { ENODEV } else { EAGAIN });
            }
            let value = b::readl(address);
            gem::unpin_bar1(gate);
            Ok(value)
        } else {
            Ok(ptr::read_volatile(address.cast()))
        }
    }
}

unsafe extern "C" fn prime_poll(work: *mut b::work_struct) {
    // SAFETY: the delayed work holds a reference to its enclosing PRIME fence.
    unsafe {
        let fence = from_timeout_work(work);
        let value = read_prime((*fence).context);
        let gone = value == Err(ENODEV);
        let reached = value.is_ok_and(|v| u64::from(v) >= (*fence).wait_value);
        let expired = jiffies().wrapping_sub((*fence).deadline) as isize >= 0;
        let error = if reached { 0 } else if gone { ENODEV } else { ETIMEDOUT };
        let signal = {
            let _locked = IrqGuard::lock(&raw mut (*fence).lock);
            if (*fence).done {
                false
            } else if !reached
                && !gone
                && !expired
                && !registry::nv_rs_drm_is_exiting()
                && !(*(*fence).context).fence_closing.load(Ordering::Acquire)
                && queue_timeout(fence, 1)
            {
                return; // The requeued work retains its reference.
            } else {
                (*fence).done = true;
                true
            }
        };
        if signal {
            signal_once(fence, error);
            if !gone && !reached && !expired {
                trace_fence(fence, Sem::FenceSignal, ECANCELED);
            }
        }
        fence_put(fence);
    }
}

pub(super) unsafe fn create_prime_fence(ctx: *mut Gem, threshold: u32) -> *mut b::dma_fence {
    // SAFETY: caller pins the GEM and the lifecycle lock covers registration.
    unsafe {
        if ctx.is_null()
            || (*ctx).kind != PRIME_FENCE_CTX
            || (*ctx).memory.is_null()
            || gem::mapped_address((*ctx).memory).is_null()
        {
            return gem::err_ptr(EINVAL);
        }
        let _lifecycle = match FenceContextLock::active(ctx) {
            Ok(guard) => guard,
            Err(error) => return gem::err_ptr(error),
        };
        let value = match read_prime(ctx) {
            Ok(value) => value,
            Err(error) => return gem::err_ptr(error),
        };
        let fence = match setup(ctx, u64::from(threshold), Some(prime_poll)) {
            Ok(fence) => fence,
            Err(ret) => return gem::err_ptr(ret),
        };
        (*fence).deadline = jiffies().wrapping_add(b::__msecs_to_jiffies(MAX_TIMEOUT_MS));
        if value >= threshold {
            (*fence).done = true;
            signal_once(fence, 0);
        } else {
            fence_get(fence);
            insert(fence);
            if !queue_timeout(fence, 1) {
                force_complete(fence, Force::Canceled);
            }
        }
        &raw mut (*fence).base
    }
}

pub(super) unsafe fn create_semsurf_fence(
    ctx: *mut Gem,
    target: u64,
    timeout: u32,
) -> *mut b::dma_fence {
    // SAFETY: caller pins the GEM and the lifecycle lock covers waiter setup.
    unsafe {
        if ctx.is_null() || (*ctx).kind != FENCE_CTX || (*ctx).semsurf.is_null() {
            return gem::err_ptr(EINVAL);
        }
        let _lifecycle = match FenceContextLock::active(ctx) {
            Ok(guard) => guard,
            Err(error) => return gem::err_ptr(error),
        };
        let signal_error = super::sync::SignalQueue::take_error(&raw mut (*ctx).signals);
        if signal_error < 0 {
            return gem::err_ptr(signal_error);
        }
        let fence = match setup(ctx, target, Some(timeout_work)) {
            Ok(fence) => fence,
            Err(ret) => return gem::err_ptr(ret),
        };
        fence_get(fence); // Waiter reference, potentially transferred during registration.
        fence_get(fence); // Timer reference.
        let ret = (ops().semsurf_register_waiter)(
            (*ctx).semsurf,
            (*ctx).fence_sem_index,
            target,
            Some(waiter_fired),
            fence.cast(),
            &raw mut (*fence).waiter,
        );
        trace_fence(fence, Sem::FenceCreate, ret);
        if ret != 0 {
            (*fence).done = true;
            if ret == 1 {
                signal_once(fence, 0);
            }
            fence_put(fence);
            fence_put(fence);
            if ret < 0 {
                fence_put(fence);
                return gem::err_ptr(ret);
            }
        } else {
            let timeout = if timeout == 0 {
                MAX_TIMEOUT_MS
            } else {
                timeout.min(MAX_TIMEOUT_MS)
            };
            (*fence).timeout_ms = timeout;
            insert(fence);
            let done = {
                // Registration may invoke the waiter before returning. Hold
                // the state lock across arming so the waiter can cancel safely.
                let _locked = IrqGuard::lock(&raw mut (*fence).lock);
                if !(*fence).done && queue_timeout(fence, timeout) {
                    (*fence).timeout_armed = true;
                    return &raw mut (*fence).base;
                }
                (*fence).done
            };
            if done {
                fence_put(fence);
            } else {
                force_complete(fence, Force::Canceled);
            }
        }
        &raw mut (*fence).base
    }
}

pub(super) fn drain() {
    cancel_context(ptr::null_mut());
}

/// Cancel the pending timers of one closed context, or all timers on shutdown.
pub(super) fn cancel_context(context: *mut Gem) {
    cancel_pending(context, Force::Canceled);
}

// A pending waiter on this GPU lost its producer, even if no RM callback
// was dispatched before the unplug drained the KMS readers.
pub(super) fn remove_context(context: *mut Gem) {
    cancel_pending(context, Force::Removed);
}

fn cancel_pending(context: *mut Gem, reason: Force) {
    loop {
        let next = unsafe {
            let _active = IrqGuard::lock((&raw mut ACTIVE_LOCK).cast());
            let mut fence = ACTIVE;
            while !fence.is_null() {
                let following = (*fence).next;
                if !context.is_null() && (*fence).context != context {
                    fence = following;
                    continue;
                }
                remove_locked(fence);
                if try_fence_get(fence) {
                    break;
                }
                fence = following;
            }
            fence
        };
        if next.is_null() {
            break;
        }
        // SAFETY: try_fence_get holds this reference while cancellation synchronizes.
        unsafe {
            if b::cancel_delayed_work_sync(&raw mut (*next).timeout_work) {
                force_complete(next, reason);
            }
            fence_put(next);
        }
    }
}
