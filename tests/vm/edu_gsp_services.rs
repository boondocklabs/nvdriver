// SPDX-License-Identifier: MIT

//! Check GSP service metadata on the EDU guest without using a NVIDIA GPU.

use core::ffi::c_void;
use kernel::{bindings as b, task::Task};

use super::{
    nv_rs_ga10x_cfg_read32, nv_rs_ga10x_fill_acpi_sysinfo, read_pci_info, PciInfo,
    nv_rs_ga10x_route_trace, nv_rs_os_cpu_clock, nv_rs_pci_gsp_is_primary,
};

unsafe extern "C" {
    fn vm_edu_pci_domain(pdev: *mut b::pci_dev) -> u32;
}

// Check the address limit against the Linux paging level. The production
// adapter uses the effective processor capability instead of pgdir_shift.
fn task_size() -> u64 {
    unsafe {
        let task = Task::current_raw();
        if (*task).thread_info.flags & (1 << b::TIF_ADDR32) != 0 {
            return if (*task).personality & b::ADDR_LIMIT_3GB == 0 {
                0xffffe000
            } else {
                0xc0000000
            };
        }
        // Kernels with dynamic paging depth expose pgdir_shift even after
        // CONFIG_X86_5LEVEL disappeared. Its runtime value tracks LA57 use.
        #[cfg(CONFIG_PGTABLE_LEVELS = "5")]
        let bits = core::ptr::read_volatile(&raw const b::pgdir_shift) + 8;
        #[cfg(not(CONFIG_PGTABLE_LEVELS = "5"))]
        let bits = 47;

        (1u64 << bits) - b::PAGE_SIZE as u64
    }
}

macro_rules! check {
    ($checks:ident, $condition:expr) => {
        assert!($condition, "NV_RS_VM_FAIL {}", stringify!($condition));
        $checks += 1;
    };
}

#[no_mangle]
unsafe extern "C" fn vm_edu_gsp_services_check(pci: *mut c_void, pdev: *mut b::pci_dev) -> u32 {
    let mut count = 0;
    let mut info = PciInfo::default();
    let mut id = 0;
    let mut image = [0xa5_u8; 0x3a8];
    // SAFETY: The probe retains both PCI pointers. The config and ACPI APIs
    // write to the local storage using their ABI lengths.
    unsafe {
        check!(count, nv_rs_ga10x_route_trace());
        check!(count, read_pci_info(pci, &mut info).is_ok());
        let devfn = (u32::from((*(*pdev).bus).number) << 8) | (*pdev).devfn;
        let bar = &(*pdev).resource[0];
        check!(
            count,
            info.vendor == (*pdev).vendor && info.device == (*pdev).device && info.dev_id == devfn
        );
        check!(
            count,
            info.bar[0] == bar.start && info.bar_len[0] == bar.end - bar.start + 1
        );
        check!(
            count,
            info.domain == vm_edu_pci_domain(pdev)
                && info.max_user_va == task_size()
                && info.page_size as usize == b::PAGE_SIZE
        );
        check!(
            count,
            nv_rs_ga10x_cfg_read32(pci, b::PCI_VENDOR_ID, &mut id) == 0
                && id == (u32::from((*pdev).device) << 16) | u32::from((*pdev).vendor)
        );
        check!(
            count,
            nv_rs_os_cpu_clock(1) > 0 && nv_rs_os_cpu_clock(3) > 0 && nv_rs_os_cpu_clock(4) == 0
        );
        check!(count, nv_rs_os_cpu_clock(2) > 0);
        nv_rs_ga10x_fill_acpi_sysinfo(pci, image.as_mut_ptr(), image.len() as u32 - 1);
        check!(count, image.iter().all(|&byte| byte == 0xa5));
        image.fill(0);
        nv_rs_ga10x_fill_acpi_sysinfo(pci, image.as_mut_ptr(), image.len() as u32);
        check!(
            count,
            image[0x380] == u8::from(nv_rs_pci_gsp_is_primary(pci))
        );
    }
    count
}
