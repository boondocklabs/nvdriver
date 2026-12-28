# SPDX-License-Identifier: MIT
"""Run the native GA10x Linux adapter against mock firmware and PCI services."""
import unittest

from native_fixture import KERNEL, function, run_rust_case


class Ga10xAdapterHostTests(unittest.TestCase):
    def test_firmware_and_sysinfo(self):
        source = (KERNEL / "nvidia/gsp_native.rs").read_text()
        body = function(source, "nv_rs_firmware_installed")
        body += "\nunsafe " + function(source, "nv_rs_ga10x_fill_acpi_sysinfo")
        run_rust_case(r"""
#![allow(non_camel_case_types)]
use std::{ffi::{c_char,c_void,CStr}, ptr, sync::atomic::{AtomicU32,Ordering}};
static RELEASED: AtomicU32 = AtomicU32::new(0);
static mut PRIMARY: i32 = -1;
unsafe fn nv_rs_pci_gsp_is_primary(_: *mut c_void)->bool {true}
unsafe fn device(pci:*mut c_void)->*mut c_void {pci}
mod bindings {
    use super::*;
    pub struct firmware;
    pub unsafe fn request_firmware_direct(out:*mut *const firmware, name:*const c_char, dev:*mut ())->i32 {
        assert!(dev.is_null());
        // SAFETY: the parameter is borrowed from the caller's CStr.
        match unsafe {CStr::from_ptr(name)}.to_bytes() {
            b"nvidia/gsp.bin" => {
                // SAFETY: this is the adapter's output slot.
                unsafe {out.write(ptr::dangling())};
                0
            }
            b"missing" => -2,
            _ => panic!("firmware name changed"),
        }
    }
    pub unsafe fn release_firmware(f:*const firmware) {
        assert!(!f.is_null()); RELEASED.fetch_add(1,Ordering::Relaxed);
    }
}
""" + body + """
fn main() {
    // Compressed variants are resolved by the Linux loader, using the original name.
    assert!(!nv_rs_firmware_installed(c""));
    assert!(!nv_rs_firmware_installed(c"missing"));
    assert!(nv_rs_firmware_installed(c"nvidia/gsp.bin"));
    assert_eq!(RELEASED.load(Ordering::Relaxed),1);
    let mut buf = [0xa5; 0x3a8];
    let dev = ptr::dangling_mut::<u64>().cast();
    // SAFETY: this fixture is single-threaded, with a live output buffer.
    unsafe {
        nv_rs_ga10x_fill_acpi_sysinfo(dev, buf.as_mut_ptr(), 0x3a7);
        nv_rs_ga10x_fill_acpi_sysinfo(ptr::null_mut(), buf.as_mut_ptr(), 0x3a8);
        assert_eq!(buf, [0xa5; 0x3a8]);
        for (mode,primary) in [(-1,1),(0,0),(1,1)] {
            PRIMARY = mode;
            nv_rs_ga10x_fill_acpi_sysinfo(dev, buf.as_mut_ptr(), 0x3a8);
            assert_eq!(buf[0x380],primary);
            assert_eq!(buf[0x381],0xa5);
        }
    }
}
""", "ga10x_firmware_sysinfo")

    def test_pci_access_and_link_status(self):
        source = (KERNEL / "nvidia/gsp_native.rs").read_text()
        body = function(source, "pci_errno") + function(source, "read_link_registers")
        for name in ("nv_rs_ga10x_cfg_read32", "nv_rs_ga10x_cfg_write32", "current_irq"):
            body += "\nunsafe " + function(source, name)
        run_rust_case(r"""
#![allow(non_camel_case_types)]
use std::{ffi::c_void, ptr};
mod bindings {
    pub const PCIBIOS_SUCCESSFUL:u32 = 0;
    pub const PCIBIOS_FUNC_NOT_SUPPORTED:u32 = 1;
    pub const PCIBIOS_BAD_VENDOR_ID:u32 = 2;
    pub const PCIBIOS_DEVICE_NOT_FOUND:u32 = 3;
    pub const PCIBIOS_BAD_REGISTER_NUMBER:u32 = 4;
    pub const PCIBIOS_SET_FAILED:u32 = 5;
    pub const PCIBIOS_BUFFER_TOO_SMALL:u32 = 6;
    pub const ENOENT:u32=2; pub const ENOTTY:u32=25; pub const ENODEV:u32=19;
    pub const EFAULT:u32=14; pub const EIO:u32=5; pub const ENOSPC:u32=28; pub const ERANGE:u32=34;
    pub const PCI_EXP_LNKCAP:i32=12; pub const PCI_EXP_LNKCTL:i32=16; pub const PCI_EXP_LNKSTA:i32=18;
    pub struct pci_dev {pub irq:u32,pub removed:bool,pub data:u32,pub err:i32}
    pub unsafe fn pci_read_config_dword(dev:*mut pci_dev,offset:i32,val:*mut u32)->i32 {
        assert_eq!(offset,0x40);
        // SAFETY: the test holds the device and adapter validated the output.
        unsafe {val.write((*dev).data); (*dev).err}
    }
    pub unsafe fn pci_write_config_dword(dev:*mut pci_dev,offset:i32,val:u32)->i32 {
        assert_eq!(offset,0x40);
        // SAFETY: the test holds the exclusive device.
        unsafe {(*dev).data=val;(*dev).err}
    }
    pub unsafe fn pcie_capability_read_dword(_: *mut pci_dev,off:i32,out:&mut u32) {
        assert_eq!(off,PCI_EXP_LNKCAP); *out=0x55;
    }
    pub unsafe fn pcie_capability_read_word(dev:*mut pci_dev,off:i32,out:&mut u16)->i32 {
        *out=off as u16;
        // SAFETY: the test holds the device.
        unsafe {(*dev).err}
    }
}
unsafe fn pdev(dev:*mut c_void)->*mut bindings::pci_dev {dev.cast()}
unsafe fn nv_rs_pci_is_removed(dev:*mut c_void)->bool {
    // SAFETY: only called with the test device.
    unsafe {(*pdev(dev)).removed}
}
""" + body + """
fn main() {
    for (code, err) in [(0,0),(-7,-7),(1,-2),(2,-25),(3,-19),(4,-14),(5,-5),(6,-28),(7,-34)] {
        assert_eq!(pci_errno(code),err);
    }
    let mut d = bindings::pci_dev {irq:9,data:0,removed:false,err:0};
    let dev = &raw mut d;
    let mut out=0;
    // SAFETY: these pointers refer to the live test device and output.
    unsafe {
        assert_eq!(current_irq(dev.cast()),Some(9));
        assert_eq!(read_link_registers(dev),(0x55,0x120010));
        assert_eq!(nv_rs_ga10x_cfg_write32(dev.cast(),0x40,7),0);
        assert_eq!(nv_rs_ga10x_cfg_read32(dev.cast(),0x40,&mut out),0);
        assert_eq!(out,7);
        assert_eq!(nv_rs_ga10x_cfg_read32(dev.cast(),0x40,ptr::null_mut()),-19);
        (*dev).err=4;
        assert_eq!(read_link_registers(dev),(0x55,0));
        assert_eq!(nv_rs_ga10x_cfg_write32(dev.cast(),0x40,1),-14);
        (*dev).removed=true;
        assert_eq!(current_irq(dev.cast()),None);
        assert_eq!(nv_rs_ga10x_cfg_read32(dev.cast(),0x40,&mut out),-19);
        assert_eq!(nv_rs_ga10x_cfg_write32(dev.cast(),0x40,0),-19);
        assert_eq!(out,7);
    }
}
""", "ga10x_pci")
