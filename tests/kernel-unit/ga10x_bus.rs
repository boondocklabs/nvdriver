// SPDX-License-Identifier: MIT
//! Ordered BAR transactions for the serial host tests. A window reset
//! clears the log but leaves VRAM intact until the fixture is switched off.

use core::{cell::RefCell, ffi::c_void, mem::MaybeUninit};
use std::{vec, vec::Vec};

type Access = (u8, u64, u32);
#[derive(Default)]
struct Bus {
    enabled: bool,
    log: Vec<Access>,
    store: Option<Vec<u8>>,
    fail_read: Option<(u64, i32)>,
    fail_bar1: i32,
    zeroes_left: Option<u32>,
}
std::thread_local! {
    static BUS: RefCell<Bus> = RefCell::new(Bus::default());
}

pub(crate) fn accesses() -> Vec<Access> {
    BUS.with_borrow(|b| b.log.clone())
}

pub(crate) fn touched(offset: u64) -> bool {
    BUS.with_borrow(|b| {
        b.log
            .iter()
            .any(|&(k, o, _)| matches!(k, b'r' | b'w') && o == offset)
    })
}

pub(crate) fn bar1_store(on: bool) {
    BUS.with_borrow_mut(|b| {
        assert!(b.enabled);
        b.store = on.then(|| vec![0; 1 << 20]);
    });
}

pub(crate) fn fail_read(offset: u64, rc: i32) {
    BUS.with_borrow_mut(|b| b.fail_read = Some((offset, rc)));
}

pub(crate) fn fail_bar1(rc: i32) {
    BUS.with_borrow_mut(|b| b.fail_bar1 = rc);
}

pub(crate) fn zero_fails_after(n: u32) {
    BUS.with_borrow_mut(|b| b.zeroes_left = (n != u32::MAX).then_some(n));
}

pub(super) fn zero(pci: *mut c_void, offset: u64, len: u64) -> bool {
    BUS.with_borrow_mut(|b| {
        b.check(pci);
        if let Some(left) = &mut b.zeroes_left {
            if *left == 0 {
                return false;
            }
            *left -= 1;
        }
        b.log.push((b'C', offset, len as u32));
        true
    })
}

pub(crate) fn before_read(offset: u64) -> Result<(), i32> {
    BUS.with_borrow_mut(|b| {
        if let Some((_, status)) = b.fail_read.filter(|&(o, _)| o == offset) {
            b.fail_read = None;
            return Err(status);
        }
        Ok(())
    })
}

pub(crate) fn register(kind: u8, offset: u64, value: u32) {
    BUS.with_borrow_mut(|b| {
        if b.enabled {
            b.log.push((kind, offset, value));
        }
    });
}

pub(crate) fn reset(on: bool) {
    unsafe extern "C" {
        fn fixture_gsp_regs(on: bool);
    }
    // SAFETY: the serial host suite owns the anonymous register bank while it is enabled.
    unsafe { fixture_gsp_regs(on) }
    BUS.with_borrow_mut(|b| {
        b.enabled = on;
        b.log.clear();
        if !on {
            *b = Bus::default();
        }
    });
}

impl Bus {
    fn check(&self, pci: *mut c_void) {
        assert!(
            self.enabled && pci.is_null(),
            "unexpected BAR1 fixture access"
        );
    }
    fn put(&mut self, off: u64, data: &[u8]) {
        if let Some(store) = &mut self.store {
            store[off as usize..][..data.len()].copy_from_slice(data);
        }
    }
    fn word(&self, off: u64) -> u64 {
        self.store.as_ref().map_or(0, |v| {
            u64::from_le_bytes(v[off as usize..][..8].try_into().unwrap())
        })
    }
}

pub(super) unsafe fn wc_read(pci: *mut c_void, offset: u64) -> Result<u64, i32> {
    BUS.with_borrow_mut(|b| {
        if b.fail_bar1 != 0 {
            return Err(b.fail_bar1);
        }
        b.check(pci);
        let v = b.word(offset);
        b.log.push((b'R', offset, v as u32));
        Ok(v)
    })
}

pub(super) fn read_block(offset: u64, out: &mut [MaybeUninit<u64>]) {
    BUS.with_borrow_mut(|b| {
        if b.store.is_none() {
            for (i, word) in out.iter_mut().enumerate() {
                word.write(0x5000_0000_0000_0000 | (offset / 8 + i as u64));
            }
            return;
        }
        b.log.push((b'B', offset, out.len() as u32));
        for (i, word) in out.iter_mut().enumerate() {
            word.write(b.word(offset + 8 * i as u64));
        }
    });
}

pub(super) unsafe fn wc_write(pci: *mut c_void, offset: u64, value: u64) -> Result<(), i32> {
    BUS.with_borrow_mut(|b| {
        b.check(pci);
        b.put(offset, &value.to_le_bytes());
        b.log.push((b'Q', offset, value as u32));
        Ok(())
    })
}

pub(super) unsafe fn wc_words(pci: *mut c_void, offset: u64, words: &[u32]) -> Result<(), i32> {
    BUS.with_borrow_mut(|b| {
        b.check(pci);
        for (i, &word) in words.iter().enumerate() {
            let at = offset + 4 * i as u64;
            b.put(at, &word.to_le_bytes());
            b.log.push((b'W', at, word));
        }
        Ok(())
    })
}

pub(super) unsafe fn wc_fill(
    pci: *mut c_void,
    offset: u64,
    value: u32,
    count: u32,
) -> Result<(), i32> {
    BUS.with_borrow_mut(|b| {
        b.check(pci);
        b.log.push((b'F', offset, count));
        for i in 0..u64::from(count) {
            b.put(offset + i * 4, &value.to_le_bytes());
        }
        Ok(())
    })
}

pub(super) unsafe fn wc_vram(
    pci: *mut c_void,
    offset: u64,
    start: u64,
    step: u64,
    flags: u64,
    count: u32,
) -> Result<(), i32> {
    BUS.with_borrow_mut(|b| {
        b.check(pci);
        b.log.push((b'P', offset, count));
        for i in 0..u64::from(count) {
            let pte = (start.wrapping_add(i.wrapping_mul(step)) >> 4) | flags;
            b.put(offset + i * 8, &pte.to_le_bytes());
        }
        Ok(())
    })
}
