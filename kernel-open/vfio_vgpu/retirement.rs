// SPDX-License-Identifier: GPL-2.0-only
//! VF retirement. The VF lock serializes close, removal and the delayed
//! worker. Each entry point borrows that same state exclusively.

use super::bridge::Mediator;

pub const RETRY_MS: u32 = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    RetireMediator,
    DetachIoas,
    UnbindIommufd,
}

pub trait Device {
    #[cfg(CONFIG_IOMMUFD)]
    type Binding;
    /// Success requires hardware confirmation that bus mastering is off.
    fn fence_dma(&mut self) -> Result<(), i32>;
    #[cfg(CONFIG_IOMMUFD)]
    fn unbind(&mut self, binding: Self::Binding);
    fn queue_retry(&mut self, delay_ms: u32);
    /// Non-blocking: a racing worker rechecks the pending action under lock.
    fn cancel_retry(&mut self);
}

/// The retirement record owns the VF and binding until fence and settlement.
/// Neither a Type1 device nor a VF without a mediator may skip the fence.
pub struct Retirement<D: Device, M: Mediator> {
    device: D,
    mediator: Option<M>,
    #[cfg(CONFIG_IOMMUFD)]
    binding: Option<D::Binding>,
    action: Option<Action>,
}

impl<D: Device, M: Mediator> Retirement<D, M> {
    pub fn new(
        device: D,
        mediator: Option<M>,
        #[cfg(CONFIG_IOMMUFD)] binding: Option<D::Binding>,
        action: Action,
    ) -> Self {
        Self {
            device,
            mediator,
            #[cfg(CONFIG_IOMMUFD)]
            binding,
            action: Some(action),
        }
    }

    pub fn pending(&self) -> Option<Action> {
        self.action
    }

    #[cfg(CONFIG_IOMMUFD)]
    pub fn binding(&self) -> Option<&D::Binding> {
        self.binding.as_ref()
    }

    /// Used for both synchronous close and deferred retries. A PF detach
    /// failure is returned to the caller even if fencing also failed.
    /// Ok(false) means that the remaining steps will be retried.
    pub fn advance(&mut self) -> Result<bool, i32> {
        if self.action.is_none() {
            return Ok(true);
        }
        let detached = self.mediator.as_mut().map_or(Ok(()), Mediator::detach);
        // Always fence, including on failed detach. An open cdev can retain
        // its IOAS across reset, even when there is no binding to unbind.
        let fenced = self.device.fence_dma();
        if detached.is_err() || fenced.is_err() {
            self.device.queue_retry(RETRY_MS);
            return detached.map(|()| false);
        }
        #[cfg(CONFIG_IOMMUFD)]
        if let Some(binding) = self.binding.take() {
            self.device.unbind(binding);
        }
        if let Some(mediator) = self.mediator.as_mut() {
            if mediator.settle().is_err() {
                self.device.queue_retry(RETRY_MS);
                return Ok(false);
            }
        }
        self.action = None;
        self.device.cancel_retry();
        Ok(true)
    }

    /// Cancel retry submission and transfer the whole retirement to the PF.
    /// The caller synchronizes any in-flight worker before dropping the VF lock owner.
    pub fn handoff(mut self) -> Self {
        self.device.cancel_retry();
        self
    }
}
