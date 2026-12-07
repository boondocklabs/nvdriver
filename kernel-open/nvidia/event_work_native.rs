// SPDX-License-Identifier: MIT

//! Ordered execution of event callbacks and synchronous owner teardown.

use core::{
    ffi::c_void,
    pin::Pin,
    ptr,
    sync::atomic::{AtomicPtr, AtomicUsize, Ordering},
};
use kernel::{
    alloc::{
        flags::{GFP_ATOMIC, GFP_KERNEL},
        KBox,
    },
    bindings,
    ffi::c_ulong,
    prelude::*,
    static_lock_class,
    sync::{new_mutex, Mutex},
    types::Opaque,
};

unsafe extern "C" {






}

type Callback = unsafe extern "C" fn(*mut c_void);

struct Controls {
    live: usize,
    stopping: bool,
}

#[pin_data]
struct Domain {
    queue: *mut bindings::workqueue_struct,
    #[pin]
    controls: Mutex<Controls>,
    #[pin]
    drained: Opaque<bindings::completion>,
}

static DOMAIN: AtomicPtr<Domain> = AtomicPtr::new(ptr::null_mut());

struct Owner {
    domain: *mut Domain,
    lock: *mut c_void,
    stopping: core::cell::UnsafeCell<bool>,
    pending: AtomicUsize,
    callback: Callback,
    payload: *mut c_void,
}

impl Drop for Owner {
    fn drop(&mut self) {
        // SAFETY: Close has excluded enqueue and joined all callbacks.
        unsafe { nv_rs_thread_lock_destroy(self.lock) };
    }
}

struct Message {
    work: Opaque<bindings::work_struct>,
    owner: *mut Owner,
}

unsafe extern "C" fn execute(work: *mut bindings::work_struct) {
    // SAFETY: The queue owns this allocation after successful enqueue. The
    // caller keeps the event alive until its queue has been flushed.
    let message = unsafe {
        KBox::from_raw(kernel::container_of!(
            work.cast::<Opaque<bindings::work_struct>>(),
            Message,
            work
        ))
    };
    let owner = unsafe { &*message.owner };
    unsafe { (owner.callback)(owner.payload) };
    owner.pending.fetch_sub(1, Ordering::Release);
}

/// Initialize the ordered event queue before admitting owners.
#[no_mangle]
pub extern "C" fn nv_rs_event_workqueue_init() -> i32 {
    if !DOMAIN.load(Ordering::Acquire).is_null() {
        return -(bindings::EALREADY as i32);
    }
    // SAFETY: This is the same flag set and concurrency limit as
    // alloc_ordered_workqueue(..., WQ_MEM_RECLAIM).
    let queue = unsafe {
        bindings::alloc_workqueue_noprof(
            c"nvidia_rs_events".as_ptr().cast(),
            bindings::wq_flags_WQ_UNBOUND
                | bindings::wq_flags___WQ_ORDERED
                | bindings::wq_flags_WQ_MEM_RECLAIM,
            1,
        )
    };
    if queue.is_null() {
        return -(bindings::ENOMEM as i32);
    }
    let domain = KBox::pin_init(
        pin_init!(Domain {
            queue,
            controls <- new_mutex!(Controls { live: 0, stopping: false }),
            drained <- Opaque::ffi_init(|slot| {
                // SAFETY: The completion is initialized in its pinned allocation.
                unsafe { bindings::init_completion(slot) }
            }),
        }),
        GFP_KERNEL,
    );
    match domain {
        Ok(domain) => {
            // SAFETY: The allocation stays pinned while published.
            let domain = KBox::into_raw(unsafe { Pin::into_inner_unchecked(domain) });
            DOMAIN.store(domain, Ordering::Release);
            0
        }
        Err(_) => {
            // SAFETY: The unpublished queue is empty and owned here.
            unsafe { bindings::destroy_workqueue(queue) };
            -(bindings::ENOMEM as i32)
        }
    }
}

/// Stop the event domain after all owners have closed.
/// # Safety
/// Module lifecycle must exclude concurrent init, destroy, and new calls to
/// create. Existing owners may finish closing while this waits.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_event_workqueue_destroy() {
    let domain = DOMAIN.swap(ptr::null_mut(), Ordering::AcqRel);
    if domain.is_null() {
        return;
    }
    // SAFETY: Module lifecycle gives this call exclusive ownership of teardown.
    let domain_ref = unsafe { &*domain };
    let mut controls = domain_ref.controls.lock();
    controls.stopping = true;
    let wait = controls.live != 0;
    drop(controls);
    if wait {
        // SAFETY: The last close signals the pinned completion. Retake the
        // mutex before freeing to join the closing thread's final access.
        unsafe { bindings::wait_for_completion(domain_ref.drained.get()) };
        drop(domain_ref.controls.lock());
    }
    // SAFETY: All owners have finished with the domain and their work has been
    // joined. Recover the pin-owned allocation without moving its contents.
    unsafe {
        bindings::destroy_workqueue(domain_ref.queue);
        drop(KBox::from_raw(domain));
    }
}

/// Create an event owner. Each enqueue schedules its own message.
/// # Safety
/// A non-null output must be writable. The callback and payload must remain
/// valid until close succeeds.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_event_work_create(
    callback: Option<Callback>,
    payload: *mut c_void,
    out: *mut *mut c_void,
) -> i32 {
    if out.is_null() {
        return -(bindings::EINVAL as i32);
    }
    // SAFETY: The caller supplies writable output.
    unsafe { out.write(ptr::null_mut()) };
    if !unsafe { nv_rs_clock_store_process_context() } {
        return -(bindings::EWOULDBLOCK as i32);
    }
    let domain = DOMAIN.load(Ordering::Acquire);
    let Some(callback) = callback else {
        return -(bindings::EINVAL as i32);
    };
    if domain.is_null() || payload.is_null() {
        return -(bindings::EINVAL as i32);
    }
    let lock = unsafe { nv_rs_thread_lock_create() };
    if lock.is_null() {
        return -(bindings::ENOMEM as i32);
    }
    let owner = Owner {
        domain,
        lock,
        stopping: core::cell::UnsafeCell::new(false),
        pending: AtomicUsize::new(0),
        callback,
        payload,
    };
    let Ok(owner) = KBox::new(owner, GFP_KERNEL) else {
        // Failed allocation drops the input owner and its lock.
        return -(bindings::ENOMEM as i32);
    };
    // SAFETY: Create is called within the module's live domain lifetime.
    let mut controls = unsafe { &*domain }.controls.lock();
    if controls.stopping || controls.live == usize::MAX {
        return -(bindings::EBUSY as i32);
    }
    controls.live = controls.live.wrapping_add(1);
    unsafe { out.write(KBox::into_raw(owner).cast()) };
    0
}

/// Schedule one event, including from an interrupt.
/// # Safety
/// A non-null pointer must be a live event owned by the caller.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_event_work_enqueue(owner: *mut c_void) -> i32 {
    if owner.is_null() {
        return -(bindings::EINVAL as i32);
    }
    let owner_ptr = owner.cast::<Owner>();
    // SAFETY: The caller retains the event for this operation.
    let owner = unsafe { &*owner_ptr };
    let Ok(message) = KBox::new(
        Message {
            work: Opaque::uninit(),
            owner: owner_ptr,
        },
        GFP_ATOMIC,
    ) else {
        return -(bindings::ENOMEM as i32);
    };
    let work = message.work.get();
    // SAFETY: The KBox keeps work at a stable address until execution.
    unsafe {
        bindings::init_work_with_key(
            work,
            Some(execute),
            false,
            c"nvidia_rs_event".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
    }
    let flags = unsafe { nv_rs_thread_lock(owner.lock) };
    if unsafe { *owner.stopping.get() } {
        unsafe { nv_rs_thread_unlock(owner.lock, flags) };
        return -(bindings::EBUSY as i32);
    }
    owner.pending.fetch_add(1, Ordering::Relaxed);
    let raw = KBox::into_raw(message);
    // SAFETY: The active event pins the domain. Transfer the allocation before
    // submission because the worker can run before queue_work_on returns.
    let queued = unsafe {
        bindings::queue_work_on(
            bindings::wq_misc_consts_WORK_CPU_UNBOUND as i32,
            (*owner.domain).queue,
            work,
        )
    };
    if !queued {
        owner.pending.fetch_sub(1, Ordering::Release);
    }
    unsafe { nv_rs_thread_unlock(owner.lock, flags) };
    if !queued {
        // SAFETY: A rejected enqueue leaves the message with us.
        unsafe { drop(KBox::from_raw(raw)) };
        return -(bindings::EIO as i32);
    }
    0
}

/// Stop enqueue and join all outstanding event work before freeing the owner.
/// # Safety
/// Caller must exclude other close calls and further accesses after success.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_event_work_close(owner: *mut c_void) -> i32 {
    if owner.is_null() {
        return -(bindings::EINVAL as i32);
    }
    if !unsafe { nv_rs_clock_store_process_context() } {
        return -(bindings::EWOULDBLOCK as i32);
    }
    // SAFETY: current_work is live while this callback executes. Closing any
    // event on this ordered queue from its worker would wait on itself.
    let current_work = unsafe { bindings::current_work() };
    if !current_work.is_null()
        && unsafe {
            (*current_work)
                .func
                .is_some_and(|func| ptr::fn_addr_eq(func, execute as unsafe extern "C" fn(_)))
        }
    {
        return -(bindings::EDEADLK as i32);
    }
    let owner_ptr = owner.cast::<Owner>();
    // SAFETY: The caller owns teardown, and this owner retains its domain.
    let owner = unsafe { &*owner_ptr };
    let domain = unsafe { &*owner.domain };
    let flags = unsafe { nv_rs_thread_lock(owner.lock) };
    unsafe {
        *owner.stopping.get() = true;
        nv_rs_thread_unlock(owner.lock, flags);
        bindings::__flush_workqueue(domain.queue);
    }
    if owner.pending.load(Ordering::Acquire) != 0 {
        return -(bindings::EBUSY as i32);
    }
    unsafe { drop(KBox::from_raw(owner_ptr)) };
    let mut controls = domain.controls.lock();
    // This owner incremented the count before publication and closes once.
    controls.live = controls.live.wrapping_sub(1);
    if controls.stopping && controls.live == 0 {
        // SAFETY: Shutdown waits for this pinned completion.
        unsafe { bindings::complete(domain.drained.get()) };
    }
    0
}

// Direct same-crate calls to native Rust modules.
#[cfg(nv_rs_unified)]
use crate::clock_store_native::nv_rs_clock_store_process_context;
#[cfg(nv_rs_unified)]
use crate::thread_state_native::nv_rs_thread_lock_destroy;
#[cfg(nv_rs_unified)]
use crate::thread_state_native::nv_rs_thread_unlock;

// Direct same-crate calls to native Rust modules.
#[cfg(nv_rs_unified)]
use crate::thread_state_native::nv_rs_thread_lock;
#[cfg(nv_rs_unified)]
use crate::thread_state_native::nv_rs_thread_lock_create;

// Standalone FFI declarations for individually compiled oracle and guest modules.
#[cfg(not(nv_rs_unified))]
unsafe extern "C" {
    fn nv_rs_clock_store_process_context() -> bool;
    fn nv_rs_thread_lock_destroy(lock: *mut c_void);
    fn nv_rs_thread_unlock(lock: *mut c_void, flags: c_ulong);
    fn nv_rs_thread_lock(lock: *mut c_void) -> c_ulong;
    fn nv_rs_thread_lock_create() -> *mut c_void;
}
