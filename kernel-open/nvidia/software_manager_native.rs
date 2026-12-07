// SPDX-License-Identifier: MIT

//! Process-context software-manager lock shared by the Rust GPU owners.

use core::mem::MaybeUninit;
use core::pin::Pin;
use core::ptr;
use core::sync::atomic::{AtomicPtr, Ordering};
use kernel::bindings;
#[allow(unused_imports)] // Imported for the global_lock! macro expansion.
use kernel::sync::{GlobalGuard, Mutex};
use kernel::task::Task;

kernel::sync::global_lock! {
    // SAFETY: The module initializer calls `nv_rs_software_manager_lock_init`
    // exactly once before any software-manager owner is created.
    unsafe(uninit) static MANAGER: Mutex<()> = ();
}

static OWNER: AtomicPtr<bindings::task_struct> = AtomicPtr::new(ptr::null_mut());

// The successful lock call transfers its guard to this slot. Only the mutex
// owner writes or drops it, and the slot is never observed without ownership.
static mut GUARD: MaybeUninit<GlobalGuard<MANAGER>> = MaybeUninit::uninit();

unsafe extern "C" {
}

/// Initialize the pinned global kernel mutex before any manager access.
///
/// # Safety
/// Call once during module initialization, before concurrent manager calls.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_software_manager_lock_init() {
    // SAFETY: The caller guarantees one initialization before first use.
    unsafe { MANAGER.init() };
}

/// Acquire the manager lock, rejecting atomic and recursive entry.
#[no_mangle]
pub extern "C" fn nv_rs_software_manager_lock() -> i32 {
    // SAFETY: The C helper only reads current execution-context flags.
    if !unsafe { nv_rs_clock_store_process_context() } {
        return -(bindings::EWOULDBLOCK as i32);
    }
    let current = Task::current_raw();
    if OWNER.load(Ordering::Acquire) == current {
        return -(bindings::EDEADLK as i32);
    }
    let guard = MANAGER.lock();
    // SAFETY: Holding MANAGER gives exclusive access to the guard slot.
    unsafe { ptr::addr_of_mut!(GUARD).write(MaybeUninit::new(guard)) };
    OWNER.store(current, Ordering::Release);
    0
}

/// Release the manager lock held by the current task.
#[no_mangle]
pub extern "C" fn nv_rs_software_manager_unlock() {
    let current = Task::current_raw();
    if OWNER.load(Ordering::Acquire) != current {
        return;
    }
    OWNER.store(ptr::null_mut(), Ordering::Release);
    // SAFETY: This task previously wrote the guard after locking MANAGER.
    // Dropping it releases the kernel mutex, after which another task may write.
    unsafe { (*ptr::addr_of_mut!(GUARD)).assume_init_drop() };
}

// Direct same-crate calls to native Rust modules.
#[cfg(nv_rs_unified)]
use crate::clock_store_native::nv_rs_clock_store_process_context;

// Standalone FFI declarations for individually compiled oracle and guest modules.
#[cfg(not(nv_rs_unified))]
unsafe extern "C" {
    fn nv_rs_clock_store_process_context() -> bool;
}
