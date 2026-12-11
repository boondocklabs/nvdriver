// SPDX-License-Identifier: MIT

//! Kernel storage, IRQ-safe locking and task references for the thread registry.

use core::{alloc::Layout, ffi::c_void, ptr};
use kernel::{
    alloc::{
        allocator::Kmalloc,
        flags::{__GFP_ZERO, GFP_KERNEL},
        Allocator, NumaNode,
    },
    bindings,
    ffi::c_ulong,
    static_lock_class,
    task::Task,
};

unsafe extern "C" {
}

/// Check whether the caller can use sleeping thread registry services.
#[no_mangle]
pub extern "C" fn nv_rs_thread_process_context() -> bool {
    // SAFETY: This only reads the current execution context.
    unsafe { nv_rs_clock_store_process_context() }
}

fn allocate(layout: Layout) -> *mut c_void {
    if layout.size() == 0 || !nv_rs_thread_process_context() {
        return ptr::null_mut();
    }
    Kmalloc::alloc(layout, GFP_KERNEL | __GFP_ZERO, NumaNode::NO_NODE)
        .map_or(ptr::null_mut(), |buf| buf.as_ptr().cast::<u8>().cast())
}

/// Allocate zeroed registry storage in process context.
#[no_mangle]
pub extern "C" fn nv_rs_thread_storage_alloc(bytes: usize) -> *mut c_void {
    Layout::from_size_align(bytes, 1).map_or(ptr::null_mut(), allocate)
}

/// Release registry storage.
/// # Safety
/// The pointer must be null or a live allocation from the matching allocator.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_thread_storage_free(allocation: *mut c_void) {
    // SAFETY: Storage comes from Kmalloc.
    unsafe { bindings::kfree(allocation.cast_const()) };
}

/// Allocate and initialize the registry spinlock at its permanent address.
#[no_mangle]
pub extern "C" fn nv_rs_thread_lock_create() -> *mut c_void {
    let lock = allocate(Layout::new::<bindings::spinlock_t>());
    if !lock.is_null() {
        // SAFETY: The allocation is private and aligned. The lock class and name
        // remain valid for the lifetime of the module.
        unsafe {
            bindings::__spin_lock_init(
                lock.cast(),
                c"nv_rs_thread_lock".as_ptr().cast(),
                static_lock_class!().as_ptr(),
            )
        };
    }
    lock
}

/// Free the registry spinlock.
/// # Safety
/// The lock must be unused, with no owners, waiters, or future callers.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_thread_lock_destroy(lock: *mut c_void) {
    // SAFETY: The caller transfers the Kmalloc allocation back to us.
    unsafe { nv_rs_thread_storage_free(lock) };
}

/// Acquire the lock and return the interrupt state to restore.
/// # Safety
/// The pointer must be a live, initialized kernel spinlock. The caller must
/// release it exactly once on the acquiring context with the returned flags.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_thread_lock(lock: *mut c_void) -> c_ulong {
    unsafe { lock_irqsave(lock.cast()) }
}

pub(crate) unsafe fn lock_irqsave(lock: *mut bindings::spinlock_t) -> c_ulong {
    #[cfg(CONFIG_PREEMPT_RT)]
    {
        // SAFETY: On PREEMPT_RT, spin_lock_irqsave uses spin_lock and flags 0.
        unsafe { bindings::spin_lock(lock) };
        0
    }
    #[cfg(not(CONFIG_PREEMPT_RT))]
    // SAFETY: The first member of non-RT spinlock_t is the raw spinlock.
    unsafe {
        bindings::_raw_spin_lock_irqsave(lock.cast())
    }
}

/// Release the lock and restore the interrupt state.
/// # Safety
/// The caller must own the lock and supply the matching saved flags.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_thread_unlock(lock: *mut c_void, flags: c_ulong) {
    unsafe { unlock_irqrestore(lock.cast(), flags) };
}

pub(crate) unsafe fn unlock_irqrestore(lock: *mut bindings::spinlock_t, flags: c_ulong) {
    #[cfg(CONFIG_PREEMPT_RT)]
    {
        let _ = flags;
        // SAFETY: The caller owns the RT spinlock.
        unsafe { bindings::spin_unlock(lock) };
    }
    #[cfg(not(CONFIG_PREEMPT_RT))]
    // SAFETY: This is the same raw lock and interrupt state from acquisition.
    unsafe {
        bindings::_raw_spin_unlock_irqrestore(lock.cast(), flags)
    };
}

/// Retain the current task and report its kernel-thread and exiting flags.
/// # Safety
/// A non-null flags pointer must be writable.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_thread_task_get(flags: *mut u32) -> *mut c_void {
    if flags.is_null() || !nv_rs_thread_process_context() {
        return ptr::null_mut();
    }
    let task = Task::current_raw();
    // SAFETY: The executing task stays live here and owns writes to its flags.
    let task_flags = unsafe { ptr::addr_of!((*task).flags).read() };
    let result = u32::from(task_flags & bindings::PF_KTHREAD != 0)
        | (u32::from(task_flags & bindings::PF_EXITING != 0) << 1);
    // SAFETY: The output is writable and the task is live.
    unsafe {
        flags.write(result);
        bindings::get_task_struct(task);
    }
    task.cast()
}

/// Drop one retained task reference.
/// # Safety
/// A non-null task pointer must carry an owned task reference.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_thread_task_put(task: *mut c_void) {
    if !task.is_null() {
        // SAFETY: The caller transfers a task reference.
        unsafe { bindings::put_task_struct(task.cast()) };
    }
}

/// Compare task identity without dereferencing the input.
#[no_mangle]
pub extern "C" fn nv_rs_thread_task_current(task: *mut c_void) -> bool {
    task == Task::current_raw().cast()
}

// Direct same-crate calls to native Rust modules.
#[cfg(nv_rs_unified)]
use crate::clock_store_native::nv_rs_clock_store_process_context;

// Standalone FFI declarations for individually compiled oracle and guest modules.
#[cfg(not(nv_rs_unified))]
unsafe extern "C" {
    fn nv_rs_clock_store_process_context() -> bool;
}
