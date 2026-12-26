#![allow(non_camel_case_types, dead_code)]
extern crate self as kernel;

// The layout harness owns images directly. The recovery fixture separately
// exercises intrusive list insertion and per-device retirement.
mod retained_native {
    pub struct Link;
    impl Link {
        pub fn new() -> Self { Self }
    }
}

use std::{cell::RefCell, collections::HashMap, ffi::c_void, ptr};

#[derive(Default)]
struct Tracker {
    attempt: usize,
    fail: usize,
    pages: HashMap<usize, bool>,
    streaming: HashMap<u64, (usize, bindings::dma_data_direction)>,
    tables: HashMap<usize, usize>,
    pci_refs: usize,
    device_refs: usize,
    payload_flags: Vec<u32>,
}

thread_local! { static TRACK: RefCell<Tracker> = RefCell::new(Tracker::default()); }

fn fail() -> bool {
    TRACK.with_borrow_mut(|t| {
        t.attempt += 1;
        t.attempt == t.fail
    })
}

mod alloc {
    pub mod flags {
        pub const GFP_KERNEL: u32 = 0;
    }
    pub struct KBox<T>(Box<T>);
    impl<T> KBox<T> {
        pub fn new(value: T, _: u32) -> Result<Self, ()> {
            if super::fail() {
                Err(())
            } else {
                Ok(Self(Box::new(value)))
            }
        }
    }
    impl<T> core::ops::Deref for KBox<T> {
        type Target = T;
        fn deref(&self) -> &T {
            &self.0
        }
    }
}

mod bindings {
    use super::*;
    use std::alloc::{alloc, dealloc, Layout};
    pub const PAGE_SIZE: usize = 1 << HOST_SHIFT;
    pub type dma_addr_t = u64;
    pub struct page {
        _private: [u8; 0],
    }
    pub struct device {
        _private: [u8; 0],
    }
    pub const GFP_KERNEL: u32 = 0;
    pub const __GFP_ZERO: u32 = 1;
    pub const EINVAL: u32 = 22;
    pub const ENOMEM: u32 = 12;
    pub const ENODEV: u32 = 19;
    pub const EIO: u32 = 5;
    pub const EFBIG: u32 = 27;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum dma_data_direction {
        DMA_TO_DEVICE,
        DMA_BIDIRECTIONAL,
    }

    fn layout(bytes: usize) -> Layout {
        Layout::from_size_align(bytes, 4096).unwrap()
    }

    pub unsafe fn get_device(d: *mut device) -> *mut device {
        TRACK.with_borrow_mut(|t| t.device_refs += 1);
        d
    }

    pub unsafe fn put_device(_: *mut device) {
        TRACK.with_borrow_mut(|t| t.device_refs -= 1);
    }

    pub unsafe fn alloc_pages(flags: u32, order: u32) -> *mut page {
        assert_eq!(order, 0);
        if fail() {
            return ptr::null_mut();
        }
        let p = unsafe { alloc(layout(PAGE_SIZE)) };
        unsafe { p.write_bytes(if flags & __GFP_ZERO != 0 { 0 } else { 0xa5 }, PAGE_SIZE) };
        TRACK.with_borrow_mut(|t| {
            t.pages.insert(p.addr(), true);
            t.payload_flags.push(flags);
        });
        p.cast()
    }

    pub unsafe fn __free_pages(page: *mut page, order: u32) {
        assert_eq!(order, 0);
        TRACK.with_borrow_mut(|t| assert_eq!(t.pages.remove(&page.addr()), Some(true)));
        unsafe { dealloc(page.cast(), layout(PAGE_SIZE)) };
    }

    pub unsafe fn dma_map_page_attrs(
        _: *mut device,
        page: *mut page,
        off: usize,
        size: usize,
        direction: dma_data_direction,
        _: u32,
    ) -> u64 {
        assert_eq!((off, size), (0, PAGE_SIZE));
        if fail() {
            return u64::MAX;
        }
        let dma = page.expose_provenance() as u64;
        TRACK.with_borrow_mut(|t| assert_eq!(t.streaming.insert(dma, (size, direction)), None));
        dma
    }

    pub unsafe fn dma_unmap_page_attrs(
        _: *mut device,
        dma: u64,
        size: usize,
        direction: dma_data_direction,
        _: u32,
    ) {
        TRACK.with_borrow_mut(|t| assert_eq!(t.streaming.remove(&dma), Some((size, direction))));
    }

    pub unsafe fn dma_alloc_attrs(
        _: *mut device,
        bytes: usize,
        dma: &mut u64,
        flags: u32,
        _: u32,
    ) -> *mut c_void {
        if fail() {
            return ptr::null_mut();
        }
        assert_eq!(flags & __GFP_ZERO, __GFP_ZERO);
        let p = unsafe { alloc(layout(bytes)) };
        unsafe { p.write_bytes(0, bytes) };
        *dma = p.expose_provenance() as u64;
        TRACK.with_borrow_mut(|t| assert_eq!(t.tables.insert(p.addr(), bytes), None));
        p.cast()
    }

    pub unsafe fn dma_free_attrs(_: *mut device, bytes: usize, p: *mut c_void, dma: u64, _: u32) {
        assert_eq!(p.addr() as u64, dma);
        TRACK.with_borrow_mut(|t| assert_eq!(t.tables.remove(&p.addr()), Some(bytes)));
        unsafe { dealloc(p.cast(), layout(bytes)) };
    }

    pub unsafe fn dma_wmb() {}
}

mod kernel_vec {
    pub struct AutoKernelVec<T>(pub MockVec<T>);
    pub struct MockVec<T>(Vec<T>);
    impl<T> AutoKernelVec<T> {
        pub fn new() -> Self {
            Self(MockVec(Vec::new()))
        }
    }
    impl<T> MockVec<T> {
        pub fn reserve(&mut self, n: usize) -> bool {
            !super::fail() && self.0.try_reserve_exact(n).is_ok()
        }
        pub fn push(&mut self, value: T) -> Option<usize> {
            assert!(self.0.len() < self.0.capacity());
            self.0.push(value);
            Some(self.0.len() - 1)
        }
        pub fn as_slice(&self) -> &[T] {
            &self.0
        }
        pub fn as_mut_slice(&mut self) -> &mut [T] {
            &mut self.0
        }
    }
}

mod pci_adapter_native {
    use super::*;
    pub unsafe fn nv_rs_pci_get(_: *mut c_void) -> bool {
        TRACK.with_borrow_mut(|t| t.pci_refs += 1);
        true
    }
    pub unsafe fn nv_rs_pci_put(_: *mut c_void) {
        TRACK.with_borrow_mut(|t| t.pci_refs -= 1);
    }
    pub unsafe fn nv_rs_pci_device(p: *mut c_void) -> *mut c_void {
        p
    }
    pub unsafe fn nv_rs_pci_is_removed(_: *mut c_void) -> bool {
        false
    }
}

mod uvm_page_native {
    pub mod page_layout {
        pub fn direct_address(p: *mut crate::bindings::page) -> *mut u8 {
            p.cast()
        }
    }
}

fn exercise(bytes: usize, fail_at: usize, save: bool) -> usize {
    TRACK.with_borrow_mut(|t| {
        *t = Tracker {
            fail: fail_at,
            ..Tracker::default()
        }
    });
    let blob: Vec<_> = (0..bytes).map(|i| ((i >> 8) ^ i) as u8).collect();
    let image = if save {
        unsafe { radix3::Radix3Image::save_area(ptr::dangling_mut(), bytes) }
    } else {
        unsafe { radix3::Radix3Image::load(ptr::dangling_mut(), &blob) }
    };
    if fail_at == 0 {
        let image = image.unwrap();
        let count = bytes.div_ceil(4096);
        assert_eq!(image.page_count(), count as u64);
        assert_eq!(image.page(count), None);
        assert_eq!(image.page(usize::MAX), None);
        let entry = |base: u64, index| unsafe {
            u64::from_le(*ptr::with_exposed_provenance::<u64>(base as usize).add(index))
        };
        let middle = entry(image.address(), 0);
        for i in 0..count {
            let leaf = entry(middle, i / 512);
            let phys = entry(leaf, i % 512);
            assert_eq!(image.page(i), Some(phys));
            let actual: &[u8] = unsafe {
                std::slice::from_raw_parts(ptr::with_exposed_provenance(phys as usize), 4096)
            };
            let want = if save { &[][..] } else { &blob[i * 4096..bytes.min((i + 1) * 4096)] };
            assert_eq!(&actual[..want.len()], want);
            assert!(actual[want.len()..].iter().all(|&byte| byte == 0));
        }
        TRACK.with_borrow(|t| {
            use bindings::dma_data_direction::{DMA_BIDIRECTIONAL, DMA_TO_DEVICE};
            assert_eq!(t.streaming.len(), bytes.div_ceil(bindings::PAGE_SIZE));
            for &(size, direction) in t.streaming.values() {
                assert_eq!(size, bindings::PAGE_SIZE);
                assert_eq!(direction, if save { DMA_BIDIRECTIONAL } else { DMA_TO_DEVICE });
            }
            for (i, &flags) in t.payload_flags.iter().enumerate() {
                let full = (i + 1) * bindings::PAGE_SIZE <= bytes;
                assert_eq!(flags & bindings::__GFP_ZERO == 0, full && !save);
            }
        });
        drop(image);
    } else {
        assert!(
            image.is_err(),
            "unexpected success at fault injection {fail_at}"
        );
    }
    TRACK.with_borrow(|t| {
        assert!(t.pages.is_empty() && t.streaming.is_empty() && t.tables.is_empty());
        assert_eq!((t.pci_refs, t.device_refs), (0, 0));
        t.attempt
    })
}

fn main() {
    for size in [
        1,
        bindings::PAGE_SIZE,
        bindings::PAGE_SIZE + 1,
        2 * 1024 * 1024 + 7,
    ] {
        exercise(size, 0, false);
        exercise(size, 0, true);
    }
    let size = 2 * bindings::PAGE_SIZE + 7;
    for save in [false, true] {
        for step in 1..=exercise(size, 0, save) {
            exercise(size, step, save);
        }
    }
    for bytes in [0, usize::MAX] {
        assert!(unsafe { radix3::Radix3Image::save_area(ptr::dangling_mut(), bytes) }.is_err());
    }
}
