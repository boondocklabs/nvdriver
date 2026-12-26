// SPDX-License-Identifier: MIT
//! Native Linux trace events shared by nvidia_rs, modeset and DRM.

use crate::trace::{Flip, Sem};

#[no_mangle]
pub fn nv_rs_trace_semsurf(kind: Sem, obj: u64, index: u64, a: u64, b: u64, status: i32) {
    #[cfg(CONFIG_EVENT_TRACING)]
    events::semsurf::emit(kind as u32, obj, index, a, b, status);
    #[cfg(not(CONFIG_EVENT_TRACING))]
    let _ = (kind, obj, index, a, b, status);
}

#[no_mangle]
pub fn nv_rs_trace_flip(kind: Flip, head: u32, a: u64, b: u64, status: i32) {
    #[cfg(CONFIG_EVENT_TRACING)]
    events::kms_flip::emit(kind as u32, head, a, b, status);
    #[cfg(not(CONFIG_EVENT_TRACING))]
    let _ = (kind, head, a, b, status);
}

#[no_mangle]
pub fn nv_rs_trace_timeout(value: i64, budget_ms: u32) {
    #[cfg(CONFIG_EVENT_TRACING)]
    events::fail::emit(*b"nvidia_rs_drm\0", *b"force_complete\0", value, budget_ms);
    #[cfg(not(CONFIG_EVENT_TRACING))]
    let _ = (value, budget_ms);
}

pub(crate) fn rm_op(client: u32, escape: u32, id: u32, status: u32) {
    #[cfg(CONFIG_EVENT_TRACING)]
    events::rm_op::emit(client, escape, id, status);
    #[cfg(not(CONFIG_EVENT_TRACING))]
    let _ = (client, escape, id, status);
}

#[cfg(CONFIG_EVENT_TRACING)]
#[path = "trace_events.rs"]
mod events;
