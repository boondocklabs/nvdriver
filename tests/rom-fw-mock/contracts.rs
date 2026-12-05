// SPDX-License-Identifier: MIT

use crate::{acpi_adapter::nv_rs_rom_acpi_read, *};
use core::ptr;

unsafe extern "C" {
    fn fixture_rom_copy_image(offset: u32, len: u32, output: *mut u8);
    fn fixture_dma_ref_count(pci: *mut c_void) -> u32;
}

pub(super) fn acpi() {
    unsafe {
        let pci = fixture_pci_create();
        let refs = fixture_dma_ref_count(pci);
        let mut out = [0x6d_u8; 16];
        let mut status = 0;
        fixture_rom_valid_image();

        assert_eq!(
            nv_rs_rom_acpi_read(pci, 0, 16, out.as_mut_ptr().cast(), ptr::null_mut()),
            -22
        );
        assert_eq!(
            nv_rs_rom_acpi_read(pci, 0, 16, ptr::null_mut(), &mut status),
            0
        );
        assert_eq!(status, 0x3d);
        // The length guard runs before writing to the destination.
        let mut oversized = [0u8; 4097];
        assert_eq!(
            nv_rs_rom_acpi_read(pci, 0, 4097, oversized.as_mut_ptr().cast(), &mut status),
            0
        );
        assert_eq!(status, 0x1f);

        for (mode, expected, calls) in [
            (0, 0x1f, 0),
            (6, 0x56, 0),
            (2, 0xffff, 1),
            (3, 0xffff, 1),
            (4, 0xffff, 1),
            (7, 0xffff, 1),
        ] {
            fixture_acpi_mode(mode);
            assert_eq!(
                nv_rs_rom_acpi_read(pci, 0, 16, out.as_mut_ptr().cast(), &mut status),
                0
            );
            assert_eq!(status, expected);
            assert_eq!(fixture_acpi_calls(), calls);
            assert_eq!(fixture_acpi_live(), 0);
            assert_eq!(out, [0x6d; 16]);
        }
        let mut expected = [0; 16];
        fixture_rom_copy_image(0, 16, expected.as_mut_ptr());
        fixture_acpi_mode(1);
        assert_eq!(
            nv_rs_rom_acpi_read(pci, 0, 16, out.as_mut_ptr().cast(), &mut status),
            0
        );
        assert_eq!(status, 0);
        assert_eq!(out, expected);
        assert_eq!(fixture_acpi_live(), 0);

        out.fill(0x6d);
        fixture_acpi_mode(5);
        assert_eq!(
            nv_rs_rom_acpi_read(pci, 0, 16, out.as_mut_ptr().cast(), &mut status),
            -19
        );
        assert_eq!(out, [0x6d; 16]);
        assert_eq!(fixture_acpi_live(), 0);
        assert_eq!(fixture_dma_ref_count(pci), refs);
        assert_eq!(fixture_pci_close(pci), 0);
        fixture_acpi_mode(0);
    }
}
