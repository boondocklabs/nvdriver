#[path = "../../target/unified-crate/abi.rs"]
mod nv_rs_abi;
#[path = "../../target/unified-crate/core/lib.rs"]
mod nv_rs_core;
#[path = "../../target/unified-crate/native/dmabuf_vram_abi.rs"]
mod dmabuf_vram_abi;
#[path = "../../target/unified-crate/native/mem_ops_native.rs"]
mod mem_ops_native;
// SPDX-License-Identifier: MIT
// One Rust crate for the nvidia_rs Linux-facing implementation.

#[path = "../../target/unified-crate/native/diagnostic_native.rs"]
mod diagnostic_native;
#[path = "../../target/unified-crate/native/rmapi_task_native.rs"]
mod rmapi_task_native;
#[path = "../../target/unified-crate/native/rmapi_params_native.rs"]
mod rmapi_params_native;
#[path = "../../target/unified-crate/native/rmapi_ioctl_native.rs"]
mod rmapi_ioctl_native;
#[path = "../../target/unified-crate/native/uvm_memory_native.rs"]
mod uvm_memory_native;
#[path = "../../target/unified-crate/native/uvm_dma_native.rs"]
mod uvm_dma_native;
#[path = "../../target/unified-crate/native/uvm_device_native.rs"]
mod uvm_device_native;
#[path = "../../target/unified-crate/native/uvm_exports.rs"]
mod uvm_exports;
#[path = "../../target/unified-crate/native/modeset_dma.rs"]
mod modeset_dma;
#[path = "../../target/unified-crate/native/modeset_exports.rs"]
mod modeset_exports;
#[path = "../../target/unified-crate/native/pci_driver_native.rs"]
mod pci_driver_native;
#[cfg(nv_rs_unified)]
#[path = "../../target/unified-crate/native/retained_native.rs"]
mod retained_native;
// The VFIO variant's host and retirement contracts are shared with the
// host fixture. They do not register a VFIO variant on their own.
#[allow(dead_code)]
#[path = "../vfio_vgpu/mod.rs"]
mod vfio_vgpu;
#[cfg(nv_rs_unified)]
#[path = "../../target/unified-crate/native/sleep_buffer_native.rs"]
mod sleep_buffer_native;
#[path = "../../target/unified-crate/native/gpu_owner_native.rs"]
mod gpu_owner_native;
#[path = "../../target/unified-crate/native/gsp_native.rs"]
mod gsp_native;
#[path = "../../target/unified-crate/native/dma_native.rs"]
mod dma_native;
#[path = "../../target/unified-crate/native/dmabuf_native.rs"]
mod dmabuf_native;
#[path = "../../target/unified-crate/native/p2p_native.rs"]
mod p2p_native;
#[path = "../../target/unified-crate/native/irq_native.rs"]
mod irq_native;
#[path = "../../target/unified-crate/native/clock_native.rs"]
mod clock_native;
#[path = "../../target/unified-crate/native/clock_store_native.rs"]
mod clock_store_native;
#[path = "../../target/unified-crate/native/registry_native.rs"]
mod registry_native;
#[path = "../../target/unified-crate/native/software_manager_native.rs"]
mod software_manager_native;
#[path = "../../target/unified-crate/native/nano_timer_native.rs"]
mod nano_timer_native;
#[path = "../../target/unified-crate/native/event_work_native.rs"]
mod event_work_native;
#[path = "../../target/unified-crate/native/thread_native.rs"]
mod thread_native;
#[path = "../../target/unified-crate/native/thread_state_native.rs"]
mod thread_state_native;
#[path = "../../target/unified-crate/native/rom_native.rs"]
mod rom_native;
#[path = "../../target/unified-crate/native/rom_fw_native.rs"]
mod rom_fw_native;
#[path = "../../target/unified-crate/native/rom_acpi_native.rs"]
mod rom_acpi_native;
#[path = "../../target/unified-crate/native/acpi_power_native.rs"]
mod acpi_power_native;
#[path = "../../target/unified-crate/native/rmapi_cpu_native.rs"]
mod rmapi_cpu_native;
#[path = "../../target/unified-crate/native/pci_adapter_native.rs"]
mod pci_adapter_native;
#[path = "../../target/unified-crate/native/scheduling_native.rs"]
mod scheduling_native;
#[path = "../../target/unified-crate/native/uvm_page_native.rs"]
mod uvm_page_native;
#[cfg(CONFIG_HWMON)]
#[path = "../../target/unified-crate/native/hwmon_native.rs"]
mod hwmon_native;
#[cfg(not(CONFIG_HWMON))]
#[path = "../../target/unified-crate/native/hwmon_stub.rs"]
mod hwmon_stub;
#[cfg(CONFIG_HWMON)]
pub(crate) use hwmon_native as hwmon_impl;
#[cfg(not(CONFIG_HWMON))]
pub(crate) use hwmon_stub as hwmon_impl;
#[cfg(all(CONFIG_COMMON_CLK, CONFIG_RESET_CONTROLLER, CONFIG_PM))]
#[path = "../../target/unified-crate/native/platform_driver_native.rs"]
mod platform_driver_native;
#[cfg(CONFIG_PROC_FS)]
#[path = "../../target/unified-crate/native/rmapi_proc_native.rs"]
mod rmapi_proc_native;

include!("../../target/unified-crate/driver_root.rs");

const __LOG_PREFIX: &[u8] = b"nvidia_rs\0";

#[path = "../common/trace.rs"]
mod trace;
mod trace_native;
