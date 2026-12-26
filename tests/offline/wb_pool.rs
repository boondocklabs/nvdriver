// SPDX-License-Identifier: MIT
#![allow(non_camel_case_types, non_upper_case_globals, dead_code)]
extern crate self as kernel;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::*};
static BUSY: AtomicBool = AtomicBool::new(false);
static FREED: AtomicUsize = AtomicUsize::new(0);
static FAIL: AtomicBool = AtomicBool::new(false);
mod alloc {
    use super::*;
    pub mod flags {
        pub const GFP_KERNEL: u32 = 1;
    }
    pub struct KBox<T>(Box<T>);
    impl<T> KBox<T> {
        pub fn new(v: T, _: u32) -> Result<Self, ()> {
            assert!(!BUSY.load(Relaxed));
            if FAIL.load(Relaxed) {
                Err(())
            } else {
                Ok(Self(Box::new(v)))
            }
        }
        pub fn into_raw(v: Self) -> *mut T {
            Box::into_raw(v.0)
        }
        pub unsafe fn from_raw(p: *mut T) -> Self {
            Self(unsafe { Box::from_raw(p) })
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
mod page {
    pub struct BorrowedPage(std::ptr::NonNull<crate::bindings::page>);
    impl BorrowedPage {
        pub unsafe fn from_raw(page: std::ptr::NonNull<crate::bindings::page>) -> Self {
            Self(page)
        }
        pub fn nid(&self) -> i32 {
            unsafe { (self.0.as_ref().pfn / 512) as i32 }
        }
    }
}
mod bindings {
    pub type pglist_data = std::sync::atomic::AtomicIsize;
    pub static mut contig_page_data: pglist_data = pglist_data::new(0);
    static mut SECOND: pglist_data = pglist_data::new(0);
    pub static mut node_data: [*mut pglist_data; 2] = [&raw mut contig_page_data, &raw mut SECOND];
    pub const node_stat_item_NR_KERNEL_MISC_RECLAIMABLE: u32 = 33;
    pub unsafe fn mod_node_page_state(node: *mut pglist_data, item: u32, pages: isize) {
        assert!(BUSY.load(Relaxed));
        assert_eq!(item, 33);
        let before = unsafe { (*node).fetch_add(pages, Relaxed) };
        assert!(before + pages >= 0);
    }
    pub fn totals() -> [isize; 2] {
        unsafe { [(*node_data[0]).load(Relaxed), (*node_data[1]).load(Relaxed)] }
    }
    use super::*;
    pub const PAGE_SHIFT: u32 = 12;
    pub const pageflags_PG_head: u32 = 6;
    pub const pagetype_PGTY_slab: u32 = 1;
    pub const pagetype_PGTY_large_kmalloc: u32 = 2;
    pub const SHRINK_EMPTY: i32 = -2;
    pub const SHRINK_STOP: i32 = -1;
    pub const DEFAULT_SEEKS: u32 = 2;
    pub const ___GFP_DIRECT_RECLAIM_BIT: u32 = 10;
    #[derive(Default)]
    pub struct Flags {
        pub f: usize,
    }
    #[derive(Default)]
    pub struct Tail {
        pub compound_info: usize,
    }
    #[derive(Default)]
    pub struct Union {
        pub __bindgen_anon_3: Tail,
    }
    #[derive(Default)]
    pub struct Type {
        pub page_type: u32,
    }
    #[derive(Default)]
    pub struct Ref {
        pub counter: i32,
    }
    #[derive(Default)]
    pub struct page {
        pub flags: Flags,
        pub __bindgen_anon_1: Union,
        pub __bindgen_anon_2: Type,
        pub _refcount: Ref,
        pub pfn: usize,
    }
    pub struct shrink_control {
        pub nr_to_scan: usize,
        pub gfp_mask: u32,
    }
    type Callback = unsafe extern "C" fn(*mut shrinker, *mut shrink_control) -> usize;
    #[derive(Default)]
    pub struct shrinker {
        pub seeks: i32,
        pub count_objects: Option<Callback>,
        pub scan_objects: Option<Callback>,
    }
    pub static mut REGISTERED: *mut shrinker = std::ptr::null_mut();
    pub unsafe fn shrinker_alloc(_: u32, _: *const i8) -> *mut shrinker {
        Box::into_raw(Box::default())
    }
    pub unsafe fn shrinker_register(p: *mut shrinker) {
        unsafe { REGISTERED = p }
    }
    pub unsafe fn shrinker_free(p: *mut shrinker) {
        unsafe {
            assert!(REGISTERED == p);
            REGISTERED = std::ptr::null_mut();
            drop(Box::from_raw(p))
        }
    }
    pub unsafe fn mutex_trylock(_: *mut u8) -> i32 {
        i32::from(!BUSY.swap(true, Relaxed))
    }
    pub unsafe fn __free_pages(p: *mut page, o: u32) {
        assert_eq!(o, 0);
        assert!(!BUSY.load(Relaxed));
        let refs = unsafe { &mut (*p)._refcount.counter };
        assert_eq!(*refs, 1);
        *refs = 0;
        FREED.fetch_add(1, Relaxed);
    }
}
mod gsp_native {
    pub fn gsp_enabled() -> bool {
        true
    }
}
mod page_layout {
    pub fn physical(p: *mut crate::bindings::page) -> usize {
        unsafe { (*p).pfn << 12 }
    }
}
mod pages {
    use super::*;
    pub const PAGE_SIZE: usize = 4096;
    static mut nv_rs_sysmem_pool_lock: u8 = 0;
    struct PoolLock;
    impl PoolLock {
        fn lock() -> Self {
            assert!(!BUSY.swap(true, Relaxed));
            Self
        }
    }
    impl Drop for PoolLock {
        fn drop(&mut self) {
            assert!(BUSY.swap(false, Relaxed))
        }
    }
    fn direct_address(p: *mut bindings::page) -> *mut u8 {
        (page_layout::physical(p) + PAGE_SIZE) as *mut u8
    }
    #[path = "../../kernel-open/nvidia/rmapi_wb.rs"]
    pub mod wb;
    pub unsafe fn exercise() {
        use bindings::*;
        let mut pages: Vec<page> = (0..1024)
            .map(|pfn| page {
                pfn,
                _refcount: Ref { counter: 1 },
                ..Default::default()
            })
            .collect();
        let mut input: Vec<_> = pages.iter_mut().map(std::ptr::from_mut).collect();
        let original = input.clone();
        unsafe {
            wb::set_limit(-1);
            wb::init(620, b"580.178.04");
            wb::observe(0, Some(0x16000000));
            assert_eq!(wb::retain(&mut input), 1024);
            wb::exit();
            wb::init(580, b"620.73.04");
            wb::observe(0, Some(0x16000000));
            assert_eq!(wb::retain(&mut input), 0);
            assert_eq!(wb::pages(), 1024);
            assert_eq!(
                totals(),
                if !cfg!(nv_rs_wb_accounting) {
                    [0, 0]
                } else if cfg!(CONFIG_NUMA) {
                    [512, 512]
                } else {
                    [1024, 0]
                }
            );
            assert_eq!(wb::pop(input.as_mut_ptr(), 511), 0);
            assert_eq!(wb::pop_large(input.as_mut_ptr(), 512), 512);
            assert_eq!(input[..512], original[512..]);
            let s = REGISTERED;
            let scan = (*s).scan_objects.unwrap();
            let count = (*s).count_objects.unwrap();
            let mut sc = shrink_control {
                nr_to_scan: 1,
                gfp_mask: 0,
            };
            assert_eq!(count(s, &mut sc), 512);
            assert_eq!(scan(s, &mut sc), SHRINK_STOP as usize);
            sc.gfp_mask = 1024;
            let lock = PoolLock::lock();
            assert_eq!(scan(s, &mut sc), SHRINK_STOP as usize);
            drop(lock);
            assert_eq!(scan(s, &mut sc), 512);
            assert_eq!(count(s, &mut sc), SHRINK_EMPTY as usize);
            wb::observe(31, Some(0x13000000));
            assert_eq!(wb::retain(&mut input[..512]), 512);
            wb::observe(31, None);
            FAIL.store(true, Relaxed);
            assert_eq!(wb::retain(&mut input[..512]), 512);
            FAIL.store(false, Relaxed);
            pages[512]._refcount.counter = 2;
            pages[528].flags.f = 64;
            pages[544].__bindgen_anon_1.__bindgen_anon_3.compound_info = 1;
            assert_eq!(wb::retain(&mut input[..512]), 48);
            assert_eq!(input[..48], original[512..560]);
            wb::set_limit(1);
            assert!(wb::pages() <= 256);
            wb::observe(0, None);
            assert_ne!(wb::pages(), 0);
            wb::set_limit(-1);
            assert_eq!(wb::pages(), 0);
            assert_eq!(totals(), [0, 0]);
            assert_eq!(FREED.load(Relaxed), 976);
            wb::set_limit(0);
            assert_eq!(wb::retain(&mut input[0..48]), 48);
            wb::exit();
            assert!(REGISTERED.is_null());
        }
    }
}
fn main() {
    unsafe { pages::exercise() }
}
