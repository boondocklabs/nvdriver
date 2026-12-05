// SPDX-License-Identifier: MIT

#[repr(C)]
#[derive(Default)]
pub(crate) struct LifetimeReport {
    pub(crate) checks: u32,
    pub(crate) gpu_cleanup_retries: u32,
    pub(crate) gpu_register_checks: u32,
    pub(crate) gpu_operation_checks: u32,
    pub(crate) nano_timer_checks: u32,
    pub(crate) os_event_checks: u32,
    pub(crate) device_software_checks: u32,
    pub(crate) gpu_registry_checks: u32,
    pub(crate) native_memory_checks: u32,
    pub(crate) gpu_registry_cleanup_retries: u32,
}
