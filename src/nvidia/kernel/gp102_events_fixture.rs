// SPDX-License-Identifier: MIT
//! Host-side MSI registration, callbacks and RM event routing for GP102.
//! Register accesses use the shared PCI MMIO fixture.

use super::{c_void, IrqCallbacks};
use std::cell::RefCell;

#[derive(Default)]
struct Vector {
    enabled: bool,
    prepare_rc: i32,
    arm_rc: i32,
    close_rc: i32,
    prepares: u32,
    arms: u32,
    closes: u32,
    lost: u32,
    masks: u32,
    unmasks: u32,
    allowed: u32,
    max_vectors: u32,
    callbacks: Option<IrqCallbacks>,
    ctx: *mut c_void,
}

#[derive(Default)]
struct State {
    gpu: u32,
    events: u32,
    irq: Vector,
    post_rc: i32,
    posts: u32,
    last_mask: u32,
    later: u32,
}

std::thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn state<T>(op: impl FnOnce(&mut State) -> T) -> T {
    STATE.with(|s| op(&mut s.borrow_mut()))
}

pub(super) fn fixture_gpu_id(id: u32) {
    state(|s| s.gpu = id);
}

pub(super) unsafe fn nv_rs_pci_gpu_id(_: *mut c_void) -> u32 {
    state(|s| s.gpu)
}

pub(super) unsafe fn nv_rs_bringup_note(_: *mut c_void, _: u32, _: u32) {}

pub(super) unsafe fn fixture_gp102_events_set(mask: u32) {
    state(|s| s.events = mask);
}

pub(super) fn fixture_gp102_events() -> u32 {
    state(|s| s.events)
}

pub(super) unsafe fn fixture_gp102_engine_events_set(rc: i32) {
    state(|s| {
        s.post_rc = rc;
        s.posts = 0;
        s.last_mask = 0;
        s.later = 0;
    });
}

pub(super) unsafe fn fixture_gp102_engine_events_counts(
    posts: &mut u32,
    mask: &mut u32,
    later: &mut u32,
) {
    (*posts, *mask, *later) = state(|s| (s.posts, s.last_mask, s.later));
}

pub(super) unsafe fn nv_rs_rmapi_engine_events(gpu: u32, mask: u32) -> i32 {
    state(|s| {
        assert_eq!(s.gpu, gpu);
        s.posts += 1;
        s.last_mask = mask;
        s.post_rc
    })
}

pub(super) unsafe fn nv_rs_rmapi_engine_events_later() {
    state(|s| s.later += 1);
}

pub(super) unsafe fn fixture_gp102_irq_mock(
    enabled: bool,
    prepare_rc: i32,
    arm_rc: i32,
    close_rc: i32,
) {
    state(|s| {
        s.irq = Vector {
            enabled,
            prepare_rc,
            arm_rc,
            close_rc,
            ..Vector::default()
        }
    });
}

pub(super) unsafe fn fixture_gp102_irq_close_rc_set(rc: i32) {
    state(|s| s.irq.close_rc = rc);
}

pub(super) unsafe fn fixture_gp102_irq_counts(
    prepares: &mut u32,
    arms: &mut u32,
    closes: &mut u32,
) {
    (*prepares, *arms, *closes) = state(|s| (s.irq.prepares, s.irq.arms, s.irq.closes));
}

pub(super) unsafe fn fixture_gp102_irq_callback_counts(unmasks: &mut u32, masks: &mut u32) {
    (*unmasks, *masks) = state(|s| (s.irq.unmasks, s.irq.masks));
}

pub(super) unsafe fn fixture_gp102_irq_prepare_params(allowed: &mut u32, max_vectors: &mut u32) {
    (*allowed, *max_vectors) = state(|s| (s.irq.allowed, s.irq.max_vectors));
}

pub(super) unsafe fn fixture_gp102_irq_close_lost_count() -> u32 {
    state(|s| s.irq.lost)
}
pub(super) unsafe fn fixture_gp102_irq_last_ctx() -> *mut c_void {
    state(|s| s.irq.ctx)
}

fn sentinel() -> *mut c_void {
    core::ptr::dangling_mut::<u8>().cast()
}

pub(super) unsafe fn nv_rs_irq_prepare(
    _: *mut c_void,
    allowed: u32,
    max_vectors: u32,
    ops: *const IrqCallbacks,
    ctx: *mut c_void,
    out: &mut *mut c_void,
) -> i32 {
    assert!(!ctx.is_null());
    state(|s| {
        let v = &mut s.irq;
        assert!(v.enabled);
        v.prepares += 1;
        v.allowed = allowed;
        v.max_vectors = max_vectors;
        // SAFETY: prepare is passed a pointer to the static callback table.
        v.callbacks = Some(unsafe { *ops });
        v.ctx = ctx;
        if v.prepare_rc == 0 {
            *out = sentinel();
        }
        v.prepare_rc
    })
}

pub(super) unsafe fn nv_rs_irq_arm(irq: *mut c_void) -> i32 {
    assert_eq!(irq, sentinel());
    let (ops, ctx, rc) = state(|s| {
        let v = &mut s.irq;
        assert!(v.enabled);
        v.arms += 1;
        v.unmasks += u32::from(v.arm_rc == 0);
        (v.callbacks.unwrap(), v.ctx, v.arm_rc)
    });
    if rc != 0 {
        return rc;
    }
    // SAFETY: the prepared context is live and the fixture borrow has ended.
    unsafe { (ops.unmask)(ctx) }
}

pub(super) unsafe fn nv_rs_irq_close(irq: *mut c_void) -> i32 {
    assert_eq!(irq, sentinel());
    let (ops, ctx, rc) = state(|s| {
        let v = &mut s.irq;
        assert!(v.enabled);
        v.closes += 1;
        v.masks += 1;
        (v.callbacks.unwrap(), v.ctx, v.close_rc)
    });
    // SAFETY: the prepared context is live until close and the fixture borrow has ended.
    unsafe { (ops.mask)(ctx) };
    rc
}

pub(super) unsafe fn nv_rs_irq_close_lost(irq: *mut c_void) -> i32 {
    assert_eq!(irq, sentinel());
    state(|s| {
        assert!(s.irq.enabled);
        s.irq.lost += 1;
        s.irq.close_rc
    })
}
