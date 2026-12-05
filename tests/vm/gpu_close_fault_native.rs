// SPDX-License-Identifier: MIT

//! Guest-only fault injection around the production DMA close body.

use core::{
    ffi::c_void,
    sync::atomic::{AtomicI32, Ordering},
};
use kernel::bindings;

static FAILURES: AtomicI32 = AtomicI32::new(0);

unsafe extern "C" {
    fn nv_rs_dma_context_close_inner(context: *mut c_void) -> i32;
}

#[no_mangle]
extern "C" fn vm_gpu_fail_closes(count: u32) {
    FAILURES.store(count as i32, Ordering::Relaxed);
}

#[no_mangle]
unsafe extern "C" fn nv_rs_dma_context_close(context: *mut c_void) -> i32 {
    let failure = FAILURES.fetch_update(Ordering::SeqCst, Ordering::Relaxed, |remaining| {
        (remaining > 0).then(|| remaining - 1)
    });
    if failure.is_ok() {
        return -(bindings::EBUSY as i32);
    }
    unsafe { nv_rs_dma_context_close_inner(context) }
}
