# SPDX-License-Identifier: MIT
import unittest
from native_fixture import KERNEL, run_rust_case


class BarWrites(unittest.TestCase):
    def test_aligned_full_width_writes_and_one_flush(self):
        src = (KERNEL / "nvidia/pci_bar_native.rs").read_text()
        start = src.index("pub(crate) enum PteBatch")
        writes = src[start:src.index("#[unsafe(no_mangle)]", start)]
        run_rust_case("""
use std::ffi::c_void;
use std::sync::atomic::{AtomicU32,Ordering};
static FLUSH: AtomicU32 = AtomicU32::new(0);
fn nv_rs_pci_context_wc_flush() { FLUSH.fetch_add(1, Ordering::Relaxed); }
type Status<T=()> = Result<T,i32>;
const EINVAL:i32 = -22;
fn wc_address(raw:*mut c_void, off:u64, width:u64, count:u32) -> Status<*mut c_void> {
    assert_eq!(width,8);
    if off%8!=0 || off>32 || u64::from(count)*8>32-off { return Err(EINVAL); }
    Ok(unsafe {raw.byte_add(off as usize)})
}
mod bindings {
    pub unsafe fn writeq_relaxed(v:u64, addr:*mut std::ffi::c_void) {
        unsafe {addr.cast::<u64>().write_volatile(v)};
    }
}
""" + writes + """
fn main() {
    let mut words = [7u64;4];
    let raw = words.as_mut_ptr().cast();
    let input = [0x12345678_9abcdef0, u64::MAX];
    unsafe {
        store_ptes(raw, 0, PteBatch::Values(&[])).unwrap();
        store_ptes(raw, 32, PteBatch::Zero(0)).unwrap();
        assert!(store_ptes(raw, 4, PteBatch::Values(&input)).is_err());
        assert!(store_ptes(raw, 24, PteBatch::Values(&input)).is_err());
        assert!(store_ptes(raw, 0, PteBatch::Zero(u32::MAX)).is_err());
        assert_eq!(words, [7;4]);
        assert_eq!(FLUSH.load(Ordering::Relaxed),0);
        store_ptes(raw, 8, PteBatch::Values(&input)).unwrap();
        assert_eq!(words, [7,input[0],input[1],7]);
        assert_eq!(FLUSH.load(Ordering::Relaxed),1);
        store_ptes(raw, 8, PteBatch::Zero(3)).unwrap();
        assert_eq!(words, [7,0,0,0]);
        assert_eq!(FLUSH.load(Ordering::Relaxed),2);
        wc_write(raw, 24, input[1]).unwrap();
        assert_eq!(words, [7,0,0,input[1]]);
        assert_eq!(FLUSH.load(Ordering::Relaxed),3);
    }
}
""", "pci_bar1_wc_write64_batch")
