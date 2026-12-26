# SPDX-License-Identifier: MIT
"""Check the native BAR1 block reader with Linux and host MMIO doubles."""
import unittest

from native_fixture import KERNEL, function, run_rust_case


class PciBar1WcReadBlockTests(unittest.TestCase):
    def test_checked_window_and_one_copy(self):
        src = (KERNEL / "nvidia/pci_bar_native.rs").read_text()
        program = r"""
#![allow(dead_code)]
use core::{cell::UnsafeCell, ffi::c_void, mem::MaybeUninit, ptr};
use std::sync::atomic::{AtomicUsize, Ordering};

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
    unsafe { raw.cast::<Lease>().as_ref() }.ok_or(EINVAL)
}
static COPIES: AtomicUsize = AtomicUsize::new(0);
static READS: AtomicUsize = AtomicUsize::new(0);
mod bindings {
    use super::*;
    pub unsafe fn memcpy_fromio(to:*mut c_void, from:*const c_void, len:usize) {
        assert_eq!(len, 64);
        COPIES.fetch_add(1, Ordering::Relaxed);
        unsafe { ptr::copy_nonoverlapping(from.cast::<u8>(), to.cast::<u8>(), len) }
    }
    pub unsafe fn readl(addr:*mut c_void) -> u32 {
        READS.fetch_add(1, Ordering::Relaxed);
        unsafe { addr.cast::<u32>().read_volatile() }
    }
}
"""
        program += "impl Mapping { " + function(src, "within", "    ") + " }\n"
        program += function(src, "wc_mapping")
        for name in ("read_wc_word", "read_ptes"):
            program += "\nunsafe " + function(src, name)
        program += r"""
fn main() {
    let mut window: [u64; 64] = core::array::from_fn(|i|
        0x1111000000000000 * (i as u64 & 15) + 0x0000000100000001 * i as u64);
    let base = window.as_mut_ptr().cast();
    let wc = Mapping { base, len: 512 };
    let mut pci = Lease {
        state: UnsafeCell::new(State { windows: Windows { wc } }), gone:false,
    };
    let mut out = [MaybeUninit::new(0xa5a5_a5a5_a5a5_a5a5); 9];
    unsafe {
        assert_eq!(read_ptes(ptr::null_mut(),0,&mut out),Err(EINVAL));
        assert_eq!(read_ptes(&mut pci,4,&mut out),Err(EINVAL));
        pci.gone = true;
        assert_eq!(read_ptes(&mut pci,0,&mut out),Err(ENODEV));
        pci.gone = false;
        pci.state.get_mut().windows.wc.base = ptr::null_mut();
        assert_eq!(read_ptes(&mut pci,0,&mut out),Err(ENODEV));
        pci.state.get_mut().windows.wc.base = base;
        assert_eq!(read_ptes(&mut pci,0,&mut []),Ok(()));
        assert_eq!(read_ptes(&mut pci,520,&mut out),Err(ERANGE));
        assert_eq!(read_ptes(&mut pci,448,&mut out),Err(ERANGE));
        assert_eq!(read_ptes(&mut pci,u64::MAX-7,&mut out),Err(ERANGE));
        assert_eq!((COPIES.load(Ordering::Relaxed),READS.load(Ordering::Relaxed)),(0,0));
        read_ptes(&mut pci,448,&mut out[..8]).unwrap();
        for i in 0..8 {
            assert_eq!(out[i].assume_init(), window[56+i]);
        }
        assert_eq!(out[8].assume_init(), 0xa5a5_a5a5_a5a5_a5a5);
        assert_eq!((COPIES.load(Ordering::Relaxed),READS.load(Ordering::Relaxed)),
                   if cfg!(nv_rs_pci_host) { (0,16) } else { (1,0) });
    }
}
"""
        for cfg in [(), ("nv_rs_pci_host",)]:
            with self.subTest(cfg=cfg):
                run_rust_case(program, f"pci_bar1_wc_read_block {cfg}", cfg=cfg)
