// SPDX-License-Identifier: MIT

//! PCI configuration and runtime PM checks for the QEMU EDU probe.

use core::{
    ffi::c_void,
    sync::atomic::{AtomicI32, Ordering},
};
use kernel::bindings as b;

use super::{
    nv_rs_pci_device, nv_rs_pci_function_present, nv_rs_pci_pm_resume_enter,
    nv_rs_pci_pm_resume_leave, nv_rs_pci_power_get, nv_rs_pci_power_put, nv_rs_pci_read_config32,
};

unsafe extern "C" {
    fn nv_rs_pci_bar0_info(
        pci: *mut c_void,
        mapped: *mut u64,
        phys: *mut u64,
        len: *mut u64,
    ) -> i32;
    fn vm_edu_irq_allowed() -> u32;
}

#[no_mangle]
unsafe extern "C" fn vm_edu_pci_domain(pdev: *mut b::pci_dev) -> u32 {
    // The EDU fixture runs in x86-64 guests. On these systems the domain
    // number is stored in the host bridge data when PCI domains are enabled.
    #[cfg(CONFIG_PCI_DOMAINS)]
    unsafe {
        (*(*(*pdev).bus).sysdata.cast::<b::pci_sysdata>()).domain as u32
    }
    #[cfg(not(CONFIG_PCI_DOMAINS))]
    {
        let _ = pdev;
        0
    }
}

#[no_mangle]
unsafe extern "C" fn vm_pci_power_usage(pci: *mut c_void) -> i32 {
    #[cfg(CONFIG_PM)]
    unsafe {
        let dev = nv_rs_pci_device(pci).cast::<b::device>();
        AtomicI32::from_ptr(&raw mut (*dev).power.usage_count.counter).load(Ordering::Relaxed)
    }
    #[cfg(not(CONFIG_PM))]
    {
        let _ = pci;
        0
    }
}

#[no_mangle]
unsafe extern "C" fn vm_verify_open_irq(pci: *mut c_void, mode: u32) -> i32 {
    // SAFETY: PCI still owns the embedded device throughout the open check.
    unsafe {
        let device = nv_rs_pci_device(pci).cast::<b::device>();
        let dev = device
            .byte_sub(core::mem::offset_of!(b::pci_dev, dev))
            .cast::<b::pci_dev>();
        let matches = mode == vm_edu_irq_allowed()
            && b::irq_has_action((*dev).irq)
            && ((*dev).msi_enabled() != 0) == (mode == 2);
        if matches {
            0
        } else {
            -(b::EIO as i32)
        }
    }
}

#[no_mangle]
unsafe extern "C" fn vm_edu_pci_metadata_matches(pdev: *mut b::pci_dev, pci: *mut c_void) -> bool {
    let (mut mapped, mut physical, mut bytes) = (0, 0, 0);
    let mut value = 0;
    let mut present = false;
    // The fixture compares adapter results to config space identity, live PCI
    // resources and the kernel's runtime PM usage counter.
    unsafe {
        let bar = &(*pdev).resource[0];
        let domain = vm_edu_pci_domain(pdev);
        let bus = u32::from((*(*pdev).bus).number);
        let devfn = (*pdev).devfn;
        let (slot, function) = (devfn >> 3, devfn & 7);
        let id = (u32::from((*pdev).device) << 16) | u32::from((*pdev).vendor);
        if nv_rs_pci_bar0_info(pci, &mut mapped, &mut physical, &mut bytes) != 0
            || mapped == 0
            || physical != bar.start
            || bytes != bar.end - bar.start + 1
            || nv_rs_pci_read_config32(pci, domain, bus, slot, function, 0, &mut value) != 0
            || value != id
            || nv_rs_pci_function_present(pci, domain, bus, slot, function, &mut present) != 0
            || !present
            || nv_rs_pci_function_present(pci, domain, bus, 32, function, &mut present)
                != -(b::EINVAL as i32)
            || present
            || nv_rs_pci_read_config32(pci, domain, bus, slot, function, 0x1000, &mut value)
                != -(b::ERANGE as i32)
            || value != 0
        {
            return false;
        }

        let usage = vm_pci_power_usage(pci);
        nv_rs_pci_pm_resume_enter(pci);
        let ret = nv_rs_pci_power_get(pci);
        let elevated = vm_pci_power_usage(pci);
        if ret == 0 {
            nv_rs_pci_power_put(pci);
        }
        nv_rs_pci_pm_resume_leave(pci);
        ret == 0
            && elevated == usage + i32::from(cfg!(CONFIG_PM))
            && vm_pci_power_usage(pci) == usage
    }
}

#[no_mangle]
unsafe extern "C" fn vm_edu_expected_rom_status(pdev: *mut b::pci_dev) -> u32 {
    #[cfg(CONFIG_ACPI)]
    unsafe {
        let fwnode = (*pdev).dev.fwnode;
        if b::is_acpi_device_node(fwnode) {
            let companion = fwnode
                .byte_sub(core::mem::offset_of!(b::acpi_device, fwnode))
                .cast::<b::acpi_device>();
            if !(*companion).handle.is_null() {
                return 0xffff;
            }
        }
        0x1f
    }
    #[cfg(not(CONFIG_ACPI))]
    {
        let _ = pdev;
        0x56
    }
}
