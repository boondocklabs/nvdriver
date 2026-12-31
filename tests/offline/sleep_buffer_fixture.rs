// SPDX-License-Identifier: MIT
//! Run the native sleep-buffer owner with Linux allocation and DMA operations mocked.
#![allow(non_camel_case_types, non_upper_case_globals)]

extern crate self as kernel;
use std::{cell::RefCell, ffi::c_void, ptr};

#[path = "../../kernel-open/nvidia/sleep_buffer_native.rs"]
mod sleep_buffer_native;
use sleep_buffer_native::{abandon_pci, after_gsp_stop, SleepBuffer};

#[derive(Default)]
struct State {
    attempts: Vec<u32>,
    calls: usize,
    fail_at: usize,
    refuse_get: bool,
    unmapped: Vec<u64>,
    sync_log: Vec<(u64, usize, bool)>,
    max_alloc: u32,
    max_map: usize,
    allocs: usize,
    fail_after: Option<usize>,
    removed: bool,
    missing: bool,
    maps: usize,
    mapped: std::collections::HashMap<u64, (*mut u64, usize)>,
    pci: usize,
    retained: Vec<*mut sleep_buffer_native::Backing>,
    cpu_syncs: usize,
    gpu_syncs: usize,
}
thread_local! {static STATE: RefCell<State> = RefCell::new(State::default());}
fn state<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with_borrow_mut(f)
}

// Fail exactly one allocation, reservation or DMA map, including attempts
// where the real allocator can retry with smaller compound pages.
fn fail() -> bool {
    state(|s| {
        s.calls += 1;
        s.fail_at == s.calls
    })
}

mod kernel_vec {
    pub struct AutoKernelVec<T>(pub Vector<T>);
    pub struct Vector<T>(Vec<T>);
    impl<T> AutoKernelVec<T> {
        pub fn new() -> Self {
            Self(Vector(Vec::new()))
        }
    }
    impl<T> Vector<T> {
        pub fn reserve(&mut self, count: usize) -> bool {
            !super::fail() && self.0.try_reserve(count).is_ok()
        }
        pub fn push(&mut self, item: T) -> Option<usize> {
            assert!(self.0.len() < self.0.capacity());
            self.0.push(item);
            Some(self.0.len() - 1)
        }
        pub fn len(&self) -> usize { self.0.len() }
        pub fn iter(&self) -> std::slice::Iter<'_, T> {
            self.0.iter()
        }
        // The DMA fault fixture omits the sparse image tests below.
        #[allow(dead_code)]
        pub fn as_mut_slice(&mut self) -> &mut [T] {
            self.0.as_mut_slice()
        }
        #[allow(dead_code)]
        pub unsafe fn reallocate_zeroed_with(
            &mut self,
            count: usize,
            fill: impl FnOnce(&[T], &mut [T]) -> Option<usize>,
        ) -> bool
        where
            T: Default,
        {
            let mut next = Vec::new();
            next.resize_with(count, T::default);
            let Some(len) = fill(&self.0, &mut next) else { return false };
            next.truncate(len);
            self.0 = next;
            true
        }
        pub fn as_slice(&self) -> &[T] {
            self.0.as_slice()
        }
    }
}

mod alloc {
    pub mod flags {
        pub const GFP_KERNEL: u32 = 1;
    }
    pub struct KBox<T>(Box<T>);
    impl<T> KBox<T> {
        pub fn new(value: T, _: u32) -> Result<Self, ()> {
            if super::fail() {
                return Err(());
            }
            Ok(Self(Box::new(value)))
        }
        pub fn into_raw(value: Self) -> *mut T {
            Box::into_raw(value.0)
        }
        pub unsafe fn from_raw(raw: *mut T) -> Self {
            // SAFETY: callers only reconstruct boxes removed from an owning list.
            Self(unsafe { Box::from_raw(raw) })
        }
    }
    impl<T> std::ops::Deref for KBox<T> {
        type Target = T;
        fn deref(&self) -> &T {
            &self.0
        }
    }
    impl<T> std::ops::DerefMut for KBox<T> {
        fn deref_mut(&mut self) -> &mut T {
            &mut self.0
        }
    }
}

mod pci_adapter_native {
    use super::*;
    pub unsafe fn nv_rs_pci_device(p: *mut c_void) -> *mut c_void {
        if state(|s| s.missing) {
            std::ptr::null_mut()
        } else {
            p
        }
    }
    pub unsafe fn nv_rs_pci_is_removed(_: *mut c_void) -> bool {
        state(|s| s.removed)
    }
    pub unsafe fn nv_rs_pci_get(_: *mut c_void) -> bool {
        if state(|s| s.refuse_get) {
            return false;
        }
        state(|s| s.pci += 1);
        true
    }
    pub unsafe fn nv_rs_pci_put(_: *mut c_void) {
        state(|s| s.pci -= 1);
    }
}
mod retained_native {
    use super::*;
    pub struct Link;
    impl Link {
        pub fn new() -> Self {
            Self
        }
    }
    pub enum Owner {
        Sleep(*mut sleep_buffer_native::Backing),
    }
    pub unsafe fn retain(_: *mut Link, _: *mut bindings::device, Owner::Sleep(raw): Owner) {
        state(|s| s.retained.push(raw));
    }
    pub fn reset() {
        for raw in state(|s| std::mem::take(&mut s.retained)) {
            // SAFETY: simulated FLR ended all DMA on these previously retained owners.
            drop(unsafe { alloc::KBox::from_raw(raw) });
        }
    }
}

mod uvm_page_native {
    pub mod page_layout {
        pub fn direct_address(p: *mut super::super::bindings::page) -> *mut std::ffi::c_void {
            p.cast()
        }
    }
}
mod bindings {
    use super::*;
    pub struct device;
    pub type page = u64;
    pub type dma_addr_t = u64;
    #[derive(Clone, Copy)]
    pub enum dma_data_direction {
        DMA_BIDIRECTIONAL,
    }
    pub const PAGE_SHIFT: u32 = 12;
    pub const PAGE_SIZE: usize = 1 << PAGE_SHIFT;
    pub const GFP_KERNEL: u32 = 1;
    pub const __GFP_NOWARN: u32 = 2;
    pub const __GFP_ZERO: u32 = 32;
    pub const ___GFP_NORETRY_BIT: u32 = 2;
    pub const ___GFP_COMP_BIT: u32 = 3;
    pub const ___GFP_RETRY_MAYFAIL_BIT: u32 = 4;
    pub const EINVAL: i32 = 22;
    pub const ENODEV: i32 = 19;
    pub const ENOMEM: i32 = 12;
    pub unsafe fn __cond_resched() {}
    pub unsafe fn alloc_pages_noprof(flags: u32, order: u32) -> *mut page {
        assert_eq!(flags, 3 | __GFP_ZERO | if order == 0 { 16 } else { 12 });
        let unavailable = state(|s| {
            s.attempts.push(order);
            order > s.max_alloc || s.fail_after == Some(s.allocs)
        });
        if unavailable || fail() {
            return ptr::null_mut();
        }
        state(|s| s.allocs += 1);
        Box::into_raw(vec![0u64; (PAGE_SIZE << order) / 8].into_boxed_slice()).cast()
    }
    pub unsafe fn __free_pages(p: *mut page, order: u32) {
        state(|s| s.allocs -= 1);
        let words = ptr::slice_from_raw_parts_mut(p, (PAGE_SIZE << order) / 8);
        // SAFETY: the production owner pairs each allocation with its original order.
        drop(unsafe { Box::from_raw(words) });
    }
    pub unsafe fn dma_map_page_attrs(
        _: *mut device,
        p: *mut page,
        _: usize,
        size: usize,
        _: dma_data_direction,
        _: u32,
    ) -> u64 {
        if fail() {
            return u64::MAX;
        }
        state(|s| {
            if size > s.max_map {
                return u64::MAX;
            }
            s.maps += 1;
            let dma = p.addr() as u64;
            assert!(s.mapped.insert(dma, (p, size)).is_none());
            dma
        })
    }
    pub unsafe fn dma_unmap_page_attrs(
        _: *mut device,
        dma: u64,
        size: usize,
        _: dma_data_direction,
        _: u32,
    ) {
        state(|s| {
            assert_eq!(s.mapped.remove(&dma).unwrap().1, size);
            s.unmapped.push(dma);
            s.maps -= 1;
        });
    }
    pub unsafe fn __dma_sync_single_for_device(
        _: *mut device,
        dma: u64,
        size: usize,
        _: dma_data_direction,
    ) {
        state(|s| {
            s.gpu_syncs += 1;
            s.sync_log.push((dma, size, false));
        });
    }
    pub unsafe fn __dma_sync_single_for_cpu(
        _: *mut device,
        dma: u64,
        size: usize,
        _: dma_data_direction,
    ) {
        state(|s| {
            s.cpu_syncs += 1;
            s.sync_log.push((dma, size, true));
        });
    }
}

fn new(bytes: u64) -> Result<SleepBuffer, i32> {
    // SAFETY: the mock lease is opaque and all operations use this thread.
    unsafe { SleepBuffer::new(ptr::dangling_mut::<u64>().cast(), bytes) }
}
fn counts(n: usize, p: usize) {
    state(|s| assert_eq!((s.allocs, s.maps, s.mapped.len(), s.pci), (n, n, n, p)));
}
fn main() {
    state(|s| s.missing = true);
    assert!(matches!(new(4096), Err(-19)));
    counts(0, 0);
    state(|s| {
        s.missing = false;
        s.removed = true;
    });
    assert!(matches!(new(4096), Err(-19)));
    counts(0, 0);
    state(|s| s.removed = false);
    assert!(matches!(new(0), Err(-22)));
    assert!(matches!(new(u64::MAX), Err(-22)));
    assert!(matches!(new(4096), Err(-12)));
    counts(0, 0);

    state(|s| {
        s.attempts.clear();
        s.max_alloc = 8;
        s.max_map = 1 << 19;
    });
    let bytes = (2 << 20) + 4096;
    let mut b = new(bytes).unwrap();
    counts(5, 1);
    state(|s| assert_eq!(s.attempts, [9, 8, 7, 7, 7, 7, 0]));
    assert_eq!(b.chunk(0).unwrap().1, 1 << 19);
    assert_eq!(b.chunk(4).unwrap().1, 4096);
    assert_eq!(b.chunk(5), None);
    b.fill(u64::MAX);
    b.sync(false);
    b.sync(true);
    state(|s| assert_eq!((s.cpu_syncs, s.gpu_syncs), (10, 5)));
    assert_eq!(b.mismatches(u64::MAX), 0);
    assert_eq!(b.mismatches(0), bytes / 8);
    b.page(1 << 19).unwrap()[0] ^= 1;
    b.page(2 << 20).unwrap()[1023] ^= 1;
    assert_eq!(b.mismatches(u64::MAX), 2);
    assert!(b.page(1).is_err());
    assert!(b.page(bytes).is_err());
    assert!(b.page(u64::MAX - 4095).is_err());
    b.abandon(3);
    new(4096).unwrap().abandon(4);
    new(4096).unwrap().abandon(3);
    counts(7, 3);
    after_gsp_stop(4);
    counts(6, 2);
    abandon_pci(3);
    counts(6, 0);
    after_gsp_stop(3);
    counts(6, 0);
    retained_native::reset();
    counts(0, 0);
    state(|s| s.fail_after = Some(1));
    assert!(matches!(new(bytes), Err(-12)));
    counts(0, 0);
    suspend_copy_tests();
}

// Run the real CE encoder and suspend sequence. Only the GPU operations are
// simulated: the mock CE interprets the submitted physical copy and semaphore.
#[allow(dead_code)]
#[path = "../../src/nvidia/src/gpu/gv100_ce_scrub.rs"]
mod ce;
#[path = "../../src/nvidia/kernel/ga10x_scrub/sleep_copy.rs"]
mod sleep_copy;
mod gpu {
    pub mod gv100_irq_service {
        // Only the channel-method mask is needed by the standalone CE encoder.
        pub const PFIFO_INTR_0_CHANNEL_INTR: u32 = 1 << 31;
    }
}
mod fifo {
    pub mod init {
        pub fn clear_pending_pbdma_interrupts<T>(
            _: &mut T,
            _: Option<u32>,
            _: impl Fn(&T, u32) -> u32,
            _: impl Fn(&mut T, u32, u32),
        ) -> Result<(), ()> {
            unreachable!()
        }
    }
}
const EINVAL: i32 = -22;
const ENOMEM: i32 = -12;
const EIO: i32 = -5;
const SCRUB_SEM_VA: u64 = 0x1200_4000;
const SCRUB_TIMEOUT_US: u64 = 2_000_000;
static mut SCRUB_PB_WORDS: [u32; ce::MAX_PUSH_DWORDS] = [0; ce::MAX_PUSH_DWORDS];

extern crate self as nv_rs_core;
mod rmapi {
    #[path = "../../src/nvidia/src/rmapi/backing_set.rs"]
    pub mod backing_set;
    #[path = "../../src/nvidia/src/rmapi/page_set.rs"]
    pub mod page_set;
    pub mod memory {
        #[derive(Clone, Copy, PartialEq)]
        pub struct Extent { pub base: u64, pub last: u64 }
    }
}
mod rmapi_node {
    use crate::rmapi::{backing_set::BackingSet, memory::Extent};
    use std::cell::Cell;
    thread_local! {
        pub static OUTGROWN: Cell<bool> = const { Cell::new(false) };
        pub static SPARSE: Cell<bool> = const { Cell::new(false) };
    }
    pub unsafe fn ga10x_used_video_backings() -> usize { 1 }
    pub unsafe fn ga10x_visit_used_video(
        _: u32, seen: &mut BackingSet<'_>, f: &mut impl FnMut(Extent) -> bool,
    ) -> bool {
        if OUTGROWN.get() {
            return false;
        }
        if SPARSE.get() {
            // Two nonadjacent runs, reported out of order with one alias.
            return f(Extent { base: 8192, last: 12287 })
                && f(Extent { base: 0, last: 4095 })
                && f(Extent { base: 8192, last: 12287 });
        }
        assert_eq!(seen.insert(0, 8192, 0), Some(true));
        f(Extent { base: 0, last: 8191 })
    }
}
mod pci {
    pub const ESTALE: i32 = -116;
}
mod gsp_quarantine {
    pub struct NodeLockGuard;
    impl NodeLockGuard {
        pub fn acquire() -> Self {
            Self
        }
    }
}
mod ga10x {
    use super::Ga10xGpu;
    use std::cell::Cell;
    thread_local! { static GPU: Cell<*mut Ga10xGpu> = const { Cell::new(core::ptr::null_mut()) }; }
    pub fn get(gpu: u32) -> Option<&'static mut Ga10xGpu> {
        // SAFETY: reserve() lends its exclusive borrow to one synchronous
        // lookup at a time. Reserve rechecks presence after allocation.
        let g = unsafe { GPU.with(Cell::get).as_mut() }?;
        (gpu == g.gpu_id).then_some(g)
    }
    pub fn zero_heap_after_sleep(g: &mut Ga10xGpu) { assert!(g.paused); }
    pub fn reserve(g: &mut Ga10xGpu, enable: bool) {
        GPU.set(g);
        if enable {
            super::sleep_copy::reserve(g.gpu_id);
        } else {
            super::sleep_copy::unreserve(g.gpu_id);
        }
        GPU.take();
    }
    use std::sync::atomic::AtomicU64;
    pub fn vid_pte_clears(_: u32) -> &'static AtomicU64 {
        static CLEARS: AtomicU64 = AtomicU64::new(0);
        &CLEARS
    }
}
mod ga10x_gsp {
    use super::*;
    pub const EBUSY: i32 = -16;
    pub struct HeapRequest;
    pub fn now_ns() -> u64 {
        0
    }
    pub fn note(_: *mut c_void, _: &[u8], _: u64, _: u64, _: u64, _: u64) {}
    pub use note as error;
}
mod ga10x_events {
    use super::*;
    pub fn sleep(g: &mut Ga10xGpu, stop: bool) -> Result<(), i32> {
        assert_ne!(g.masked, stop);
        g.masked = stop;
        Ok(())
    }
}

struct Memory {
    vram: Vec<u32>,
    client_base: u64,
    client_last: u64,
    int_floor: u64,
    int_top: u64,
    zero_fb: bool,
    bar1: bool,
}
impl Memory {
    fn any_lent(&self) -> bool {
        false
    }
    fn used_page_from(&self, from: u64) -> Option<u64> {
        [self.int_floor, self.int_top - 4096]
            .into_iter()
            .find(|&p| p >= from)
    }
    fn window_read_page(&self, page: u64, data: &mut [u32]) -> Result<(), i32> {
        data.copy_from_slice(&self.vram[page as usize / 4..][..1024]);
        Ok(())
    }
    fn window_write_page(&mut self, page: u64, data: &[u32]) -> Result<(), i32> {
        self.vram[page as usize / 4..][..1024].copy_from_slice(data);
        Ok(())
    }
    fn wr32_words(&mut self, page: u64, data: &[u32]) {
        if self.bar1 {
            self.window_write_page(page, data).unwrap();
        }
    }
    fn try_rd32(&self, off: u64) -> Result<u32, i32> {
        Ok(self.vram[off as usize / 4])
    }
    fn pt_window(&self) -> Option<()> {
        Some(())
    }
    fn fb_flush(&self) -> Result<(), i32> {
        Ok(())
    }
    fn tlb_invalidate(&self, _: u64) -> Result<(), i32> {
        Ok(())
    }
}

struct Scrub {
    last_submit: u32,
}
struct Ga10xGpu {
    pci: *mut c_void,
    gpu_id: u32,
    scrub: Scrub,
    mem: Memory,
    sleep_ready: bool,
    hibernate: bool,
    masked: bool,
    paused: bool,
    timeout: bool,
}
impl Ga10xGpu {
    fn new(gpu_id: u32) -> Self {
        Self {
            pci: ptr::dangling_mut::<u64>().cast(),
            gpu_id,
            scrub: Scrub { last_submit: 0 },
            mem: Memory {
                client_base: 0,
                client_last: 8191,
                int_floor: 8192,
                int_top: 0x404000,
                zero_fb: false,
                bar1: true,
                vram: vec![0xdeadbeef; 0x404000 / 4],
            },
            sleep_ready: true,
            hibernate: false,
            masked: false,
            paused: false,
            timeout: false,
        }
    }
    fn pause_user_channels(&mut self, pause: bool) -> Result<(), i32> {
        self.paused = pause;
        Ok(())
    }
    fn sleep_kind(&mut self, hibernate: bool) {
        self.hibernate = hibernate;
    }
    fn sleep_reserve_gsp(&mut self) -> Result<ga10x_gsp::HeapRequest, i32> {
        Ok(ga10x_gsp::HeapRequest)
    }
    fn sleep_release_gsp(&mut self) {}
    fn sleep_register_now(&self, _: &mut ga10x_gsp::HeapRequest) -> Result<(), i32> {
        assert!(self.paused);
        Ok(())
    }
    fn sleep_gsp(&mut self, stop: bool) -> Result<(), i32> {
        assert!(self.paused && self.masked);
        if stop {
            self.mem.vram.fill(0);
        }
        Ok(())
    }
    fn sleep_kernel_channels(&mut self, stop: bool) -> Result<(), i32> {
        if stop {
            assert!(self.masked);
            // Last context writeback occurs after the CE saved this page.
            self.mem.vram[self.mem.int_floor as usize / 4] = 0xfeedba11;
        }
        Ok(())
    }
    fn sleep_powered_on(&self) {}
    fn sleep_channel_pages(&self) -> [u64; 4] {
        [self.mem.int_floor, 0, 0, 0]
    }
}
fn is_active(_: &Ga10xGpu) -> bool {
    true
}
unsafe fn slot_scratch() -> &'static mut [u32] {
    // SAFETY: this fixture runs single-threaded and the caller has the sole mutable reference.
    unsafe { &mut *ptr::addr_of_mut!(SCRUB_PB_WORDS) }
}
fn drain_for(_: &mut Ga10xGpu, n: u32, limit: u32) -> Result<(), i32> {
    assert_eq!(limit, 480);
    assert_eq!(n, 1);
    Ok(())
}
fn wait_seq(g: &mut Ga10xGpu, seq: u32, timeout: u64) -> Result<(), i32> {
    assert_eq!((g.scrub.last_submit, timeout), (seq, SCRUB_TIMEOUT_US));
    if g.timeout {
        Err(-110)
    } else {
        Ok(())
    }
}
fn submit_push(g: &mut Ga10xGpu, words: usize, seq: u32) -> Result<(), i32> {
    // SAFETY: the single test thread owns the command buffer.
    let w = unsafe { &*ptr::addr_of!(SCRUB_PB_WORDS) };
    let addr = |i: usize| (u64::from(w[i]) << 32) | u64::from(w[i + 1]);
    assert_eq!(words, 18);
    assert_eq!((addr(13), w[15]), (SCRUB_SEM_VA, seq));
    let (vram, dma, save) = match (w[1], w[2]) {
        (0, 1) => (addr(4), addr(6), true),
        (1, 0) => (addr(6), addr(4), false),
        _ => panic!("unexpected physical memory modes"),
    };
    let bytes = w[9] as usize;
    let page = state(|s| {
        s.mapped.iter().find_map(|(&base, &(page, size))| {
            let offset = usize::try_from(dma.checked_sub(base)?).ok()?;
            if offset.checked_add(bytes)? > size {
                return None;
            }
            assert_eq!(offset % 8, 0);
            // SAFETY: the requested interval lies within this live mapping.
            Some(unsafe { page.add(offset / 8) })
        }).expect("submitted DMA must be mapped")
    });
    let video = &mut g.mem.vram[vram as usize / 4..][..bytes / 4];
    // SAFETY: this fixture owns every mapped page and copies only the
    // encoded, checked byte range while the CPU view is inaccessible.
    let system = unsafe { std::slice::from_raw_parts_mut(page.cast::<u32>(), bytes / 4) };
    if save {
        system.copy_from_slice(video)
    } else {
        video.copy_from_slice(system)
    }
    g.scrub.last_submit = seq;
    Ok(())
}

fn suspend_copy_tests() {
    use std::sync::atomic::Ordering::SeqCst;
    state(|s| {
        s.fail_after = None;
        s.max_alloc = 9;
        s.max_map = 2 << 20;
    });
    rmapi_node::SPARSE.set(true);
    let mut sparse = Ga10xGpu::new(3);
    sparse.mem.client_last = 16383;
    sparse.mem.int_floor = 16384;
    sparse.mem.vram[0] = 11;
    sparse.mem.vram[2048] = 22;
    ga10x::reserve(&mut sparse, true);
    sleep_copy::sleep(&mut sparse, false).unwrap();
    sleep_copy::wake(&mut sparse, true).unwrap();
    // Only the first and third pages were live, and the alias took no extra slot.
    assert_eq!([0, 1024, 2048, 3072].map(|i| sparse.mem.vram[i]), [11, 0, 22, 0]);
    counts(0, 0);
    rmapi_node::SPARSE.set(false);
    for bar1 in [true, false] {
        let mut g = Ga10xGpu::new(3);
        g.mem.bar1 = bar1;
        assert!(sleep_copy::selftest(&mut g, 0, 8192));
        let before = g.mem.vram[..2048].to_vec();
        assert_eq!(sleep_copy::sleep(&mut g, false), Err(ENOMEM));
        ga10x::reserve(&mut g, true);
        assert!(!sleep_copy::outgrown(3));
        rmapi_node::OUTGROWN.set(true);
        assert!(sleep_copy::outgrown(3));
        assert!(!sleep_copy::outgrown(4));
        rmapi_node::OUTGROWN.set(false);
        ga10x::reserve(&mut Ga10xGpu::new(4), true);
        assert_eq!(sleep_copy::sleep(&mut Ga10xGpu::new(4), false), Err(ENOMEM));
        sleep_copy::sleep(&mut g, bar1).unwrap();
        assert_eq!(g.hibernate, bar1);
        assert!(g.masked && g.paused);
        assert_eq!(sleep_copy::sleep(&mut Ga10xGpu::new(4), false), Err(EINVAL));
        assert_eq!(sleep_copy::wake(&mut Ga10xGpu::new(4), true), Err(EINVAL));
        sleep_copy::discard(4);
        assert_eq!(g.mem.vram[0], 0);
        sleep_copy::wake(&mut g, true).unwrap();
        assert!(!g.masked && !g.paused);
        assert_eq!(g.mem.vram[..2048], before);
        assert_eq!(g.mem.vram[2048], 0xfeedba11);
        assert_eq!(*g.mem.vram.last().unwrap(), 0xdeadbeef);
        counts(0, 0);
    }
    let mut g = Ga10xGpu::new(3);
    ga10x::reserve(&mut g, true);
    g.sleep_ready = false;
    assert_eq!(sleep_copy::sleep(&mut g, false), Err(-16));
    ga10x::reserve(&mut g, false);
    counts(0, 0);
    g.sleep_ready = true;
    let clears = ga10x::vid_pte_clears(3);
    clears.store(1, SeqCst);
    ga10x::reserve(&mut g, true);
    assert_eq!(sleep_copy::sleep(&mut g, false), Err(-16));
    assert!(!g.paused);
    counts(0, 0);
    clears.store(2, SeqCst);
    ga10x::reserve(&mut g, true);
    sleep_copy::sleep(&mut g, false).unwrap();
    clears.store(4, SeqCst);
    assert_eq!(sleep_copy::wake(&mut g, true), Err(pci::ESTALE));
    assert!(g.paused);
    counts(0, 0);

    let mut g = Ga10xGpu::new(3);
    g.timeout = true;
    ga10x::reserve(&mut g, true);
    assert_eq!(sleep_copy::sleep(&mut g, false), Err(-110));
    counts(4, 2);
    after_gsp_stop(3);
    counts(0, 0);
    g.timeout = false;
    ga10x::reserve(&mut g, true);
    sleep_copy::sleep(&mut g, false).unwrap();
    g.timeout = true;
    assert_eq!(sleep_copy::wake(&mut g, true), Err(-110));
    counts(1, 1);
    abandon_pci(3);
    counts(1, 0);
    retained_native::reset();
    counts(0, 0);

    let mut g = Ga10xGpu::new(3);
    ga10x::reserve(&mut g, true);
    sleep_copy::sleep(&mut g, false).unwrap();
    assert_eq!(sleep_copy::wake(&mut g, false), Err(EIO));
    counts(0, 0);
}
