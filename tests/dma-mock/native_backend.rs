// SPDX-License-Identifier: MIT

//! Host context synchronization and bindings for the coherent PCI simulator.

#[path = "coherent.rs"]
mod coherent;
#[path = "cpu_storage.rs"]
mod cpu_storage;
#[path = "pci.rs"]
mod pci;
#[path = "registers.rs"]
mod registers;

use core::{
    cell::RefCell,
    ffi::c_void,
    sync::atomic::{AtomicU32, Ordering},
};
use std::sync::{Mutex, MutexGuard};

pub(super) struct Lock(Mutex<()>);

struct Held {
    address: usize,
    _guard: MutexGuard<'static, ()>,
}

thread_local! {
    static HELD: RefCell<Option<Held>> = const { RefCell::new(None) };
}

impl Lock {
    pub(super) const fn new() -> Self {
        Self(Mutex::new(()))
    }

    pub(super) fn lock(&self) {
        assert!(HELD.with(|held| held.borrow().is_none()));
        // The DMA context stays pinned until unlock. Its owning API serializes
        // teardown against every lock acquisition.
        let live = unsafe { &*(&raw const self.0) };
        let guard = live.lock().unwrap();
        HELD.with(|held| {
            *held.borrow_mut() = Some(Held {
                address: (&raw const self.0).addr(),
                _guard: guard,
            });
        });
    }

    pub(super) fn unlock(&self) {
        let held = HELD.with(|held| held.borrow_mut().take()).unwrap();
        assert_eq!(held.address, (&raw const self.0).addr());
        drop(held);
    }
}

pub(super) mod bindings {
    use core::ffi::c_void;

    pub(in super::super) const EINVAL: u32 = 22;
    pub(in super::super) const ENODEV: u32 = 19;
    pub(in super::super) const ERANGE: u32 = 34;
    pub(in super::super) const ENOMEM: u32 = 12;
    pub(in super::super) const ENOSPC: u32 = 28;
    pub(in super::super) const EBUSY: u32 = 16;
    pub(in super::super) const PAGE_SIZE: usize = 4096;
    pub(in super::super) const GFP_KERNEL: u32 = 0;

    #[allow(non_camel_case_types)]
    pub(in super::super) type dma_addr_t = u64;

    #[allow(non_camel_case_types)]
    #[repr(C)]
    pub(in super::super) struct device {
        pub(in super::super) dma_mask: *mut u64,
        pub(in super::super) coherent_dma_mask: u64,
        pub(in super::super) refs: core::sync::atomic::AtomicU32,
    }

    pub(in super::super) unsafe fn get_device(dev: *mut device) -> *mut device {
        unsafe {
            (*dev)
                .refs
                .fetch_add(1, core::sync::atomic::Ordering::Relaxed)
        };
        dev
    }

    pub(in super::super) unsafe fn put_device(dev: *mut device) {
        if !dev.is_null() {
            assert!(
                unsafe {
                    (*dev)
                        .refs
                        .fetch_sub(1, core::sync::atomic::Ordering::Relaxed)
                } > 0
            );
        }
    }

    unsafe extern "C" {
        fn fixture_dma_alloc(dev: *mut device, bytes: usize, address: *mut u64) -> *mut c_void;
        fn fixture_dma_free(dev: *mut device, bytes: usize, cpu: *mut c_void, address: u64);
        #[link_name = "fixture_dma_wmb"]
        pub(in super::super) fn dma_wmb();
        #[link_name = "fixture_dma_rmb"]
        pub(in super::super) fn dma_rmb();
        #[link_name = "fixture_dma_mb"]
        pub(in super::super) fn mb();
    }

    pub(in super::super) unsafe fn dma_alloc_attrs(
        dev: *mut device,
        bytes: usize,
        address: *mut u64,
        flags: u32,
        attrs: usize,
    ) -> *mut c_void {
        assert_eq!((flags, attrs), (GFP_KERNEL, 0));
        unsafe { fixture_dma_alloc(dev, bytes, address) }
    }

    pub(in super::super) unsafe fn dma_free_attrs(
        dev: *mut device,
        bytes: usize,
        cpu: *mut c_void,
        address: u64,
        attrs: usize,
    ) {
        assert_eq!(attrs, 0);
        unsafe { fixture_dma_free(dev, bytes, cpu, address) };
    }
}

unsafe extern "C" {
    #[link_name = "fixture_dma_note_leak"]
    pub(super) fn note_leak(dev: *mut bindings::device, count: u32);
}

static CLOSE_FAILURES: AtomicU32 = AtomicU32::new(0);
static UNMAP_FAILURES: AtomicU32 = AtomicU32::new(0);
static MODULE_REFS: AtomicU32 = AtomicU32::new(0);
static MODULE_FAILURES: AtomicU32 = AtomicU32::new(0);

fn consume_failure(counter: &AtomicU32) -> bool {
    counter
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |remaining| {
            remaining.checked_sub(1)
        })
        .is_ok()
}

#[unsafe(no_mangle)]
extern "C" fn fixture_fail_unmaps(count: u32) {
    UNMAP_FAILURES.store(count, Ordering::Relaxed);
}

#[unsafe(no_mangle)]
extern "C" fn fixture_fail_context_closes(count: u32) {
    CLOSE_FAILURES.store(count, Ordering::Relaxed);
}

#[unsafe(no_mangle)]
unsafe extern "C" fn nv_rs_dma_context_close(context: *mut c_void) -> i32 {
    CLOSES.fetch_add(1, Ordering::Relaxed);
    if consume_failure(&CLOSE_FAILURES) {
        return -16;
    }
    unsafe { super::nv_rs_dma_context_close(context) }
}

#[unsafe(no_mangle)]
extern "C" fn fixture_fail_module_gets(count: u32) {
    MODULE_FAILURES.store(count, Ordering::Relaxed);
}

#[unsafe(no_mangle)]
extern "C" fn fixture_module_pins() -> u32 {
    MODULE_REFS.load(Ordering::Relaxed)
}

#[unsafe(no_mangle)]
extern "C" fn nv_rs_gpu_module_get() -> bool {
    if consume_failure(&MODULE_FAILURES) {
        return false;
    }
    MODULE_REFS.fetch_add(1, Ordering::Relaxed);
    true
}

#[unsafe(no_mangle)]
extern "C" fn nv_rs_gpu_module_put() {
    assert!(MODULE_REFS
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |refs| refs
            .checked_sub(1))
        .is_ok());
}

#[unsafe(no_mangle)]
extern "C" fn nv_rs_is_runtime_kthread() -> bool {
    false
}

static CLOSES: AtomicU32 = AtomicU32::new(0);
static UNMAPS: AtomicU32 = AtomicU32::new(0);
static RELEASES: AtomicU32 = AtomicU32::new(0);
static SYNC_CPUS: AtomicU32 = AtomicU32::new(0);
pub(super) fn unmap_fails() -> bool {
    UNMAPS.fetch_add(1, Ordering::Relaxed);
    consume_failure(&UNMAP_FAILURES)
}
pub(super) fn sync_cpu() {
    SYNC_CPUS.fetch_add(1, Ordering::Relaxed);
}
pub(super) fn release() {
    RELEASES.fetch_add(1, Ordering::Relaxed);
}
#[unsafe(no_mangle)]
extern "C" fn fixture_dma_counts_reset() {
    for counter in [&CLOSES, &UNMAPS, &RELEASES, &SYNC_CPUS] {
        counter.store(0, Ordering::Relaxed);
    }
}
#[unsafe(no_mangle)]
extern "C" fn fixture_dma_sync_cpu_count() -> u32 {
    SYNC_CPUS.load(Ordering::Relaxed)
}
#[unsafe(no_mangle)]
extern "C" fn fixture_dma_unmap_count() -> u32 {
    UNMAPS.load(Ordering::Relaxed)
}
#[unsafe(no_mangle)]
extern "C" fn fixture_dma_release_count() -> u32 {
    RELEASES.load(Ordering::Relaxed)
}
#[unsafe(no_mangle)]
extern "C" fn fixture_dma_close_count() -> u32 {
    CLOSES.load(Ordering::Relaxed)
}
#[unsafe(no_mangle)]
extern "C" fn nv_rs_gpu_module_init_committed() -> bool {
    true
}
