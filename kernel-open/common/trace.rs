// SPDX-License-Identifier: MIT
//! Shared event types. All three modules are built with the same Rust toolchain.
#![allow(dead_code)]

#[repr(u32)]
#[derive(Clone, Copy)]
pub(crate) enum Sem {
    WaiterRegister,
    WaiterFire,
    SetValue,
    FenceCreate,
    FenceSignal,
    FenceTimeout,
    WaitArm,
    WaitFire,
    Attach,
}

#[repr(u32)]
#[derive(Clone, Copy)]
pub(crate) enum Flip {
    Commit,
    Done,
    Fail,
}

#[cfg(not(nv_rs_unified))]
unsafe extern "Rust" {
    #[link_name = "nv_rs_trace_semsurf"]
    pub(crate) safe fn semsurf(kind: Sem, obj: u64, index: u64, a: u64, b: u64, status: i32);
    #[link_name = "nv_rs_trace_flip"]
    pub(crate) safe fn flip(kind: Flip, head: u32, a: u64, b: u64, status: i32);
    #[link_name = "nv_rs_trace_timeout"]
    pub(crate) safe fn timeout(value: i64, budget_ms: u32);
}
