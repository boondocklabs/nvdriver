// SPDX-License-Identifier: MIT

//! Fault-injection checks for the production IRQ adapter.

use super::*;
use core::sync::atomic::{AtomicUsize, Ordering};
use host::{configure, handler, inspect, reset, Pci, Route};

const IO: i32 = -5;
const BUSY: i32 = -16;
const NO_DEVICE: i32 = -19;
const INVALID: i32 = -22;
const NO_SPACE: i32 = -28;
const NOT_SUPPORTED: i32 = -95;
const NO_IRQ: u32 = bindings::irqreturn::IRQ_NONE;
const HANDLED: u32 = bindings::irqreturn::IRQ_HANDLED;
const WAKE_THREAD: u32 = bindings::irqreturn::IRQ_WAKE_THREAD;

static RETIRED: AtomicUsize = AtomicUsize::new(0);

extern "C" fn retire_after_handlers(owner: *mut c_void) {
    assert_eq!(inspect(|state| state.requested()), 0);
    assert_ne!(unsafe { nv_rs_irq_vectors(owner) }, 0);
    RETIRED.fetch_add(1, Ordering::Relaxed);
}

#[derive(Default)]
struct Callbacks {
    mask_error: i32,
    fail_masks: u32,
    remove_on_mask: u32,
    remove_on_unmask: bool,
    pci: *const Pci,
    temporary: u32,
    owner: *mut Owner,
    latch_on_unmask: bool,
    unmask_error: i32,
    top_result: u32,
    masks: u32,
    unmasks: u32,
    tops: u32,
    threads: u32,
}

unsafe extern "C" fn mask(raw: *mut c_void) -> i32 {
    let callbacks = unsafe { &mut *raw.cast::<Callbacks>() };
    callbacks.masks += 1;
    if callbacks.remove_on_mask == callbacks.masks {
        // SAFETY: the fixture owns this PCI allocation through teardown.
        unsafe { (*callbacks.pci).removed.set(true) };
    }
    if callbacks.fail_masks & (1 << callbacks.masks) != 0 {
        return IO;
    }
    callbacks.mask_error
}

unsafe extern "C" fn unmask(raw: *mut c_void) -> i32 {
    let callbacks = unsafe { &mut *raw.cast::<Callbacks>() };
    callbacks.unmasks += 1;
    assert!(inspect(|state| state.requested()) > 0);
    if callbacks.remove_on_unmask {
        // SAFETY: the fixture owns this PCI allocation through teardown.
        unsafe { (*callbacks.pci).removed.set(true) };
    }
    if callbacks.latch_on_unmask {
        // SAFETY: this synchronous callback runs under the owner's mutex.
        unsafe { (*callbacks.owner).all_bank_fail_closed.set(true) };
    }
    callbacks.unmask_error
}

unsafe extern "C" fn top(raw: *mut c_void, _: u32) -> u32 {
    let callbacks = unsafe { &mut *raw.cast::<Callbacks>() };
    callbacks.tops += 1;
    callbacks.top_result
}

unsafe extern "C" fn thread(raw: *mut c_void, _: u32) {
    unsafe { (*raw.cast::<Callbacks>()).threads += 1 };
}

static OPS: Ops = Ops {
    mask: Some(mask),
    unmask: Some(unmask),
    top: Some(top),
    thread: Some(thread),
};

struct Fixture {
    pci: Box<Pci>,
    callbacks: Box<Callbacks>,
    owner: *mut c_void,
}

impl Fixture {
    fn new() -> Self {
        reset();
        Self {
            pci: Box::new(Pci::new()),
            callbacks: Box::new(Callbacks {
                top_result: WAKE_THREAD,
                ..Default::default()
            }),
            owner: ptr::null_mut(),
        }
    }

    fn live(&mut self, mode: u32) {
        if mode == INTX {
            configure(|s| {
                s.choose_mode = INTX;
                s.vector_result = 1;
            });
        }
        assert_eq!(self.prepare(mode, 4), 0);
        self.callbacks.pci = &raw const *self.pci;
        self.callbacks.owner = self.owner.cast();
        self.callbacks.masks = 0;
    }

    fn armed(&mut self, mode: u32) {
        self.live(mode);
        assert_eq!(self.arm(), 0);
        self.callbacks.unmasks = 0;
    }

    fn quiesce(&self) -> i32 {
        // SAFETY: the fixture owns the live IRQ.
        unsafe { nv_rs_irq_quiesce(self.owner) }
    }

    fn fail_closed(&self) {
        // SAFETY: the fixture owns the live IRQ.
        unsafe {
            assert_eq!(nv_rs_irq_fail_closed(self.owner), IO);
            assert!(irq_is_all_bank_fail_closed(self.owner));
        }
    }

    fn clear_latch(&self) {
        // SAFETY: model a completed all-bank verification.
        unsafe { irq_clear_all_bank_fail_closed(self.owner) };
    }

    fn assert_state(&self, armed: bool, mask_required: bool) {
        // SAFETY: the fixture has no concurrent callbacks.
        let irq = unsafe { &*self.owner.cast::<Owner>() };
        assert_eq!(irq.hot.armed.load(Ordering::Acquire), armed);
        assert_eq!(irq.mask_required.get(), mask_required);
        assert_eq!(irq.lines_enabled.get(), armed && irq.mode != INTX);
    }

    fn lost(&mut self) {
        // SAFETY: hardware is modeled as gone and teardown is exclusive.
        assert_eq!(unsafe { nv_rs_irq_close_lost(self.owner) }, 0);
        self.owner = ptr::null_mut();
    }

    fn prepare(&mut self, modes: u32, max: u32) -> i32 {
        let callbacks = (&raw mut *self.callbacks).cast();
        unsafe {
            nv_rs_irq_prepare(
                self.pci.pointer(),
                modes,
                max,
                (&raw const OPS).cast(),
                callbacks,
                &mut self.owner,
            )
        }
    }

    fn cold(&mut self, config: u32, admitted: u32, msi: bool, legacy: bool) -> i32 {
        let callbacks = (&raw mut *self.callbacks).cast();
        unsafe {
            nv_rs_irq_prepare_cold_pci(
                self.pci.pointer(),
                config,
                admitted,
                msi,
                legacy,
                (&raw const OPS).cast(),
                callbacks,
                &mut self.owner,
            )
        }
    }

    fn register(&mut self) -> i32 {
        unsafe {
            nv_rs_irq_register_cold_pci(self.pci.pointer(), 1, 2, true, true, &mut self.owner)
        }
    }

    fn bind(&mut self) -> i32 {
        unsafe {
            nv_rs_irq_bind(
                self.owner,
                (&raw const OPS).cast(),
                (&raw mut *self.callbacks).cast(),
            )
        }
    }

    fn arm(&self) -> i32 {
        unsafe { nv_rs_irq_arm(self.owner) }
    }

    fn close(&mut self) -> i32 {
        let status = unsafe { nv_rs_irq_close(self.owner) };
        if status == 0 {
            self.owner = ptr::null_mut();
        }
        status
    }

    fn top(&self) -> u32 {
        let handler = handler(0);
        unsafe { (handler.top)(100, handler.cookie) }
    }

    fn threaded(&self) -> u32 {
        let handler = handler(0);
        unsafe { (handler.thread)(100, handler.cookie) }
    }

    fn assert_closed(&self) {
        assert!(self.owner.is_null());
        assert_eq!(self.pci.refs.get(), 1);
        reset();
    }
}

macro_rules! case {
    ($name:ident, $fixture:ident, $body:block) => {
        #[test]
        fn $name() {
            let mut $fixture = Fixture::new();
            $body
            $fixture.assert_closed();
        }
    };
}

case!(msix_dispatch_stays_masked_until_armed, f, {
    assert_eq!(f.prepare(7, 4), 0);
    assert_eq!(
        (
            f.callbacks.masks,
            f.pci.refs.get(),
            inspect(|s| s.module_refs)
        ),
        (1, 2, 1)
    );
    assert_eq!(
        unsafe { (nv_rs_irq_vectors(f.owner), nv_rs_irq_mode(f.owner)) },
        (2, MSIX)
    );
    assert_eq!(f.top(), NO_IRQ);
    assert_eq!(f.callbacks.tops, 0);
    assert_eq!(f.arm(), 0);
    assert_eq!(inspect(|s| s.enables), 2);
    assert_eq!(f.top(), WAKE_THREAD);
    assert_eq!(f.threaded(), HANDLED);
    assert_eq!(f.callbacks.threads, 1);
    assert_eq!(f.arm(), BUSY);
    assert_eq!(f.close(), 0);
    assert_eq!(inspect(|s| s.disables), 2);
});

case!(allocation_failure_releases_the_lease, f, {
    configure(|s| s.fail_alloc = true);
    assert_eq!(f.prepare(7, 4), NO_SPACE);
});

case!(partial_request_failure_joins_installed_handlers, f, {
    configure(|s| s.fail_request = Some(1));
    assert_eq!(f.prepare(7, 4), BUSY);
    assert_eq!(inspect(|s| s.syncs), 1);
});

case!(mask_failure_before_registration_releases_the_lease, f, {
    f.callbacks.mask_error = IO;
    assert_eq!(f.prepare(7, 4), IO);
});

case!(intx_never_disables_the_shared_linux_line, f, {
    configure(|s| {
        s.choose_mode = INTX;
        s.vector_result = 1;
    });
    assert_eq!(f.prepare(7, 4), 0);
    assert_eq!(handler(0).flags, bindings::IRQF_SHARED);
    assert_eq!(f.arm(), 0);
    assert_eq!(inspect(|s| s.enables), 0);
    assert_eq!(unsafe { nv_rs_irq_quiesce(f.owner) }, 0);
    assert_eq!(inspect(|s| s.disables), 0);
    assert_eq!(f.close(), 0);
});

case!(msi_failed_close_retains_handlers_and_module_pin, f, {
    configure(|s| {
        s.choose_mode = MSI;
        s.vector_result = 1;
    });
    assert_eq!(f.prepare(7, 4), 0);
    assert_eq!(unsafe { nv_rs_irq_mode(f.owner) }, MSI);
    assert_eq!(f.arm(), 0);
    f.callbacks.mask_error = IO;
    assert_eq!(f.close(), IO);
    assert_eq!(
        (
            f.pci.refs.get(),
            inspect(|s| s.requested()),
            inspect(|s| s.module_refs)
        ),
        (2, 1, 1)
    );
    f.callbacks.mask_error = 0;
    assert_eq!(f.close(), 0);
});

case!(failed_unmask_can_retry_after_mask_and_vector_disable, f, {
    assert_eq!(f.prepare(7, 4), 0);
    f.callbacks.unmask_error = IO;
    assert_eq!(f.arm(), IO);
    assert_eq!(inspect(|s| (s.enables, s.disables)), (2, 2));
    f.callbacks.unmask_error = 0;
    assert_eq!(f.arm(), 0);
    assert_eq!(inspect(|s| s.enables), 4);
    assert_eq!(f.close(), 0);
});

case!(failed_unmask_and_mask_disarm_but_keep_handlers, f, {
    assert_eq!(f.prepare(7, 4), 0);
    f.callbacks.unmask_error = IO;
    f.callbacks.mask_error = BUSY;
    assert_eq!(f.arm(), BUSY);
    assert_eq!(inspect(|s| (s.disables, s.requested(), s.syncs)), (2, 2, 2));
    f.assert_state(false, true);
    f.callbacks.mask_error = 0;
    f.callbacks.unmask_error = 0;
    assert_eq!(f.close(), 0);
});

case!(removal_blocks_callbacks_and_skips_device_masking, f, {
    assert_eq!(f.prepare(7, 4), 0);
    assert_eq!(f.arm(), 0);
    f.pci.removed.set(true);
    assert_eq!(f.top(), NO_IRQ);
    f.callbacks.mask_error = IO;
    assert_eq!(f.close(), 0);
});

case!(initial_pin_rejection_leaves_no_owner, f, {
    configure(|s| s.module_available = false);
    assert_eq!(f.prepare(7, 4), NO_DEVICE);
});

case!(invalid_request_leaves_no_owner, f, {
    assert_eq!(f.prepare(0, 4), INVALID);
    assert_eq!(f.prepare(7, 9), INVALID);
    assert_eq!(
        unsafe {
            nv_rs_irq_prepare(
                f.pci.pointer(),
                7,
                4,
                (&raw const OPS).cast(),
                ptr::null_mut(),
                &mut f.owner,
            )
        },
        INVALID
    );
    assert_eq!(f.close(), INVALID);
});

case!(unknown_hal_result_is_not_dispatched, f, {
    f.callbacks.top_result = 99;
    assert_eq!(f.prepare(7, 4), 0);
    assert_eq!(f.arm(), 0);
    assert_eq!(f.top(), NO_IRQ);
    assert_eq!(f.close(), 0);
});

case!(cold_msix_admission_is_capped_at_eight_vectors, f, {
    configure(|s| s.vector_result = 8);
    assert_eq!(f.cold(1, 32, true, true), 0);
    inspect(|s| assert_eq!(s.attempts, [Route(MSIX, 8, 8)]));
    assert_eq!(f.close(), 0);
});

case!(cold_attempt_order_is_msix_then_msi_then_intx, f, {
    configure(|s| {
        s.rejected_modes = MSIX | MSI;
        s.choose_mode = INTX;
        s.vector_result = 1;
    });
    assert_eq!(f.cold(1, 4, true, true), 0);
    inspect(|s| {
        assert_eq!(
            s.attempts,
            [Route(MSIX, 4, 4), Route(MSI, 1, 1), Route(INTX, 1, 1)]
        )
    });
    assert_eq!(f.close(), 0);
});

case!(cold_handler_registration_failure_does_not_fall_back, f, {
    configure(|s| s.fail_request = Some(1));
    assert_eq!(f.cold(1, 2, true, true), BUSY);
    inspect(|s| assert_eq!(s.attempts, [Route(MSIX, 2, 2)]));
});

case!(cold_msi_disabled_uses_only_intx, f, {
    configure(|s| {
        s.choose_mode = INTX;
        s.vector_result = 1;
    });
    assert_eq!(f.cold(2, 4, true, true), 0);
    inspect(|s| assert_eq!(s.attempts, [Route(INTX, 1, 1)]));
    assert_eq!(f.close(), 0);
});

case!(cold_no_admitted_mode_skips_vector_allocation, f, {
    assert_eq!(f.cold(0, 4, true, false), IO);
    assert!(inspect(|s| s.attempts.is_empty()));
});

case!(registered_unbound_handlers_cannot_arm_or_dispatch, f, {
    assert_eq!(f.register(), 0);
    assert_eq!(inspect(|s| s.requested()), 2);
    assert_eq!(f.arm(), NOT_SUPPORTED);
    assert_eq!(f.top(), NO_IRQ);
    assert_eq!(f.threaded(), NO_IRQ);
    assert_eq!(inspect(|s| s.enables), 0);
    assert_eq!(f.close(), 0);
    assert!(inspect(|s| s.syncs) >= 2);
});

case!(
    late_binding_stale_mask_must_be_verified_before_cleanup,
    f,
    {
        assert_eq!(f.register(), 0);
        f.callbacks.mask_error = -(bindings::ESTALE as i32);
        assert_eq!(f.bind(), f.callbacks.mask_error);
        assert_eq!(f.callbacks.masks, 2);
        f.assert_state(false, true);
        assert_eq!(f.arm(), NOT_SUPPORTED);
        assert_eq!(f.top(), NO_IRQ);
        assert_eq!(f.close(), IO);
        assert_eq!(inspect(|s| s.requested()), 2);
        f.callbacks.mask_error = 0;
        assert_eq!(f.close(), 0);
    }
);

case!(cold_capability_query_and_boot_timeout, f, {
    f.pci.pdev.msix_cap = 1;
    f.pci.pdev.msi_cap = 1;
    f.pci.pdev.irq = 17;
    let pci = f.pci.pointer();
    let (mut count, mut msi, mut legacy) = (0, false, false);
    // SAFETY: PCI lease and outputs are live through each synchronous query.
    unsafe {
        assert_eq!(
            nv_rs_irq_cold_capabilities(ptr::null_mut(), true, &mut count, &mut msi, &mut legacy),
            INVALID
        );
        assert_eq!(
            nv_rs_irq_cold_capabilities(pci, true, ptr::null_mut(), &mut msi, &mut legacy),
            INVALID
        );
        f.pci.removed.set(true);
        assert_eq!(
            nv_rs_irq_cold_capabilities(pci, true, &mut count, &mut msi, &mut legacy),
            NO_DEVICE
        );
        f.pci.removed.set(false);
        configure(|s| s.vector_result = IO);
        assert_eq!(
            nv_rs_irq_cold_capabilities(pci, false, &mut count, &mut msi, &mut legacy),
            0
        );
        assert_eq!((count, msi, legacy), (0, true, true));
        assert_eq!(
            nv_rs_irq_cold_capabilities(pci, true, &mut count, &mut msi, &mut legacy),
            IO
        );
        configure(|s| s.vector_result = 4);
        assert_eq!(
            nv_rs_irq_cold_capabilities(pci, true, &mut count, &mut msi, &mut legacy),
            0
        );
        assert_eq!((count, msi, legacy), (4, true, true));
        nv_rs_irq_msix_boot_timeout(pci, 0xab);
        assert_eq!(inspect(|s| s.warning), None);
        configure(|s| s.allow_warning = true);
        nv_rs_irq_msix_boot_timeout(pci, 0xab);
        assert_eq!(inspect(|s| s.warning), Some(0xab));
    }
});

case!(late_binding_retries_a_failed_mask_and_binds_only_once, f, {
    assert_eq!(f.register(), 0);
    f.callbacks.mask_error = IO;
    assert_eq!(f.bind(), IO);
    assert_eq!(f.arm(), NOT_SUPPORTED);
    assert_eq!(inspect(|s| s.enables), 0);
    f.callbacks.mask_error = 0;
    assert_eq!(f.bind(), 0);
    assert_eq!(f.bind(), BUSY);
    assert_eq!(f.arm(), 0);
    assert_eq!(f.top(), WAKE_THREAD);
    assert_eq!(f.threaded(), HANDLED);
    assert_eq!(f.close(), 0);
});

case!(unbound_registration_failure_joins_installed_handlers, f, {
    configure(|s| s.fail_request = Some(1));
    assert_eq!(f.register(), BUSY);
});

case!(close_notification_runs_after_handlers_drain, f, {
    assert_eq!(f.register(), 0);
    let before = RETIRED.load(Ordering::Relaxed);
    assert_eq!(
        unsafe { nv_rs_irq_close_notify(f.owner, Some(retire_after_handlers)) },
        0
    );
    f.owner = ptr::null_mut();
    assert_eq!(RETIRED.load(Ordering::Relaxed), before + 1);
});

case!(runtime_failed_close_acquires_one_pin_until_retry, f, {
    configure(|s| {
        s.runtime_kthread = true;
        s.choose_mode = MSI;
        s.vector_result = 1;
    });
    assert_eq!(f.prepare(7, 4), 0);
    assert_eq!(
        (
            inspect(|s| s.module_refs),
            f.pci.refs.get(),
            inspect(|s| s.requested())
        ),
        (0, 2, 1)
    );
    assert_eq!(f.arm(), 0);
    f.callbacks.mask_error = IO;
    assert_eq!(f.close(), IO);
    assert_eq!(inspect(|s| (s.module_refs, s.requested())), (1, 1));
    assert_eq!(f.close(), IO);
    assert_eq!(inspect(|s| (s.module_refs, s.requested())), (1, 1));
    f.callbacks.mask_error = 0;
    assert_eq!(f.close(), 0);
});

case!(unload_forces_msi_teardown_if_the_runtime_cannot_pin, f, {
    configure(|s| {
        s.runtime_kthread = true;
        s.choose_mode = MSI;
        s.vector_result = 1;
    });
    assert_eq!(f.prepare(7, 4), 0);
    assert_eq!(
        (
            inspect(|s| s.module_refs),
            f.pci.refs.get(),
            inspect(|s| s.requested())
        ),
        (0, 2, 1)
    );
    assert_eq!(f.arm(), 0);
    f.callbacks.mask_error = IO;
    configure(|s| s.module_available = false);
    assert_eq!(f.close(), 0);
    assert_eq!(inspect(|s| (s.disables, s.intx_disabled)), (1, 0));
});

case!(
    unload_disables_intx_at_the_function_without_touching_the_shared_line,
    f,
    {
        configure(|s| {
            s.runtime_kthread = true;
            s.choose_mode = INTX;
            s.vector_result = 1;
        });
        assert_eq!(f.prepare(7, 4), 0);
        assert_eq!(
            (
                inspect(|s| s.module_refs),
                f.pci.refs.get(),
                inspect(|s| s.requested())
            ),
            (0, 2, 1)
        );
        assert_eq!(f.arm(), 0);
        f.callbacks.mask_error = IO;
        configure(|s| s.module_available = false);
        assert_eq!(f.close(), 0);
        assert_eq!(inspect(|s| (s.disables, s.intx_disabled)), (0, 1));
    }
);

case!(lost_owner_skips_mask_but_joins_handlers, f, {
    f.armed(MSIX);
    f.callbacks.mask_error = IO;
    f.lost();
    assert_eq!(f.callbacks.masks, 0);
    assert_eq!(inspect(|s| s.disables), 2);
});

case!(post_sync_failure_restores_armed_lines, f, {
    f.armed(MSIX);
    f.callbacks.fail_masks = 1 << 2;
    assert_eq!(f.quiesce(), IO);
    f.assert_state(true, false);
    assert_eq!(f.top(), WAKE_THREAD);
    assert_eq!((f.callbacks.masks, f.callbacks.unmasks), (2, 1));
    assert_eq!(f.close(), 0);
});

case!(removed_during_first_mask_does_not_rearm, f, {
    f.armed(MSIX);
    f.callbacks.remove_on_mask = 1;
    f.callbacks.mask_error = IO;
    assert_eq!(f.quiesce(), 0);
    f.assert_state(false, false);
    assert_eq!((f.callbacks.masks, f.callbacks.unmasks), (1, 0));
    assert_eq!(f.close(), 0);
});

case!(removed_during_post_sync_mask_does_not_rearm, f, {
    f.armed(MSIX);
    f.callbacks.remove_on_mask = 2;
    f.callbacks.fail_masks = 1 << 2;
    assert_eq!(f.quiesce(), 0);
    f.assert_state(false, false);
    assert_eq!((f.callbacks.masks, f.callbacks.unmasks), (2, 0));
    assert_eq!(f.close(), 0);
});

case!(arm_post_sync_failure_retains_until_close_retry, f, {
    f.live(MSIX);
    f.callbacks.unmask_error = IO;
    f.callbacks.fail_masks = 1 << 2;
    assert_eq!(f.arm(), IO);
    f.assert_state(false, true);
    f.callbacks.mask_error = BUSY;
    assert_eq!(f.close(), BUSY);
    assert_eq!(inspect(|s| s.requested()), 2);
    f.callbacks.mask_error = 0;
    assert_eq!(f.close(), 0);
});

case!(removed_during_rollback_unmask_joins_handlers, f, {
    f.armed(MSIX);
    f.callbacks.fail_masks = 1 << 2;
    f.callbacks.unmask_error = IO;
    f.callbacks.remove_on_unmask = true;
    assert_eq!(f.quiesce(), 0);
    f.assert_state(false, false);
    assert_eq!(inspect(|s| (s.syncs, s.disables)), (4, 4));
    assert_eq!(f.close(), 0);
});

case!(removed_during_final_mask_ends_rollback, f, {
    f.armed(MSIX);
    f.callbacks.fail_masks = (1 << 2) | (1 << 4);
    f.callbacks.unmask_error = IO;
    f.callbacks.remove_on_mask = 4;
    assert_eq!(f.quiesce(), 0);
    f.assert_state(false, false);
    assert_eq!((f.callbacks.masks, f.callbacks.unmasks), (4, 1));
    assert_eq!(f.close(), 0);
});

case!(final_restore_failure_latches_mask, f, {
    f.armed(MSIX);
    f.callbacks.fail_masks = (1 << 2) | (1 << 4);
    f.callbacks.unmask_error = IO;
    assert_eq!(f.quiesce(), IO);
    f.assert_state(false, true);
    assert_eq!((f.callbacks.masks, f.callbacks.unmasks), (4, 2));
    assert_eq!(f.close(), 0);
});

case!(rollback_mask_failure_disarms, f, {
    f.armed(MSIX);
    f.callbacks.fail_masks = (1 << 2) | (1 << 3);
    f.callbacks.unmask_error = IO;
    assert_eq!(f.quiesce(), IO);
    f.assert_state(false, true);
    assert_eq!((f.callbacks.masks, f.callbacks.unmasks), (3, 1));
    assert_eq!(f.close(), 0);
});

case!(stale_mask_disarms_lines, f, {
    f.armed(MSIX);
    f.callbacks.mask_error = -116;
    assert_eq!(f.quiesce(), IO);
    f.assert_state(false, true);
    assert_eq!(f.top(), NO_IRQ);
    f.callbacks.mask_error = 0;
    assert_eq!(f.close(), 0);
});

case!(stale_intx_inhibits_once_and_recovers, f, {
    f.armed(INTX);
    f.callbacks.mask_error = -116;
    assert_eq!(f.quiesce(), IO);
    assert_eq!(f.quiesce(), IO);
    f.assert_state(false, true);
    assert_eq!(inspect(|s| (s.intx_disabled, s.disables)), (1, 0));
    f.callbacks.mask_error = 0;
    assert_eq!(f.arm(), 0);
    assert_eq!(inspect(|s| s.intx_enabled), 1);
    assert_eq!(f.close(), 0);
});

case!(intx_post_sync_arm_failure_stays_inhibited, f, {
    f.live(INTX);
    f.callbacks.unmask_error = IO;
    f.callbacks.fail_masks = 1 << 2;
    assert_eq!(f.arm(), IO);
    f.assert_state(false, true);
    assert_eq!(inspect(|s| (s.intx_disabled, s.disables)), (1, 0));
    assert_eq!(f.close(), 0);
    assert_eq!(inspect(|s| s.intx_enabled), 1);
});

case!(intx_initial_arm_failure_stays_inhibited, f, {
    f.live(INTX);
    f.callbacks.unmask_error = IO;
    f.callbacks.mask_error = BUSY;
    assert_eq!(f.arm(), BUSY);
    f.assert_state(false, true);
    assert_eq!(inspect(|s| (s.intx_disabled, s.disables)), (1, 0));
    f.callbacks.mask_error = 0;
    assert_eq!(f.close(), 0);
});

case!(successful_mask_after_failed_restore_completes_drain, f, {
    f.armed(MSIX);
    f.callbacks.fail_masks = 1 << 2;
    f.callbacks.unmask_error = IO;
    assert_eq!(f.quiesce(), 0);
    assert_eq!(f.callbacks.masks, 4);
    f.assert_state(false, false);
    assert_eq!(f.close(), 0);
});

case!(stall_only_mask_cannot_clear_all_bank_failure, f, {
    f.live(INTX);
    f.callbacks.unmask_error = IO;
    assert_eq!(f.arm(), IO);
    f.fail_closed();
    assert_eq!(f.quiesce(), IO);
    assert_eq!(f.close(), IO);
    assert_eq!(f.arm(), IO);
    assert_eq!(inspect(|s| (s.intx_disabled, s.intx_enabled)), (1, 0));
    f.clear_latch();
    assert_eq!(f.close(), 0);
    assert_eq!(inspect(|s| s.intx_enabled), 1);
});

case!(lost_intx_owner_stays_inhibited, f, {
    f.live(INTX);
    f.fail_closed();
    f.lost();
    assert_eq!(inspect(|s| (s.intx_disabled, s.intx_enabled)), (1, 0));
});

case!(unbound_cold_owner_requires_all_bank_verification, f, {
    assert_eq!(f.register(), 0);
    f.fail_closed();
    assert_eq!(f.quiesce(), IO);
    assert_eq!(f.close(), IO);
    assert_eq!(f.bind(), 0);
    assert_eq!(f.close(), IO);
    f.clear_latch();
    assert_eq!(f.close(), 0);
});

case!(
    failed_first_mask_preserves_live_handlers_and_requires_retry,
    f,
    {
        f.armed(MSIX);
        f.callbacks.mask_error = IO;
        assert_eq!(f.quiesce(), IO);
        f.assert_state(true, true);
        assert_eq!(f.top(), WAKE_THREAD);
        f.callbacks.mask_error = 0;
        assert_eq!(f.close(), 0);
    }
);

case!(hot_unplug_does_not_restore_intx, f, {
    f.armed(INTX);
    f.fail_closed();
    f.pci.removed.set(true);
    assert_eq!(f.quiesce(), 0);
    f.assert_state(false, false);
    assert_eq!(f.close(), 0);
    assert_eq!(inspect(|s| s.intx_enabled), 0);
});

case!(arm_rollback_keeps_new_all_bank_latch, f, {
    f.live(INTX);
    f.fail_closed();
    f.clear_latch();
    f.callbacks.latch_on_unmask = true;
    f.callbacks.unmask_error = IO;
    assert_eq!(f.arm(), IO);
    f.assert_state(false, true);
    assert_eq!(f.close(), IO);
    assert_eq!(inspect(|s| s.intx_enabled), 0);
    f.clear_latch();
    assert_eq!(f.close(), 0);
});

unsafe extern "C" fn temporary(raw: *mut c_void) -> i32 {
    // SAFETY: called under the transition and top locks with the fixture's binding.
    let c = unsafe { &mut *raw.cast::<Callbacks>() };
    // SAFETY: the fixture retains its owner until the last callback.
    assert!(unsafe { (*c.owner).hot.top_lock.try_lock() }.is_err());
    c.temporary += 1;
    c.unmask_error
}

case!(
    temporary_unmask_matches_binding_and_runs_under_top_lock_once,
    f,
    {
        f.live(MSIX);
        f.callbacks.unmask_error = IO;
        // SAFETY: both callbacks use this fixture's binding.
        assert_eq!(
            unsafe { nv_rs_irq_arm_with(f.owner, unmask, temporary) },
            IO
        );
        assert_eq!((f.callbacks.temporary, f.callbacks.masks), (1, 2));
        f.callbacks.unmask_error = 0;
        // SAFETY: a mismatched callback must leave the default binding intact.
        assert_eq!(unsafe { nv_rs_irq_arm_with(f.owner, mask, temporary) }, 0);
        assert_eq!((f.callbacks.temporary, f.callbacks.unmasks), (1, 1));
        assert_eq!(f.close(), 0);
    }
);

extern "C" fn verify_closing(owner: *mut c_void) {
    // SAFETY: retirement runs after synchronization while the owner is still live.
    unsafe {
        assert_eq!(nv_rs_irq_arm(owner), NO_DEVICE);
        assert_eq!(nv_rs_irq_arm_with(owner, unmask, temporary), NO_DEVICE);
        assert_eq!(nv_rs_irq_quiesce(owner), NO_DEVICE);
        assert_eq!(quiesce_hardirq_lost(owner), NO_DEVICE);
        assert_eq!(
            nv_rs_irq_bind(owner, (&raw const OPS).cast(), owner),
            NO_DEVICE
        );
        assert_eq!(nv_rs_irq_fail_closed(owner), NO_DEVICE);
    }
}

case!(
    failed_close_can_retry_while_retirement_fences_new_operations,
    f,
    {
        f.armed(MSIX);
        f.callbacks.mask_error = IO;
        assert_eq!(f.close(), IO);
        f.callbacks.mask_error = 0;
        assert_eq!(f.quiesce(), 0);
        assert_eq!(f.arm(), 0);
        // SAFETY: the fixture transfers ownership and keeps its callback data live.
        assert_eq!(
            unsafe { nv_rs_irq_close_notify(f.owner, Some(verify_closing)) },
            0
        );
        f.owner = ptr::null_mut();
    }
);

case!(lost_primary_drain_defers_thread_join_until_close, f, {
    f.armed(MSIX);
    f.callbacks.mask_error = IO;
    // SAFETY: the fixture retains the lost owner until close.
    unsafe {
        assert_eq!(quiesce_hardirq_lost(ptr::null_mut()), INVALID);
        assert_eq!(quiesce_hardirq_lost(f.owner), 0);
    }
    assert_eq!(f.callbacks.masks, 0);
    assert_eq!(f.top(), NO_IRQ);
    assert_eq!(
        inspect(|s| (s.nosync_disables, s.hard_syncs, s.syncs, s.requested())),
        (2, 2, 0, 2)
    );
    // SAFETY: repeating the drain while still holding the same lease is valid.
    assert_eq!(unsafe { quiesce_hardirq_lost(f.owner) }, 0);
    assert_eq!(
        inspect(|s| (s.nosync_disables, s.hard_syncs, s.disables, s.syncs)),
        (2, 4, 0, 0)
    );
    f.lost();
    assert_eq!(f.callbacks.masks, 0);
    assert_eq!(
        inspect(|s| (s.nosync_disables, s.disables, s.requested())),
        (2, 0, 0)
    );
    assert!(inspect(|s| s.syncs) >= 2);
});

case!(forced_primary_rechecks_armed_under_top_lock, f, {
    f.armed(MSIX);
    // SAFETY: the fixture owns the registered handlers throughout the race.
    let irq = unsafe { &*f.owner.cast::<Owner>() };
    assert!(irq.hot.armed.load(Ordering::Acquire));
    // Simulate the forced primary being descheduled between its first check
    // and lock acquisition, while D3hot preparation drains the owner.
    // SAFETY: the owner remains live through deferred close.
    assert_eq!(unsafe { quiesce_hardirq_lost(f.owner) }, 0);
    assert_eq!(dispatch_top(&irq.hot, 0), NO_IRQ);
    assert_eq!(f.callbacks.tops, 0);
    f.lost();
});

case!(lost_primary_drain_keeps_shared_intx_enabled, f, {
    f.armed(INTX);
    // SAFETY: the fixture owns this shared-line registration.
    assert_eq!(unsafe { quiesce_hardirq_lost(f.owner) }, 0);
    assert_eq!(
        inspect(|s| (s.nosync_disables, s.hard_syncs, s.disables, s.syncs)),
        (0, 1, 0, 0)
    );
    f.lost();
});
