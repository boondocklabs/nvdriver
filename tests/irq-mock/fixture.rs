// SPDX-License-Identifier: MIT

//! Fault-injection checks for the production IRQ adapter.

use super::*;
use host::{configure, handler, inspect, reset, Pci, Route};
use core::sync::atomic::{AtomicUsize, Ordering};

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
    callbacks.mask_error
}

unsafe extern "C" fn unmask(raw: *mut c_void) -> i32 {
    let callbacks = unsafe { &mut *raw.cast::<Callbacks>() };
    callbacks.unmasks += 1;
    assert!(inspect(|state| state.requested()) > 0);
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

case!(failed_unmask_and_mask_leave_live_handlers, f, {
    assert_eq!(f.prepare(7, 4), 0);
    f.callbacks.unmask_error = IO;
    f.callbacks.mask_error = BUSY;
    assert_eq!(f.arm(), BUSY);
    assert_eq!(inspect(|s| (s.disables, s.requested())), (0, 2));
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
    assert_eq!(unsafe { nv_rs_irq_close_notify(f.owner, Some(retire_after_handlers)) }, 0);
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
