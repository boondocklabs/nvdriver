// SPDX-License-Identifier: GPL-2.0-only
//! Run the actual VF retirement and IRQ decoder with synthetic device callbacks.
#[allow(dead_code)]
#[path = "../../kernel-open/vfio_vgpu/mod.rs"]
mod vfio_vgpu;
use std::{cell::RefCell, rc::Rc};
use vfio_vgpu::{
    bridge::Mediator,
    irqs::IrqOp,
    retirement::{Action, Device, Retirement},
};

#[derive(Clone, Default)]
struct Mock(Rc<RefCell<State>>);

#[derive(Default)]
struct State {
    detach_fails: bool,
    fence_fails: bool,
    settle_fails: bool,
    queued: bool,
    log: Vec<&'static str>,
}

impl Mock {
    fn check(&self, expected: &[&str], queued: bool) {
        let mut state = self.0.borrow_mut();
        assert_eq!(state.log, expected);
        assert_eq!(state.queued, queued);
        state.log.clear();
    }

    fn start(&self, action: Action) -> Retirement<Self, Self> {
        Retirement::new(
            self.clone(),
            Some(self.clone()),
            #[cfg(CONFIG_IOMMUFD)]
            None,
            action,
        )
    }
}

impl Device for Mock {
    #[cfg(CONFIG_IOMMUFD)]
    type Binding = u32;

    #[cfg(CONFIG_IOMMUFD)]
    fn unbind(&mut self, binding: Self::Binding) {
        assert_eq!(binding, 42);
        self.0.borrow_mut().log.push("unbind");
    }

    fn fence_dma(&mut self) -> Result<(), i32> {
        let mut state = self.0.borrow_mut();
        state.log.push("fence");
        if state.fence_fails {
            Err(-5)
        } else {
            Ok(())
        }
    }

    fn queue_retry(&mut self, delay_ms: u32) {
        assert_eq!(delay_ms, 100);
        let mut state = self.0.borrow_mut();
        state.log.push("queue");
        state.queued = true;
    }

    fn cancel_retry(&mut self) {
        let mut state = self.0.borrow_mut();
        state.log.push("cancel");
        state.queued = false;
    }
}

impl Mediator for Mock {
    fn detach(&mut self) -> Result<(), i32> {
        let mut state = self.0.borrow_mut();
        state.log.push("detach");
        if state.detach_fails {
            Err(-16)
        } else {
            Ok(())
        }
    }

    fn settle(&mut self) -> Result<(), i32> {
        let mut state = self.0.borrow_mut();
        state.log.push("settle");
        if state.settle_fails {
            Err(-11)
        } else {
            Ok(())
        }
    }
}

#[test]
fn failed_detach_always_fences_then_synchronous_close_cancels_pending_retry() {
    let mock = Mock::default();
    let mut owner = mock.start(Action::RetireMediator);
    mock.0.borrow_mut().detach_fails = true;
    for also_fail_fence in [false, true] {
        mock.0.borrow_mut().fence_fails = also_fail_fence;
        assert_eq!(owner.advance(), Err(-16));
        assert_eq!(owner.pending(), Some(Action::RetireMediator));
        mock.check(&["detach", "fence", "queue"], true);
    }
    mock.0.borrow_mut().detach_fails = false;
    mock.0.borrow_mut().fence_fails = false;
    assert_eq!(owner.advance(), Ok(true));
    assert_eq!(owner.pending(), None);
    mock.check(&["detach", "fence", "settle", "cancel"], false);
    // A worker already past cancellation does not touch a reopened mediator.
    assert_eq!(owner.advance(), Ok(true));
    mock.check(&[], false);
}

#[test]
fn type1_fence_failure_prevents_settlement_and_handoff_cancels_the_worker() {
    let mock = Mock::default();
    let mut owner = mock.start(Action::RetireMediator);
    mock.0.borrow_mut().fence_fails = true;
    assert_eq!(owner.advance(), Ok(false));
    mock.check(&["detach", "fence", "queue"], true);
    let mut pending = owner.handoff();
    assert_eq!(pending.pending(), Some(Action::RetireMediator));
    mock.check(&["cancel"], false);
    mock.0.borrow_mut().fence_fails = false;
    assert_eq!(pending.advance(), Ok(true));
    mock.check(&["detach", "fence", "settle", "cancel"], false);
}

#[test]
fn binding_unbound_once_after_fence_even_on_settlement_retry() {
    let mock = Mock::default();
    let mut owner = Retirement::new(
        mock.clone(),
        Some(mock.clone()),
        #[cfg(CONFIG_IOMMUFD)]
        Some(42),
        Action::UnbindIommufd,
    );
    mock.0.borrow_mut().fence_fails = true;
    assert_eq!(owner.advance(), Ok(false));
    mock.check(&["detach", "fence", "queue"], true);
    #[cfg(CONFIG_IOMMUFD)]
    assert_eq!(owner.binding(), Some(&42));

    mock.0.borrow_mut().fence_fails = false;
    mock.0.borrow_mut().settle_fails = true;
    assert_eq!(owner.advance(), Ok(false));
    assert_eq!(owner.pending(), Some(Action::UnbindIommufd));
    #[cfg(CONFIG_IOMMUFD)]
    {
        mock.check(&["detach", "fence", "unbind", "settle", "queue"], true);
        assert_eq!(owner.binding(), None);
    }
    #[cfg(not(CONFIG_IOMMUFD))]
    mock.check(&["detach", "fence", "settle", "queue"], true);
    mock.0.borrow_mut().settle_fails = false;
    assert_eq!(owner.advance(), Ok(true));
    mock.check(&["detach", "fence", "settle", "cancel"], false);
}

#[test]
fn ioas_without_mediator_still_needs_hardware_fence() {
    let mock = Mock::default();
    let mut owner = Retirement::<_, Mock>::new(
        mock.clone(),
        None,
        #[cfg(CONFIG_IOMMUFD)]
        None,
        Action::DetachIoas,
    );
    mock.0.borrow_mut().fence_fails = true;
    assert_eq!(owner.advance(), Ok(false));
    mock.check(&["fence", "queue"], true);
    mock.0.borrow_mut().fence_fails = false;
    assert_eq!(owner.advance(), Ok(true));
    mock.check(&["fence", "cancel"], false);
}

#[test]
fn vfio_set_irqs_requires_trigger_and_exactly_one_data_flag() {
    for flags in 0..64 {
        for count in [0, 1, u32::MAX] {
            let expected = match flags {
                0x24 => IrqOp::EventFds,
                0x21 if count == 0 => IrqOp::Disable,
                0x21 | 0x22 => IrqOp::Loopback,
                _ => IrqOp::Unsupported,
            };
            assert_eq!(IrqOp::decode(flags, count), expected);
        }
    }
}
