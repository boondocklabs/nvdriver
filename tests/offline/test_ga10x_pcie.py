# SPDX-License-Identifier: MIT
"""Run the native GSP PCI collectors on a synthetic domain and port chain."""
import unittest

from native_fixture import KERNEL, run_rust_case


class PcieTopology(unittest.TestCase):
    def test_link_flags_and_bridge_identity(self):
        src = (KERNEL / "nvidia/gsp_native.rs").read_text()
        info = src[src.index("/// Linux PCI facts"):src.index("#[cfg(CONFIG_X86)]", src.index("/// Linux PCI facts"))]
        path = src[src.index("#[derive(Default)]\nstruct PciePath"):src.index("/// Read the PCI facts")]
        run_rust_case("""
use std::ptr;
mod bindings {
    pub struct Bus { pub number: u8 }
    pub struct Dev {
        pub bus: *const Bus, pub devfn: u32, pub class: u32, pub domain: u32,
        pub subsystem_vendor: u16, pub subsystem_device: u16,
    }
    pub static mut DEVICES: *mut Dev = std::ptr::null_mut();
    pub static mut REFS: i32 = 0;
    pub unsafe fn pci_get_device(v: u32, d: u32, last: *mut Dev) -> *mut Dev {
        assert_eq!((v,d), (0x1022,0x790e));
        unsafe {
            let index = if last.is_null() { 0 } else {
                REFS -= 1;
                last.offset_from(DEVICES) as usize + 1
            };
            if index == 4 { return std::ptr::null_mut(); }
            REFS += 1;
            DEVICES.add(index)
        }
    }
}
mod pci_adapter_native {
    pub unsafe fn device_domain(dev: *mut super::bindings::Dev) -> u32 {
        unsafe { (*dev).domain }
    }
}
""" + info + path.replace("#[cfg(nv_rs_unified)]", "") + """
fn main() {
    let mut out = PciInfo::default();
    let mut path = PciePath::default();
    path.publish(&mut out);
    assert_eq!(out.upstream_address_valid, 0);
    path.port(true, Some(0x800), 0x800, 0x400);
    path.publish(&mut out);
    assert_eq!((out.behind_bridge, out.upstream_l1_supported, out.upstream_ltr_supported), (0,1,1));
    for bits in 0..4 {
        let mut path = PciePath::default();
        path.port(false, Some(bits << 10), 0x800, 0x400);
        path.publish(&mut out);
        assert_eq!((out.upstream_address_valid, out.behind_bridge, out.upstream_ltr_supported), (1,0,0));
        assert_eq!((out.upstream_l0s_unsupported, out.upstream_l1_unsupported), (0,0));
        path.port(true, None, 0x800, 0x400);
        path.publish(&mut out);
        assert_eq!((out.behind_bridge,out.upstream_ltr_supported), (1,1));
        assert_eq!(out.upstream_l1_supported, u8::from(bits & 2 != 0));
        assert_eq!(out.upstream_l1_unsupported, u8::from(bits & 2 == 0));
        assert_eq!(out.upstream_l0s_unsupported, u8::from(bits & 1 == 0));
    }
    for (caps,ctl) in [(0,0x400),(0x800,0),(u32::MAX,0x400),(0x800,u16::MAX)] {
        let mut path = PciePath::default();
        path.port(false, Some(u32::MAX), 0x800, 0x400);
        path.port(false, None, caps, ctl);
        path.port(true, None, 0x800, 0x400);
        path.publish(&mut out);
        assert_eq!((out.upstream_ltr_supported,out.upstream_l1_supported), (0,0));
    }
    let bus = bindings::Bus { number: 0 };
    let mut devices: [_; 4] = std::array::from_fn(|i| bindings::Dev {
        bus: &bus, devfn: 4-i as u32, class: if i==3 {0x030000} else {0x060100},
        domain: u32::from(i==2), subsystem_vendor: 0x1043, subsystem_device: i as u16,
    });
    unsafe { bindings::DEVICES = devices.as_mut_ptr() };
    assert_eq!(bridge_subsystem(0,0x1022,0x790e), Some((0x1043,1)));
    assert_eq!(bridge_subsystem(2,0x1022,0x790e), None);
    assert_eq!(unsafe { bindings::REFS },0);
}
""", "ga10x_pcie")
