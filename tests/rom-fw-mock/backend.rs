// SPDX-License-Identifier: MIT

//! Host bindings for the native ROM backing and ACPI adapters.

use core::{
    alloc::Layout,
    cell::RefCell,
    ffi::{c_void, CStr},
    mem::ManuallyDrop,
    ops::{Deref, DerefMut},
    ptr,
};
use std::{alloc, collections::BTreeMap};

pub(super) const GFP_KERNEL: u32 = bindings::GFP_KERNEL;

pub(super) struct KBox<T>(Box<T>);

impl<T> KBox<T> {
    pub(super) fn new(value: T, _: u32) -> Result<Self, ()> {
        if with(|s| s.failures.take(6)) {
            return Err(());
        }
        with(|s| s.heap += 1);
        Ok(Self(Box::new(value)))
    }

    pub(super) fn into_raw(this: Self) -> *mut T {
        let this = ManuallyDrop::new(this);
        Box::into_raw(unsafe { ptr::read(&this.0) })
    }

    pub(super) unsafe fn from_raw(raw: *mut T) -> Self {
        Self(unsafe { Box::from_raw(raw) })
    }
}

impl<T> Deref for KBox<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}

impl<T> DerefMut for KBox<T> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.0
    }
}

impl<T> Drop for KBox<T> {
    fn drop(&mut self) {
        with(|s| s.heap -= 1);
    }
}

#[derive(Default)]
struct Failures([u32; 8]);

impl Failures {
    fn take(&mut self, stage: usize) -> bool {
        let count = &mut self.0[stage];
        if *count == 0 {
            return false;
        }
        *count -= 1;
        true
    }
}

const PAGE: usize = bindings::PAGE_SIZE;

struct Pages {
    cpu: *mut u8,
    layout: Layout,
    phys: u64,
    refs: usize,
    dma: Option<u64>,
    cpu_owned: bool,
    entries: Vec<bindings::pte_t>,
}

impl Pages {
    fn set_uncached(&mut self, uncached: bool) {
        let mode = if uncached { bindings::UC_BITS } else { 0 };
        for pte in &mut self.entries {
            pte.pte = 1 | mode;
        }
    }
}

#[derive(Default)]
struct State {
    failures: Failures,
    pages: BTreeMap<usize, Pages>,
    heap: u32,
    allocations: u32,
    uc: u32,
    wb: u32,
    audits: u32,
    sync_cpu: u32,
    sync_device: u32,
    acpi_mode: u32,
    acpi_calls: u32,
    acpi_live: u32,
}

impl State {
    fn by_dma(&mut self, dma: u64, bytes: usize) -> &mut Pages {
        let pages = self
            .pages
            .values_mut()
            .find(|p| p.dma == Some(dma))
            .unwrap();
        assert_eq!(bytes, pages.layout.size());
        pages
    }
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
}

fn with<T>(f: impl FnOnce(&mut State) -> T) -> T {
    STATE.with_borrow_mut(f)
}

#[unsafe(no_mangle)]
extern "C" fn fixture_fw_reset() {
    with(|s| {
        assert!(s.pages.is_empty() && s.heap == 0);
        s.failures = Failures::default();
        s.allocations = 0;
        s.uc = 0;
        s.wb = 0;
        s.audits = 0;
        s.sync_cpu = 0;
        s.sync_device = 0;
    });
}

#[unsafe(no_mangle)]
extern "C" fn fixture_fw_fail(stage: u32, count: u32) {
    assert!((1..=7).contains(&stage));
    with(|s| s.failures.0[stage as usize] = count);
}

macro_rules! stat {
    ($name:ident, $value:expr) => {
        #[unsafe(no_mangle)]
        extern "C" fn $name() -> u32 {
            with($value)
        }
    };
}

stat!(fixture_fw_pages, |s| s
    .pages
    .values()
    .map(|p| p.entries.len() as u32)
    .sum());
stat!(fixture_fw_heap, |s| s.heap);
stat!(fixture_fw_uc, |s| s.uc);
stat!(fixture_fw_wb, |s| s.wb);
stat!(fixture_fw_audits, |s| s.audits);
stat!(fixture_fw_sync_cpu, |s| s.sync_cpu);
stat!(fixture_fw_sync_device, |s| s.sync_device);
stat!(fixture_acpi_calls, |s| s.acpi_calls);
stat!(fixture_acpi_live, |s| s.acpi_live);

#[unsafe(no_mangle)]
unsafe extern "C" fn fixture_fw_compare(source: *const u8, bytes: u32) -> u32 {
    with(|s| {
        let Some(p) = s.pages.values().next() else {
            return 0;
        };
        assert!(p.dma.is_some() && !p.cpu_owned);
        let len = bytes as usize;
        assert!(len <= p.layout.size());
        u32::from(unsafe {
            core::slice::from_raw_parts(source, len) == core::slice::from_raw_parts(p.cpu, len)
        })
    })
}

#[unsafe(no_mangle)]
extern "C" fn set_memory_uc(address: core::ffi::c_ulong, pages: i32) -> i32 {
    with(|s| {
        s.uc += 1;
        let fail = s.failures.take(2);
        let p = s.pages.get_mut(&(address as usize)).unwrap();
        assert_eq!(p.entries.len(), pages as usize);
        p.set_uncached(true);
        if fail {
            p.entries.last_mut().unwrap().pte = 1;
            return -5;
        }
        0
    })
}

#[unsafe(no_mangle)]
extern "C" fn set_memory_wb(address: core::ffi::c_ulong, pages: i32) -> i32 {
    with(|s| {
        s.wb += 1;
        if s.failures.take(4) {
            return -5;
        }
        let p = s.pages.get_mut(&(address as usize)).unwrap();
        assert_eq!(p.entries.len(), pages as usize);
        p.set_uncached(false);
        0
    })
}

#[unsafe(no_mangle)]
extern "C" fn nv_rs_uvm_cpu_to_phys(cpu: *mut c_void) -> u64 {
    with(|s| {
        let (&base, p) = s.pages.range(..=cpu.addr()).next_back().unwrap();
        let offset = cpu.addr() - base;
        assert!(offset < p.layout.size());
        p.phys + offset as u64
    })
}

#[unsafe(no_mangle)]
extern "C" fn nv_rs_uvm_dma_page_get(cpu: *mut c_void) -> *mut c_void {
    with(|s| s.pages.get_mut(&cpu.addr()).unwrap().refs += 1);
    cpu
}

#[unsafe(no_mangle)]
extern "C" fn nv_rs_uvm_dma_page_put(page: *mut c_void) {
    with(|s| s.pages.get_mut(&page.addr()).unwrap().refs -= 1);
}

pub(super) fn sync_dma(dma: u64, bytes: usize, for_cpu: bool) {
    with(|s| {
        let p = s.by_dma(dma, bytes);
        assert_ne!(p.cpu_owned, for_cpu);
        p.cpu_owned = for_cpu;
        if for_cpu {
            s.sync_cpu += 1;
        } else {
            s.sync_device += 1;
        }
    });
}

#[unsafe(no_mangle)]
extern "C" fn fixture_acpi_mode(mode: u32) {
    with(|s| {
        assert_eq!(s.acpi_live, 0);
        s.acpi_mode = mode;
        s.acpi_calls = 0;
    });
    super::fifo_hooks::acpi_can_sleep(mode != 6);
}

pub(super) fn acpi_handle() -> *mut c_void {
    with(|s| {
        if s.acpi_mode == 0 {
            ptr::null_mut()
        } else {
            ptr::dangling_mut()
        }
    })
}

unsafe extern "C" {
    fn fixture_rom_copy_image(offset: u32, len: u32, output: *mut u8);
    fn fixture_dma_remove_current_pci();
}

#[allow(non_camel_case_types, non_upper_case_globals)]
pub(super) mod bindings {
    use super::*;

    pub const PAGE_SIZE: usize = 4096;
    pub const MAX_PAGE_ORDER: u32 = 10;
    pub const GFP_KERNEL: u32 = 2;
    pub const __GFP_ZERO: u32 = 1;
    pub const EIO: u32 = 5;
    pub const ENOMEM: u32 = 12;
    pub const EBUSY: u32 = 16;
    pub const ENODEV: u32 = 19;
    pub const EINVAL: u32 = 22;
    pub const ENOSPC: u32 = 28;
    pub const ERANGE: u32 = 34;
    pub const EOPNOTSUPP: u32 = 95;

    pub type dma_addr_t = u64;
    pub type pteval_t = u64;
    pub const _PAGE_BIT_PRESENT: u32 = 0;
    pub const _PAGE_BIT_PWT: u32 = 3;
    pub const _PAGE_BIT_PCD: u32 = 4;
    pub const _PAGE_BIT_PAT: u32 = 7;
    pub const _PAGE_BIT_PAT_LARGE: u32 = 12;
    pub const UC_BITS: u64 = 1 << _PAGE_BIT_PCD;
    pub const page_cache_mode__PAGE_CACHE_MODE_WB: u32 = 0;
    pub const page_cache_mode__PAGE_CACHE_MODE_UC_MINUS: u32 = 2;
    pub const pg_level_PG_LEVEL_4K: u32 = 1;

    #[derive(Clone, Copy)]
    pub struct pte_t {
        pub pte: pteval_t,
    }

    #[derive(Debug, Eq, PartialEq)]
    pub enum dma_data_direction {
        DMA_TO_DEVICE,
    }

    // Match the shared PCI fixture's device prefix.
    #[repr(C)]
    pub struct device {
        pub dma_mask: *mut u64,
        pub coherent_dma_mask: u64,
    }

    pub unsafe fn get_free_pages_noprof(flags: u32, order: u32) -> usize {
        assert_eq!(flags, GFP_KERNEL | __GFP_ZERO);
        with(|s| {
            s.allocations += 1;
            if s.failures.take(1) {
                return 0;
            }
            let bytes = PAGE << order;
            let layout = Layout::from_size_align(bytes, PAGE).unwrap();
            let cpu = unsafe { alloc::alloc_zeroed(layout) };
            assert!(!cpu.is_null());
            let pages = Pages {
                cpu,
                layout,
                phys: (u64::from(s.allocations) + 1) << 20,
                refs: 0,
                dma: None,
                cpu_owned: false,
                entries: vec![pte_t { pte: 1 }; 1 << order],
            };
            assert!(s.pages.insert(cpu.addr(), pages).is_none());
            cpu.expose_provenance()
        })
    }

    pub unsafe fn free_pages(address: usize, order: u32) {
        with(|s| {
            let p = s.pages.remove(&address).unwrap();
            assert_eq!(p.layout.size(), PAGE << order);
            assert!(!p.cpu_owned && p.dma.is_none() && p.refs == 0);
            assert!(p.entries.iter().all(|v| v.pte == 1));
            unsafe { alloc::dealloc(p.cpu, p.layout) };
        });
    }

    pub unsafe fn cachemode2protval(mode: u32) -> u64 {
        match mode {
            page_cache_mode__PAGE_CACHE_MODE_WB => 0,
            page_cache_mode__PAGE_CACHE_MODE_UC_MINUS => UC_BITS,
            _ => unreachable!(),
        }
    }

    pub unsafe fn lookup_address(address: usize, level: *mut u32) -> *mut pte_t {
        with(|s| {
            s.audits += 1;
            if s.failures.take(5) {
                return ptr::null_mut();
            }
            let (&base, p) = s.pages.range_mut(..=address).next_back().unwrap();
            assert_eq!((address - base) % PAGE, 0);
            unsafe { level.write(pg_level_PG_LEVEL_4K) };
            &raw mut p.entries[(address - base) / PAGE]
        })
    }

    pub unsafe fn dma_map_page_attrs(
        dev: *mut device,
        page: *mut c_void,
        offset: usize,
        bytes: usize,
        direction: dma_data_direction,
        attrs: usize,
    ) -> u64 {
        assert!(!dev.is_null());
        assert_eq!(
            (offset, direction, attrs),
            (0, dma_data_direction::DMA_TO_DEVICE, 0)
        );
        with(|s| {
            if s.failures.take(3) {
                return u64::MAX;
            }
            let bad_address = s.failures.0[7] != 0;
            let p = s.pages.get_mut(&page.addr()).unwrap();
            assert_eq!((p.layout.size(), p.refs, p.dma), (bytes, 1, None));
            let dma = if bad_address { 1 << 40 } else { p.phys };
            p.dma = Some(dma);
            dma
        })
    }

    pub unsafe fn dma_unmap_page_attrs(
        dev: *mut device,
        dma: u64,
        bytes: usize,
        direction: dma_data_direction,
        attrs: usize,
    ) {
        assert!(!dev.is_null());
        assert_eq!((direction, attrs), (dma_data_direction::DMA_TO_DEVICE, 0));
        with(|s| {
            let p = s.by_dma(dma, bytes);
            assert!(!p.cpu_owned && p.refs == 0);
            p.dma = None;
        });
    }

    pub unsafe fn dma_wmb() {}

    pub type acpi_size = usize;
    pub const ACPI_TYPE_INTEGER: u32 = 1;
    pub const ACPI_TYPE_BUFFER: u32 = 3;

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct acpi_object__bindgen_ty_1 {
        pub type_: u32,
        pub value: u64,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct acpi_object_buffer {
        pub type_: u32,
        pub length: u32,
        pub pointer: *mut u8,
    }

    #[repr(C)]
    pub union acpi_object {
        pub type_: u32,
        pub integer: acpi_object__bindgen_ty_1,
        pub buffer: acpi_object_buffer,
    }

    pub struct acpi_object_list {
        pub count: u32,
        pub pointer: *mut acpi_object,
    }

    pub struct acpi_buffer {
        pub length: acpi_size,
        pub pointer: *mut c_void,
    }

    #[repr(C)]
    struct AcpiAllocation {
        object: acpi_object,
        _data: Box<[u8]>,
    }

    pub unsafe fn acpi_evaluate_object(
        handle: *mut c_void,
        name: *mut core::ffi::c_char,
        input: *mut acpi_object_list,
        output: *mut acpi_buffer,
    ) -> u32 {
        assert_eq!(handle, ptr::dangling_mut());
        assert_eq!(unsafe { CStr::from_ptr(name) }, c"_ROM");
        assert_eq!(
            unsafe { ((*input).count, (*output).length) },
            (2, usize::MAX)
        );
        let args = unsafe { core::slice::from_raw_parts((*input).pointer, 2) };
        let args = [unsafe { args[0].integer }, unsafe { args[1].integer }];
        assert!(args.iter().all(|a| a.type_ == ACPI_TYPE_INTEGER));
        let offset = args[0].value as u32;
        let len = args[1].value as u32;
        assert!(len <= 4096 && offset <= 0x80000 - len);
        let mode = with(|s| {
            s.acpi_calls += 1;
            s.acpi_mode
        });
        if mode == 4 {
            return 0;
        }
        let mut data = vec![0; len as usize].into_boxed_slice();
        unsafe { fixture_rom_copy_image(offset, len, data.as_mut_ptr()) };
        let buffer = acpi_object_buffer {
            type_: if mode == 2 {
                ACPI_TYPE_INTEGER
            } else {
                ACPI_TYPE_BUFFER
            },
            length: if mode == 3 {
                len.saturating_sub(1)
            } else {
                len
            },
            pointer: data.as_mut_ptr(),
        };
        let value = Box::new(AcpiAllocation {
            object: acpi_object { buffer },
            _data: data,
        });
        unsafe { (*output).pointer = Box::into_raw(value).cast() };
        with(|s| s.acpi_live += 1);
        if mode == 5 {
            unsafe { fixture_dma_remove_current_pci() };
        }
        u32::from(mode == 7)
    }

    pub unsafe fn kfree(ptr: *const c_void) {
        if !ptr.is_null() {
            unsafe { drop(Box::from_raw(ptr.cast_mut().cast::<AcpiAllocation>())) };
            with(|s| s.acpi_live -= 1);
        }
    }
}
