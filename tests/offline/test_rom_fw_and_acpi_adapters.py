"""Exercise native firmware backing and ACPI with the existing Rust PCI simulator."""
import unittest

from native_fixture import KERNEL, run_rust_case


def run_adapter(case, *flags):
    # Use the same contracts and failure injection as test_rom_fw_bridge.sh.
    fixture = (KERNEL.parent / "tests/rom-fw-mock/fixture.rs").read_text()
    begin = fixture.index('unsafe extern "C" {\n    fn fixture_pci_create(')
    imports = fixture[begin:fixture.index("\n}", begin) + 2]
    source = r'''
#![allow(dead_code)]
use core::{ffi::c_void, ptr};
#[path = "ROOT/kernel-open/nvidia/dma_native.rs"]
mod dma;
#[path = "ROOT/kernel-open/nvidia/rom_native.rs"]
mod rom;
#[path = "ROOT/kernel-open/nvidia/rom_fw_native.rs"]
mod firmware_adapter;
#[path = "ROOT/kernel-open/nvidia/rom_acpi_native.rs"]
mod acpi_adapter;
#[path = "ROOT/tests/rom-fw-mock/backend.rs"]
mod backend;
#[path = "ROOT/tests/rom-fw-mock/contracts.rs"]
mod contracts;
#[path = "ROOT/tests/rom-fw-mock/fifo_hooks.rs"]
mod fifo_hooks;
''' + imports + r'''
fn check_firmware() {
    use firmware_adapter::*;
    unsafe {
        fixture_fw_reset();
        firmware_adapter::check_contract();
        let pci = fixture_pci_create();
        let mut ctx = ptr::null_mut();
        for (bits, alignment) in [(31, 4096), (65, 4096), (40, 2048), (40, 12288)] {
            assert_eq!(nv_rs_rom_fw_create(pci, bits, alignment, &mut ctx), -22);
            assert!(ctx.is_null());
        }
        fixture_fw_fail(6, 1);
        assert_eq!(nv_rs_rom_fw_create(pci, 40, 8192, &mut ctx), -12);
        assert!(ctx.is_null());
        assert_eq!(nv_rs_rom_fw_create(pci, 40, 8192, &mut ctx), 0);
        let spec = Spec { bytes: 4096, alignment: 0, address_space: 1, cpu_cache: 1,
                          physically_contiguous: 1, reserved: 0, flags: 0 };
        let mut token = 0;
        assert_eq!(nv_rs_rom_fw_desc_create(ctx, &spec, &mut token), 0);
        assert_eq!(nv_rs_rom_fw_allocate(ctx, token), 0);
        assert_eq!(fixture_fw_pages(), 2);
        if cfg!(CONFIG_X86) {
            fixture_fw_fail(4, 1);
            assert_eq!(nv_rs_rom_fw_free(ctx, token), -5);
            assert_eq!(nv_rs_rom_fw_destroy(ctx, token), -16);
            assert_eq!(fixture_fw_pages(), 2);
        } else {
            assert_eq!((fixture_fw_uc(), fixture_fw_wb()), (0, 0));
        }
        assert_eq!(nv_rs_rom_fw_free(ctx, token), 0);
        assert_eq!(nv_rs_rom_fw_destroy(ctx, token), 0);
        assert_eq!(nv_rs_rom_fw_close(ctx), 0);
        assert_eq!(fixture_pci_close(pci), 0);
        assert_eq!((fixture_fw_pages(), fixture_fw_heap()), (0, 0));
    }
}
fn check_no_acpi() {
    unsafe {
        let pci = fixture_pci_create();
        let mut buf = [17; 16];
        assert_eq!(acpi_adapter::read_chunk(pci, 0, &mut buf), Ok(0x56));
        assert_eq!(buf, [17; 16]);
        assert_eq!((fixture_acpi_calls(), fixture_acpi_live()), (0, 0));
        fixture_pci_remove(pci);
        assert_eq!(acpi_adapter::read_chunk(pci, 0, &mut buf), Err(-19));
        assert_eq!(fixture_pci_close(pci), 0);
    }
}
fn main() { CASE(); }
'''
    run_rust_case(source.replace("ROOT", str(KERNEL.parent)).replace("CASE", case),
                  "rom_adapters", cfg=("nv_rs_dma_host", "nv_rs_mock_read_override",
                                       "nv_rs_mock_write_override", "nv_rs_mock_cpu_override",
                                       "nv_rs_rom_host", "nv_rs_mock_rom_sources", "nv_rs_rom_fw_host",
                                       *flags))


class RomFwAndAcpiAdapterHostTests(unittest.TestCase):
    def test_rom_fw_adapter_x86_mode(self):
        run_adapter("check_firmware", "CONFIG_X86")

    def test_rom_fw_adapter_non_x86_mode(self):
        run_adapter("check_firmware")

    def test_rom_acpi_adapter_acpi_enabled(self):
        run_adapter("contracts::acpi", "CONFIG_ACPI")

    def test_rom_acpi_adapter_acpi_disabled(self):
        run_adapter("check_no_acpi")


if __name__ == "__main__":
    unittest.main()
