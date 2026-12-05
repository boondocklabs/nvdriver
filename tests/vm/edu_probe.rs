// SPDX-License-Identifier: MIT

//! Orchestrate the Linux adapter tests from the QEMU EDU PCI probe.

use core::{ffi::c_void, mem::MaybeUninit, ptr};
use kernel::{bindings as b, prelude::*};

use super::{
    edu_irq_fixture::{vm_edu_dma_irq_checks, Report as IrqReport},
    fault_word_test::{vm_fault_words_removed, vm_fault_words_test, Owner as FaultWords},
};

#[path = "edu_rom_fw_types.rs"]
mod edu_rom_fw_types;
use edu_rom_fw_types::{Pending, TestResult};

#[repr(C)]
#[derive(Default)]
struct LifetimeReport {
    checks: u32,
    gpu_cleanup_retries: u32,
    gpu_register_checks: u32,
    gpu_operation_checks: u32,
    nano_timer_checks: u32,
    os_event_checks: u32,
    device_software_checks: u32,
    gpu_registry_checks: u32,
    native_memory_checks: u32,
    gpu_registry_cleanup_retries: u32,
}

unsafe extern "C" {
    fn nv_rs_pci_open(dev: *mut b::pci_dev, pci: *mut *mut c_void) -> i32;
    fn nv_rs_pci_put(pci: *mut c_void);
    fn nv_rs_pci_mark_removed(pci: *mut c_void);
    fn nv_rs_pci_read32(pci: *mut c_void, offset: u64, value: *mut u32) -> i32;
    fn nv_rs_pci_bar0_fill32(pci: *mut c_void, offset: u64, value: u32, count: u32) -> i32;
    fn vm_edu_pci_metadata_matches(dev: *mut b::pci_dev, pci: *mut c_void) -> bool;
    fn vm_edu_gsp_services_check(pci: *mut c_void, dev: *mut b::pci_dev) -> u32;
    fn vm_edu_expected_rom_status(dev: *mut b::pci_dev) -> u32;
    fn vm_edu_pci_memory_checks(dev: *mut b::pci_dev, pci: *mut c_void, rom_status: u32) -> u32;
    fn vm_edu_scheduling_context_transitions() -> bool;
    fn vm_edu_gpu_lifetime(pci: *mut c_void, report: *mut LifetimeReport);
    fn vm_registry_native_check() -> u32;
    fn vm_host_services() -> i32;
    fn vm_thread_state() -> i32;
    fn vm_rom_cpu_test() -> i32;
    fn vm_rom_fw_test(pci: *mut c_void, result: *mut TestResult) -> i32;
    fn vm_rom_fw_hold(pci: *mut c_void, pending: *mut Pending, result: *mut TestResult) -> i32;
    fn vm_rom_fw_removed(pending: *mut Pending, result: *mut TestResult) -> i32;
    fn vm_rust_backing_size() -> usize;
    fn vm_rust_backing_align() -> usize;
    fn vm_rust_backing(pci: *mut c_void, storage: *mut c_void, size: usize) -> i32;
    fn vm_edu_probe_passed();
}

macro_rules! check {
    ($checks:ident, $condition:expr) => {
        assert!($condition, "NV_RS_VM_FAIL {}", stringify!($condition));
        $checks += 1;
    };
}

unsafe fn backing_checks(pci: *mut c_void, checks: &mut u32) -> i32 {
    let mut count = 0;
    // Preserve the original check against the production fixture's storage
    // contract by allocating from the guest slab with the same GFP flags.
    unsafe {
        let size = vm_rust_backing_size();
        check!(count, size > 0 && size < 65536);
        let storage = b::__kmalloc_noprof(size, b::GFP_KERNEL | b::__GFP_ZERO);
        check!(count, !storage.is_null());
        check!(
            count,
            storage.addr().is_multiple_of(vm_rust_backing_align())
        );
        let result = vm_rust_backing(pci, storage, size);
        check!(count, result >= 35);
        b::kfree(storage);
        *checks += count;
        result
    }
}

/// The PCI core supplies the live EDU device. All tests finish in this probe.
#[no_mangle]
unsafe extern "C" fn vm_edu_probe(pdev: *mut b::pci_dev, _: *const b::pci_device_id) -> i32 {
    let mut checks = 0;
    let mut pci = ptr::null_mut();
    // All pointer arguments are owned storage, or are derived from the live
    // PCI device and driver lease retained for the entire probe.
    unsafe {
        check!(checks, nv_rs_pci_open(pdev, &mut pci) == 0);
        check!(checks, vm_edu_pci_metadata_matches(pdev, pci));
        checks += vm_registry_native_check();
        checks += vm_edu_gsp_services_check(pci, pdev);
        checks += vm_edu_pci_memory_checks(pdev, pci, vm_edu_expected_rom_status(pdev));

        let mut value = 0;
        check!(checks, nv_rs_pci_read32(pci, 0, &mut value) == 0);
        check!(checks, value & 0xff == 0xed);
        check!(checks, nv_rs_pci_bar0_fill32(pci, 4, 0x12345678, 1) == 0);
        check!(checks, nv_rs_pci_read32(pci, 4, &mut value) == 0);
        check!(checks, value == !0x12345678);
        check!(checks, vm_edu_scheduling_context_transitions());

        let host_os_checks = vm_host_services();
        check!(checks, host_os_checks == 9);
        let thread_state_checks = vm_thread_state();
        check!(checks, thread_state_checks == 12);
        let rom_cpu_checks = vm_rom_cpu_test();
        check!(checks, rom_cpu_checks == 5);
        let mut fw = MaybeUninit::<TestResult>::uninit();
        check!(checks, vm_rom_fw_test(pci, fw.as_mut_ptr()) == 0);
        let mut fw = fw.assume_init();
        let mut fault_words = MaybeUninit::<FaultWords>::uninit();
        check!(
            checks,
            vm_fault_words_test(pci, fault_words.as_mut_ptr()) == 0
        );
        let rust_backing_checks = backing_checks(pci, &mut checks);

        let domain = b::iommu_get_domain_for_dev(&raw mut (*pdev).dev);
        let translated = !domain.is_null()
            && matches!(
                (*domain).type_,
                b::IOMMU_DOMAIN_DMA | b::IOMMU_DOMAIN_DMA_FQ
            );

        let mut irq = MaybeUninit::<IrqReport>::uninit();
        vm_edu_dma_irq_checks(pci, irq.as_mut_ptr());
        let irq = irq.assume_init();
        checks += irq.checks;
        let mut fw_pending = MaybeUninit::<Pending>::uninit();
        check!(
            checks,
            vm_rom_fw_hold(pci, fw_pending.as_mut_ptr(), &mut fw) == 0
        );
        let mut lifetime = LifetimeReport::default();
        vm_edu_gpu_lifetime(pci, &mut lifetime);
        checks += lifetime.checks;
        check!(
            checks,
            vm_rom_fw_removed(fw_pending.as_mut_ptr(), &mut fw) == 0
        );
        check!(
            checks,
            vm_fault_words_removed(fault_words.as_mut_ptr()) == 0
        );
        let fault_word_checks = (*fault_words.as_ptr()).checks;
        check!(checks, irq.host_irq_checks >= 8);

        nv_rs_pci_mark_removed(pci);
        nv_rs_pci_put(pci);
        vm_edu_probe_passed();
        pr_info!(
            "NV_RS_VM_PASS {{\"checks\":{},\"rust_backing_checks\":{},\
             \"gpu_cleanup_retries\":{},\"gpu_register_checks\":{},\"gpu_operation_checks\":{},\
             \"dma_poll_reads\":{},\"host_os_checks\":{},\"host_irq_checks\":{},\
             \"thread_state_checks\":{},\"nano_timer_checks\":{},\"os_event_checks\":{},\
             \"device_software_checks\":{},\"gpu_registry_checks\":{},\"native_memory_checks\":{},\
             \"gpu_registry_cleanup_retries\":{},\"rom_cpu_checks\":{},\"fault_word_checks\":{},\
             \"rom_fw_checks\":{},\"rom_fw_uc_pages\":{},\"rom_fw_cached_pages\":{},\
             \"rom_fw_wb_pages\":{},\"rom_fw_wb_retries\":{},\"rom_fw_dma_bytes\":{},\
             \"rom_fw_removed\":{},\"dma_roundtrip_bytes\":64,\"irq_mode\":{},\
             \"iommu_dma_domain\":{},\"gpu_parity\":false}}\n",
            checks,
            rust_backing_checks,
            lifetime.gpu_cleanup_retries,
            lifetime.gpu_register_checks,
            lifetime.gpu_operation_checks,
            irq.dma_poll_reads,
            host_os_checks,
            irq.host_irq_checks,
            thread_state_checks,
            lifetime.nano_timer_checks,
            lifetime.os_event_checks,
            lifetime.device_software_checks,
            lifetime.gpu_registry_checks,
            lifetime.native_memory_checks,
            lifetime.gpu_registry_cleanup_retries,
            rom_cpu_checks,
            fault_word_checks,
            fw.checks,
            fw.uc_pages,
            fw.cached_pages,
            fw.wb_pages,
            fw.wb_retries,
            fw.dma_bytes,
            fw.removed,
            irq.mode,
            translated,
        );
    }
    0
}
