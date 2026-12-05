// SPDX-License-Identifier: MIT

//! ARM64 readl/writel trace events for kernels without the Rust crate.

use super::bindings::{static_key, tracepoint};
use core::{arch::asm, ffi::c_void};

unsafe extern "C" {
    static __tracepoint_rwmmio_read: tracepoint;
    static __tracepoint_rwmmio_post_read: tracepoint;
    static __tracepoint_rwmmio_write: tracepoint;
    static __tracepoint_rwmmio_post_write: tracepoint;

    fn log_read_mmio(width: u8, address: *const c_void, caller: usize, parent: usize);
    fn log_post_read_mmio(
        value: u64,
        width: u8,
        address: *const c_void,
        caller: usize,
        parent: usize,
    );
    fn log_write_mmio(value: u64, width: u8, address: *mut c_void, caller: usize, parent: usize);
    fn log_post_write_mmio(
        value: u64,
        width: u8,
        address: *mut c_void,
        caller: usize,
        parent: usize,
    );
}

fn enabled(event: *const tracepoint) -> bool {
    // The tracepoint key is a kernel atomic_t. The logger rechecks its own
    // tracepoint if it changes between this read and the external call.
    // Kernels use either a static_key here or a static_key_false whose
    // first field is the same static_key.
    let key = unsafe { (&raw const (*event).key).cast::<static_key>() };
    unsafe { (&raw const (*key).enabled.counter).read_volatile() > 0 }
}

pub(super) struct TraceSite {
    caller: usize,
    parent: usize,
}

impl TraceSite {
    #[inline(always)]
    pub(super) fn capture() -> Self {
        let caller;
        let parent;
        // Read x30 before any calls, strip its PAC via the backward-compatible
        // XPACLRI hint, then restore the original signed return address.
        unsafe {
            asm!(
                "mov {saved}, x30",
                "hint #7",
                "mov {parent}, x30",
                "mov x30, {saved}",
                "adr {caller}, 2f",
                "2:",
                saved = out(reg) _,
                caller = out(reg) caller,
                parent = out(reg) parent,
                options(nomem, nostack, preserves_flags),
            );
        }
        Self { caller, parent }
    }

    pub(super) unsafe fn before_read(&self, address: *const c_void) {
        if enabled(&raw const __tracepoint_rwmmio_read) {
            unsafe { log_read_mmio(32, address, self.caller, self.parent) };
        }
    }

    pub(super) unsafe fn after_read(&self, address: *const c_void, value: u32) {
        if enabled(&raw const __tracepoint_rwmmio_post_read) {
            unsafe { log_post_read_mmio(value.into(), 32, address, self.caller, self.parent) };
        }
    }

    pub(super) unsafe fn before_write(&self, address: *mut c_void, value: u32) {
        if enabled(&raw const __tracepoint_rwmmio_write) {
            unsafe { log_write_mmio(value.into(), 32, address, self.caller, self.parent) };
        }
    }

    pub(super) unsafe fn after_write(&self, address: *mut c_void, value: u32) {
        if enabled(&raw const __tracepoint_rwmmio_post_write) {
            unsafe { log_post_write_mmio(value.into(), 32, address, self.caller, self.parent) };
        }
    }
}
