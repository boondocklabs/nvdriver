// SPDX-License-Identifier: MIT
//! Compile the actual registration, DMA validation and release paths against one fake RM slot.
#![allow(non_camel_case_types, non_upper_case_globals, unsafe_op_in_unsafe_fn)]
use std::{cell::Cell, ffi::c_void, mem, ptr};

const NO_MEMORY: u32 = 0x51;
const INSUFFICIENT_RESOURCES: u32 = 0x1a;
const INVALID_ARGUMENT: u32 = 0x1f;
const NOT_SUPPORTED: u32 = 0x56;
const PAGE_SIZE: usize = 4096;
const BASE: u64 = 0x10000;

#[derive(Copy, Clone, PartialEq, Debug)]
enum Fault {
    None,
    Quota,
    Allocate,
    Insert,
    Alias,
    Map,
    DmaMask,
    Gone,
    Detached,
    NoMap,
    Sync,
    Gap,
    Bounce,
    NoNode,
    NoMemory,
    RmDeny,
}
use Fault::*;
thread_local! {
    static FAIL: Cell<Fault> = const { Cell::new(None) };
    static LOCK: Cell<u8> = const { Cell::new(0) };
    static CHARGE: Cell<u64> = const { Cell::new(0) };
    static SLOT: Cell<*mut Allocation> = const { Cell::new(ptr::null_mut()) };
    static MAPPED: Cell<bool> = const { Cell::new(false) };
}
#[derive(Default)]
struct Allocation {
    count: u64,
    user_pinned: bool,
    writable: bool,
    kms_pages: bool,
    atomic_pin_count: u64,
    token: u64,
    pages: [*mut b::page; 2],
    gtt: bool,
    external: *mut c_void,
    coherent_cpu: *mut c_void,
    coherent_dev: *mut c_void,
    coherent_bytes: usize,
    coherent_dma: u64,
    kernel_uc: bool,
}
struct AllocLock;
impl AllocLock {
    fn lock() -> Self {
        assert_eq!(LOCK.replace(1), 0);
        Self
    }
    fn find(&self, token: u64) -> Result<*mut Allocation, u32> {
        Ok(nv_rs_alloc_reg_find(token).cast())
    }
}
impl Drop for AllocLock {
    fn drop(&mut self) {
        assert_eq!(LOCK.replace(0), 1);
    }
}
struct NodeLock;
impl NodeLock {
    fn uninterruptible() -> Self {
        assert_eq!(LOCK.replace(2), 0);
        Self
    }
    fn state(&self) -> *mut c_void {
        if FAIL.get() == NoNode {
            ptr::null_mut()
        } else {
            ptr::dangling_mut()
        }
    }
}
impl Drop for NodeLock {
    fn drop(&mut self) {
        assert_eq!(LOCK.replace(0), 2);
    }
}
mod rmapi_node {
    use super::*;
    pub struct Node;
    pub struct Status(pub u32);
    impl Node {
        pub fn register_external_user_pages(
            &mut self,
            c: u32,
            d: u32,
            h: u32,
            g: u32,
            t: u64,
            l: u64,
        ) -> Status {
            assert_eq!(LOCK.get(), 2);
            assert_eq!((c, d, h, g, t), (1, 2, 3, 4, 5));
            let a = unsafe { &*SLOT.get() };
            assert!(a.user_pinned && a.kms_pages && a.writable && MAPPED.get());
            assert_eq!(a.atomic_pin_count, 1);
            assert_eq!(l, a.count * 4096);
            Status(match FAIL.get() {
                NoMemory => NO_MEMORY,
                RmDeny => INVALID_ARGUMENT,
                _ => 0,
            })
        }
    }
}
mod rmapi_pages {
    use super::*;
    pub struct Reservation;
    impl Reservation {
        pub fn pinned(n: u64) -> Result<Self, ()> {
            if FAIL.get() == Quota {
                return Err(());
            }
            assert_eq!(CHARGE.replace(n), 0);
            Ok(Self)
        }
        pub fn registered(self) {
            mem::forget(self);
        }
    }
    impl Drop for Reservation {
        fn drop(&mut self) {
            assert_ne!(CHARGE.replace(0), 0);
        }
    }
    pub fn release_gtt(_: u64) {
        unreachable!()
    }
}
struct PinAttempt {
    allocation: *mut Allocation,
}
impl PinAttempt {
    fn new(n: usize) -> Result<Self, ()> {
        if FAIL.get() == Allocate {
            return Err(());
        }
        assert!((1..=2).contains(&n));
        Ok(Self {
            allocation: Box::into_raw(Box::default()),
        })
    }
}
impl Drop for PinAttempt {
    fn drop(&mut self) {
        unsafe {
            drop(Box::from_raw(self.allocation));
        }
    }
}
fn nv_rs_alloc_reg_insert(
    a: *mut c_void,
    count: u64,
    charge: u64,
    extra: u64,
    pinned: bool,
    t: &mut u64,
) -> bool {
    assert_eq!(LOCK.get(), 1);
    assert_eq!((charge, extra, pinned), (count, 0, true));
    if FAIL.get() == Insert {
        return false;
    }
    assert!(SLOT.replace(a.cast()).is_null());
    *t = 5;
    true
}
fn nv_rs_alloc_reg_find(t: u64) -> *mut c_void {
    assert_eq!((LOCK.get(), t), (1, 5));
    assert!(!SLOT.get().is_null());
    SLOT.get().cast()
}
unsafe fn nv_rs_alloc_reg_mark_freed_and_put(t: u64, a: *mut *mut c_void, c: &mut u64) -> bool {
    *a = nv_rs_alloc_reg_find(t);
    SLOT.set(ptr::null_mut());
    *c = CHARGE.get();
    true
}
fn nv_rs_alloc_reg_release_charge(c: u64, pinned: bool) {
    assert_eq!((LOCK.get(), pinned), (1, true));
    assert_eq!(CHARGE.replace(0), c);
}
unsafe fn pages(a: *mut Allocation) -> *mut *mut b::page {
    (*a).pages.as_mut_ptr()
}
unsafe fn page_at(a: *mut Allocation, i: u64) -> *mut b::page {
    *pages(a).add(i as usize)
}
mod uvm_page_native {
    use super::*;
    pub unsafe fn get_page_reference(p: *mut b::page) {
        assert_eq!(LOCK.get(), 1);
        *p += 1;
    }
    pub unsafe fn put_page_reference(p: *mut b::page) {
        assert!(!MAPPED.get());
        *p -= 1;
    }
}
mod rmapi_system_view {
    use super::*;
    const PAGE_SIZE: u64 = 4096;
    pub static mut TOTAL_ATOMIC_PINS: u64 = 0;
    // ATOMIC
}
mod rmapi_host_dma {
    use super::*;
    pub fn bounced_alias(_: *mut Allocation, _: u64, _: u64) -> Result<bool, u32> {
        Ok(FAIL.get() == Alias)
    }
    enum Lookup {
        Page,
        Span,
        Batch,
    }
    unsafe fn map_pages(g: u32, t: u64, off: u64, n: u64, base: *mut u64, mode: Lookup) -> u32 {
        assert_eq!((g, t, off), (4, 5, 0));
        assert_eq!(n == 1, matches!(mode, Lookup::Page));
        assert_eq!((*SLOT.get()).atomic_pin_count, 1);
        if FAIL.get() == Map {
            return INSUFFICIENT_RESOURCES;
        }
        assert!(!MAPPED.replace(true));
        *base = if FAIL.get() == DmaMask {
            (1u64 << 32) - 4096
        } else {
            BASE
        };
        0
    }
    fn nv_rs_rmapi_gpu_dma_bits(_: u32) -> u32 {
        32
    }
    struct DeviceRef(*mut u8);
    fn nv_rs_rmapi_gpu_device_get(_: u32) -> *mut u8 {
        if FAIL.get() == Gone {
            ptr::null_mut()
        } else {
            ptr::dangling_mut()
        }
    }
    fn nv_rs_rmapi_gpu_device_live(_: u32, _: *mut u8) -> bool {
        FAIL.get() != Detached
    }
    struct Mapping {
        needs_sync: bool,
    }
    fn nv_rs_dma_reg_find(_: *mut c_void, _: u32, _: *mut c_void) -> *mut c_void {
        let m: &'static Mapping = match FAIL.get() {
            NoMap => return ptr::null_mut(),
            Sync => &Mapping { needs_sync: true },
            _ => &Mapping { needs_sync: false },
        };
        ptr::from_ref(m).cast_mut().cast()
    }
    fn encoded_at(_: *mut Mapping, i: u64) -> u64 {
        BASE + 1 + i * 4096 + if FAIL.get() == Gap && i == 1 { 4096 } else { 0 }
    }
    fn address_needs_sync(_: *mut u8, addr: u64, page: *mut b::page) -> bool {
        let offset = if FAIL.get() == Gap && addr != BASE {4096} else {0};
        assert_eq!(page, unsafe { page_at(SLOT.get(), (addr - BASE - offset) / 4096) });
        FAIL.get() == Bounce && addr == BASE + 4096
    }
    // DMA
}
mod b {
    use super::*;
    pub type page = i32;
    pub unsafe fn kvfree(a: *mut c_void) {
        drop(Box::from_raw(a.cast::<Allocation>()));
    }
    pub fn dma_free_attrs(_: *mut c_void, _: usize, _: *mut c_void, _: u64, _: u32) {
        unreachable!()
    }
    pub fn put_device(_: *mut c_void) {
        unreachable!()
    }
    pub fn __free_pages(_: *mut page, _: u32) {
        unreachable!()
    }
    pub fn unpin_user_pages_dirty_lock(_: *mut *mut page, _: usize, _: bool) {
        unreachable!()
    }
}
mod rmapi_external {
    pub fn destroy(_: *mut super::c_void) {
        unreachable!()
    }
}
mod pins {
    use super::*;
    fn nv_rs_rmapi_alloc_unmap_dma(_: *mut c_void) {
        assert_eq!(LOCK.get(), 0);
        MAPPED.set(false);
    }
    fn nv_rs_rmapi_alloc_unmap(_: *mut Allocation) {}
    fn put_sources(_: *mut Allocation) {}
    fn nv_rs_sysmem_may_release(_: *mut c_void, _: u64, _: bool) -> bool {
        unreachable!()
    }
    static nv_rs_rmapi_pool_retain: i32 = 0;
    fn nv_rs_sysmem_pool_push_page(_: *mut b::page) {
        unreachable!()
    }
    fn log_uncached_leak(_: u64) {
        unreachable!()
    }
    // RELEASE
    // REGISTER
}
fn main() {
    let register =
        |s: &[*mut b::page]| unsafe { pins::nv_rs_rmapi_register_kms_pages(1, 2, 3, 4, s) };
    assert_eq!(register(&[]), Err(-22));
    assert_eq!(register(&[ptr::null_mut()]), Err(-22));
    for (fault, status) in [
        (Quota, -12),
        (Allocate, -12),
        (Insert, -12),
        (Alias, -95),
        (Map, -12),
        (DmaMask, -95),
        (Gone, -95),
        (Detached, -22),
        (NoMap, -95),
        (Sync, -95),
        (Gap, -95),
        (Bounce, -95),
        (NoNode, -22),
        (NoMemory, -12),
        (RmDeny, -22),
        (None, 0),
        (None, 1),
    ] {
        FAIL.set(fault);
        let mut refs = [1, 1];
        let pages = [&raw mut refs[0], &raw mut refs[1]];
        let n = if status == 1 { 1 } else { 2 };
        let result = register(&pages[..n]);
        if fault == None {
            assert_eq!(result, Ok(BASE));
            assert_eq!(&refs[..n], &[2, 2][..n]);
            assert!(MAPPED.get());
            assert_eq!(CHARGE.get(), n as u64);
            pins::release_token(5);
        } else {
            assert_eq!(result, Err(status), "{fault:?}");
        }
        if matches!(fault, Gap | Bounce | Sync) {
            let exported = unsafe { pins::nv_rs_rmapi_register_offscreen_pages(1, 2, 3, 4, &pages) };
            if fault == Gap {
                assert_eq!(exported, Ok(()));
                assert_eq!(refs, [2, 2]);
                pins::release_token(5);
            } else {
                assert_eq!(exported, Err(-95));
            }
        }
        assert_eq!(refs, [1, 1], "{fault:?}");
        assert_eq!(unsafe { rmapi_system_view::TOTAL_ATOMIC_PINS }, 0);
        assert_eq!(
            (LOCK.get(), CHARGE.get(), SLOT.get(), MAPPED.get()),
            (0, 0, ptr::null_mut(), false)
        );
    }
}
