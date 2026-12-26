# SPDX-License-Identifier: MIT
"""Check single-transaction BAR1 reads and the low-first host fallback."""
import unittest

from native_fixture import KERNEL, function, run_rust_case


class PciBar1WcRead64Tests(unittest.TestCase):
    def test_production_bar1_wc_read64_kernel_and_fixture(self):
        src = (KERNEL / "nvidia/pci_bar_native.rs").read_text()
        program = r"""
#![allow(dead_code)]
use core::{cell::UnsafeCell, ffi::c_void, ptr};
use std::sync::Mutex;
const EINVAL:i32 = -22;
const ENODEV:i32 = -19;
const ERANGE:i32 = -34;
type Status<T=()> = Result<T, i32>;
#[derive(Clone, Copy)]
struct Mapping { base: *mut c_void, len: u64 }
struct Windows { wc: Mapping }
struct State { windows: Windows }
struct Lease { state: UnsafeCell<State>, gone: bool }
impl Lease { fn removed(&self) -> bool { self.gone } }
unsafe fn lease<'a>(raw: *mut c_void) -> Status<&'a Lease> {
    // SAFETY: the fixture passes null or a live lease.
    unsafe { raw.cast::<Lease>().as_ref() }.ok_or(EINVAL)
}
static READS: Mutex<Vec<(usize, u32)>> = Mutex::new(Vec::new());
mod bindings {
    use super::*;
    pub unsafe fn readq(address: *mut c_void) -> u64 {
        READS.lock().unwrap().push((address as usize,8));
        // SAFETY: wc_address validated the full aligned word.
        unsafe { address.cast::<u64>().read_volatile() }
    }
    pub unsafe fn readl(address: *mut c_void) -> u32 {
        READS.lock().unwrap().push((address as usize,4));
        // SAFETY: wc_address validated both aligned halves.
        unsafe { address.cast::<u32>().read_volatile() }
    }
}
"""
        program += "impl Mapping { " + function(src, "within", "    ") + " }\n"
        for name in ("wc_mapping", "wc_address"):
            program += "\n" + function(src, name)
        for name in ("read_wc_word", "wc_read"):
            program += "\nunsafe " + function(src, name)
        program += r"""
fn main() {
    let mut window: [u64; 8] = core::array::from_fn(|i|
        0x0123_4567_89ab_cdef ^ (0x1111_1111_1111_1111 * i as u64));
    let base = window.as_mut_ptr().cast();
    let wc = Mapping {base, len:64};
    let mut pci = Lease {
        state: UnsafeCell::new(State { windows: Windows {wc} }), gone:false,
    };
    let raw = (&raw mut pci).cast();
    // SAFETY: the lease and window stay alive throughout these calls.
    unsafe {
        assert_eq!(wc_read(ptr::null_mut(),0), Err(EINVAL));
        assert_eq!(wc_read(raw,4), Err(EINVAL));
        pci.gone = true;
        assert_eq!(wc_read(raw,0), Err(ENODEV));
        pci.gone = false;
        pci.state.get_mut().windows.wc.base = ptr::null_mut();
        assert_eq!(wc_read(raw,0), Err(ENODEV));
        pci.state.get_mut().windows.wc.base = base;
        assert_eq!(wc_read(raw,64), Err(ERANGE));
        assert_eq!(wc_read(raw,u64::MAX-7), Err(ERANGE));
        pci.state.get_mut().windows.wc.len = 4;
        assert_eq!(wc_read(raw,0), Err(ERANGE));
        pci.state.get_mut().windows.wc.len = 64;
        assert!(READS.lock().unwrap().is_empty());
        for index in [0,7] {
            assert_eq!(wc_read(raw,index*8), Ok(window[index as usize]));
            let addr = base as usize + index as usize * 8;
            let expected = if cfg!(all(CONFIG_64BIT, not(nv_rs_pci_host))) {
                vec![(addr,8)]
            } else {
                vec![(addr,4),(addr+4,4)]
            };
            assert_eq!(std::mem::take(&mut *READS.lock().unwrap()), expected);
        }
    }
}
"""
        for cfg in [(), ("CONFIG_64BIT",), ("CONFIG_64BIT", "nv_rs_pci_host")]:
            with self.subTest(cfg=cfg):
                run_rust_case(program, f"pci_bar1_wc_read64 {cfg}", cfg=cfg)


if __name__ == "__main__":
    unittest.main()
