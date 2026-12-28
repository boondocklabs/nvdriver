// SPDX-License-Identifier: MIT

//! Current-thread identity snapshot for the Rust driver core.

use core::ptr;
use kernel::bindings;
use kernel::cpu;
use kernel::task::Task;

#[repr(C)]
/// The stable C ABI snapshot consumed by the Rust core.
#[derive(Clone, Copy, Default)]
pub struct ThreadContext {
    pub thread_id: u64,
    pub cpu: u32,
    pub in_interrupt: u32,
}

/// Identity for comparing callers while the original task remains alive.
pub(crate) fn current_thread_token() -> u64 {
    Task::current_raw().addr() as u64
}

/// Snapshot the current task and CPU without retaining either one.
///
/// # Safety
/// `out` must point to writable `ThreadContext` storage when non-null.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_thread_current(out: *mut ThreadContext) -> i32 {
    if out.is_null() {
        return -(bindings::EINVAL as i32);
    }
    // The scheduling adapter reports the same in_interrupt() bit as the
    // former C implementation. An interrupt cannot migrate; for a process,
    // migration is held off while its CPU and PID are sampled.
    let in_interrupt = unsafe { nv_rs_os_context() } & 2 != 0;
    if !in_interrupt {
        // SAFETY: Paired before returning, and valid in process context.
        unsafe { bindings::migrate_disable() };
    }
    let cpu = cpu::CpuId::current().as_u32();
    let thread_id = if in_interrupt {
        0
    } else {
        // SAFETY: The current task remains live throughout this call.
        unsafe { Task::current() }.pid() as u64
    };
    if !in_interrupt {
        // SAFETY: Pairs with migrate_disable above.
        unsafe { bindings::migrate_enable() };
    }
    // SAFETY: The caller supplies writable storage for the C ABI structure.
    unsafe {
        ptr::write(
            out,
            ThreadContext {
                thread_id,
                cpu,
                in_interrupt: u32::from(in_interrupt),
            },
        )
    };
    0
}

/// Return the kernel's upper bound for CPU identifiers.
#[no_mangle]
pub extern "C" fn nv_rs_thread_cpu_id_limit() -> u32 {
    cpu::nr_cpu_ids()
}

// Direct same-crate calls to native Rust modules.
#[cfg(nv_rs_unified)]
use crate::scheduling_native::nv_rs_os_context;

// Standalone FFI declarations for individually compiled oracle and guest modules.
#[cfg(not(nv_rs_unified))]
unsafe extern "C" {
    fn nv_rs_os_context() -> u32;
}
