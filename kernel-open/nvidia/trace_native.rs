// SPDX-License-Identifier: MIT
//! Native Linux trace events shared by nvidia_rs, modeset and DRM.

use crate::trace::{Failure, Flip, Sem};

#[unsafe(no_mangle)]
pub fn nv_rs_trace_semsurf(kind: Sem, obj: u64, index: u64, a: u64, b: u64, status: i32) {
    #[cfg(CONFIG_EVENT_TRACING)]
    events::semsurf::emit(kind as u32, obj, index, a, b, status);
    #[cfg(not(CONFIG_EVENT_TRACING))]
    let _ = (kind, obj, index, a, b, status);
}

#[unsafe(no_mangle)]
pub fn nv_rs_trace_flip(kind: Flip, head: u32, a: u64, b: u64, status: i32) {
    #[cfg(CONFIG_EVENT_TRACING)]
    events::kms_flip::emit(kind as u32, head, a, b, status);
    #[cfg(not(CONFIG_EVENT_TRACING))]
    let _ = (kind, head, a, b, status);
}

#[unsafe(no_mangle)]
pub fn nv_rs_trace_timeout(value: i64, budget_ms: u32) {
    nv_rs_trace_failure(Failure::ForceComplete, value, budget_ms);
}

#[unsafe(no_mangle)]
pub fn nv_rs_trace_failure(site: Failure, value: i64, budget_ms: u32) {
    #[cfg(CONFIG_EVENT_TRACING)]
    {
        use Failure::*;
        let (module, operation) = match site {
            ForceComplete => const { (field("nvidia_rs_drm"), field("force_complete")) },
            Hshub => const { (field("nvidia_rs"), field("hshub_update")) },
            GrReset => const { (field("nvidia_rs"), field("gr_reset")) },
            GrResetFinish => const { (field("nvidia_rs"), field("gr_reset_finish")) },
            DiagnosticOpen => const { (field("nvidia_rs"), field("diagnostic_open")) },
            PciDma => const { (field("nvidia_rs"), field("pci_quiesce_dma")) },
            RmFree => const { (field("nvidia_rs_modeset"), field("kms_rm_free")) },
            DisplayAlloc => const { (field("nvidia_rs_modeset"), field("display_alloc")) },
            HdmiEnable => const { (field("nvidia_rs_modeset"), field("hdmi_enable")) },
            WindowIdle => const { (field("nvidia_rs_modeset"), field("window_idle")) },
        };
        // Format every site at compile time. No variable-length string
        // operations or allocator calls are permitted in a trace producer.
        const fn field(text: &str) -> [u8; 24] {
            assert!(text.len() < 24);
            let mut bytes = [0; 24];
            let mut i = 0;
            while i < text.len() {
                bytes[i] = text.as_bytes()[i];
                i += 1;
            }
            bytes
        }
        events::fail::emit(module, operation, value, budget_ms);
    }
    #[cfg(not(CONFIG_EVENT_TRACING))]
    let _ = (site, value, budget_ms);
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
