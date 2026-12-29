// SPDX-License-Identifier: MIT
//! Linux boundary for the host-only native DMA-BUF regression tests.
#![allow(dead_code, non_camel_case_types, non_upper_case_globals, unused_unsafe)]
extern crate self as kernel;
use bindings as b;
mod types {
    #[repr(transparent)]
    pub struct Opaque<T>(std::mem::MaybeUninit<T>);
    impl<T> Opaque<T> {
        pub const fn uninit() -> Self {
            Self(std::mem::MaybeUninit::uninit())
        }
        pub fn cast_into(p: *const Self) -> *mut T {
            p.cast_mut().cast()
        }
    }
}
#[macro_export]
macro_rules! static_lock_class {
    () => {
        core::ptr::NonNull::<u8>::dangling()
    };
}
mod thread_state_native {
    pub unsafe fn lock_irqsave(lock: *mut bool) -> usize {
        unsafe {
            assert!(!*lock);
            *lock = true;
        }
        0
    }
    pub unsafe fn unlock_irqrestore(lock: *mut bool, _: usize) {
        unsafe {
            assert!(*lock);
            *lock = false;
        }
    }
}
fn any_live() -> bool {
    LIVE.get() > 0
}
use std::{
    alloc::Layout,
    cell::Cell,
    ffi::{c_int, c_void},
    ops::{Deref, DerefMut},
    ptr, slice,
    sync::Mutex,
};
const GFP_KERNEL: u32 = 1;
const __GFP_ZERO: u32 = 2;
const BASE: u64 = 1 << 34;
const MIB: u64 = 1 << 20;

thread_local! {
    static ALLOCS: Cell<usize> = Cell::new(0);
    static FAIL: Cell<usize> = Cell::new(0);
    static EVICT: Cell<bool> = Cell::new(false);
    static PM: Cell<bool> = Cell::new(true);
    static POWER: Cell<usize> = Cell::new(0);
    static FILE: Cell<*mut b::dma_buf> = Cell::new(ptr::null_mut());
    static FD: Cell<i32> = Cell::new(9);
    static RESERVED: Cell<bool> = Cell::new(false);
    static LIVE: Cell<usize> = Cell::new(0);
    static MAPS: Cell<usize> = Cell::new(0);
    static DMA_FAILURE: Cell<usize> = Cell::new(0);
    static PFN: Cell<usize> = Cell::new(0);
    static LIMIT: Cell<u64> = Cell::new(u64::MAX);
    static UNPINS: Cell<usize> = Cell::new(0);
    static PLACED: Cell<usize> = Cell::new(0);
    static DYNAMIC: Cell<bool> = Cell::new(false);
    static TOPO: Cell<u32> = Cell::new(0);
    static WAITED: Cell<u32> = Cell::new(0);
}

fn exported() {
    LIVE.set(LIVE.get() + 1);
}
fn released() {
    LIVE.set(LIVE.get() - 1);
}
fn allocate() -> Result<(), ()> {
    if FAIL.get() != 0 {
        FAIL.set(FAIL.get() - 1);
        if FAIL.get() == 0 {
            return Err(());
        }
    }
    ALLOCS.set(ALLOCS.get() + 1);
    Ok(())
}
#[repr(transparent)]
struct Allocation<T>(T);
impl<T> Drop for Allocation<T> {
    fn drop(&mut self) {
        ALLOCS.set(ALLOCS.get() - 1);
    }
}
struct KBox<T>(Box<Allocation<T>>);
impl<T> KBox<T> {
    fn new(item: T, _: u32) -> Result<Self, ()> {
        allocate()?;
        Ok(Self(Box::new(Allocation(item))))
    }
    fn into_raw(b: Self) -> *mut T {
        Box::into_raw(b.0).cast()
    }
    unsafe fn from_raw(p: *mut T) -> Self {
        Self(unsafe { Box::from_raw(p.cast()) })
    }
}
impl<T> Deref for KBox<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0 .0
    }
}
impl<T> DerefMut for KBox<T> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.0 .0
    }
}
struct NumaNode;
impl NumaNode {
    const NO_NODE: i32 = -1;
}
unsafe extern "C" {
    fn calloc(n: usize, size: usize) -> *mut c_void;
    fn free(p: *mut c_void);
}
struct Kmalloc;
impl Kmalloc {
    fn alloc(layout: Layout, _: u32, _: i32) -> Result<ptr::NonNull<u8>, ()> {
        allocate()?;
        Ok(ptr::NonNull::new(unsafe { calloc(1, layout.size()) }.cast()).unwrap())
    }
}
mod mem_ops_native {
    pub unsafe fn copy_bytes(dst: *mut u8, src: *const u8, n: usize) {
        unsafe { std::ptr::copy_nonoverlapping(src, dst, n) }
    }
}
mod pci_adapter_native {
    pub enum GpuBar {
        Video,
    }
    impl GpuBar {
        pub unsafe fn resource_index(self, _: *mut super::b::pci_dev) -> usize {
            0
        }
    }
    pub mod rtd3 {
        use super::super::*;
        pub struct Hold;
        impl Drop for Hold {
            fn drop(&mut self) {
                POWER.set(POWER.get() - 1)
            }
        }
        pub fn active(_: *mut b::pci_dev) -> Result<Option<Hold>, i32> {
            if !PM.get() {
                return Err(-11);
            }
            POWER.set(POWER.get() + 1);
            Ok(Some(Hold))
        }
    }
}
static RM: Mutex<()> = Mutex::new(());
mod rmapi_ioctl_native {
    pub(crate) use crate::vram as rmapi_dmabuf;
    pub mod rmapi_pages {
        pub fn eviction_enabled() -> bool {
            crate::EVICT.get()
        }
    }
    pub mod rmapi_bar1_dynamic {
        pub fn live(_: u32) -> bool {
            true
        }
        pub fn static_limit(_: *mut crate::b::pci_dev) -> Option<u64> {
            Some(crate::LIMIT.get())
        }
    }
    pub mod rmapi_globals {
        pub fn with_node_lock<T>(f: impl FnOnce() -> T) -> T {
            let _lock = crate::RM.try_lock().unwrap();
            f()
        }
    }
}
mod gpu_owner_native {
    pub mod params {
        pub fn dynamic_import() -> bool {
            crate::DYNAMIC.get()
        }
        pub fn p2p_topology() -> u32 {
            crate::TOPO.get()
        }
    }
}
mod nv_rs_core {
    pub mod rmapi {
        pub mod status {
            pub const NO_MEMORY: u32 = 1;
            pub const INSUFFICIENT_RESOURCES: u32 = 2;
            pub const NOT_SUPPORTED: u32 = 3;
        }
    }
}
mod kernel_vec {
    pub struct AutoKernelVec<T>(pub Vec<T>);
    impl<T> AutoKernelVec<T> {
        pub fn new() -> Self {
            Self(Vec::new())
        }
    }
}
mod rmapi_node {
    use super::*;
    #[derive(Clone, Copy, PartialEq)]
    pub enum ExportPlacement {
        BusAddress,
        DynamicOffset,
    }
    #[derive(Clone, Copy)]
    pub struct DmabufPin {
        pub placement: ExportPlacement,
        pub dyn_bar1_cookie: u64,
    }
    pub struct Range {
        pub bar1_offset: u64,
        pub size: u64,
    }
    pub fn place_dmabuf(
        _: u32,
        runs: impl Iterator<Item = (u64, u64)>,
        limit: u32,
        ranges: &mut Vec<Range>,
    ) -> Result<u64, u32> {
        assert!(RM.try_lock().is_err());
        for (bar1_offset, size) in runs {
            assert!(ranges.len() < limit as usize);
            ranges.push(Range { bar1_offset, size });
        }
        PLACED.set(PLACED.get() + 1);
        Ok(0x9001)
    }
    pub fn bar1_dynamic_unmap(_: u32, cookie: u64) {
        assert!(RM.try_lock().is_err());
        assert_eq!(cookie, 0x9001);
        PLACED.set(PLACED.get() - 1);
    }
    pub unsafe fn uvm_unpin_video(_: &DmabufPin) {
        assert!(RM.try_lock().is_err());
        UNPINS.set(UNPINS.get() + 1);
    }
}
mod abi {
    use super::b;
    // ABI
}
// PAGE_TABLE
// RAW_EXPORT
mod bindings {
    use super::*;
    pub const EINVAL: u32 = 22;
    pub const EIO: u32 = 5;
    pub const E2BIG: u32 = 7;
    pub const ENOMEM: u32 = 12;
    pub const ENODEV: u32 = 19;
    pub const ENOSPC: u32 = 28;
    pub const ERANGE: u32 = 34;
    pub const EOPNOTSUPP: u32 = 95;
    pub const EPERM: u32 = 1;
    pub const GFP_KERNEL: u32 = 1;
    pub const GFP_KERNEL_ACCOUNT: u32 = 1;
    pub const NUMA_NO_NODE: i32 = -1;
    pub const PAGE_SIZE: u64 = 4096;
    pub const PAGE_SHIFT: u32 = 12;
    pub const O_RDWR: u32 = 2;
    pub const O_CLOEXEC: u32 = 4;
    pub const VM_SHARED: usize = 1;
    pub const VM_IO: usize = 2;
    pub const VM_PFNMAP: usize = 4;
    pub const VM_DONTEXPAND: usize = 8;
    pub const VM_DONTDUMP: usize = 16;
    pub const vm_fault_reason_VM_FAULT_SIGBUS: u32 = 2;
    pub const DMA_ATTR_SKIP_CPU_SYNC: u32 = 32;
    pub const dma_resv_usage_DMA_RESV_USAGE_BOOKKEEP: u32 = 1;
    pub const wq_misc_consts_WORK_CPU_UNBOUND: u32 = 1;
    pub const system_percpu_wq: u32 = 1;
    pub static mut __this_module: u8 = 0;
    pub const EBUSY: u32 = 16;
    pub type module = u8;
    pub type dma_resv = Resv;
    pub type spinlock_t = bool;
    pub static mut jiffies: usize = 0;
    pub fn __msecs_to_jiffies(ms: usize) -> usize {
        ms
    }
    pub struct work_struct(unsafe extern "C" fn(*mut work_struct));
    pub unsafe fn __spin_lock_init(p: *mut bool, _: *const i8, _: *mut u8) {
        unsafe { p.write(false) }
    }
    pub unsafe fn init_work_with_key(
        p: *mut work_struct,
        func: Option<unsafe extern "C" fn(*mut work_struct)>,
        _: bool,
        _: *const i8,
        _: *mut u8,
    ) {
        unsafe { p.write(work_struct(func.unwrap())) };
    }
    thread_local! {
        static PENDING: Cell<*mut work_struct> = Cell::new(ptr::null_mut());
    }
    pub type dma_data_direction = u32;
    pub type vm_fault_t = u32;
    pub fn queue_work_on(_: i32, _: u32, p: *mut work_struct) {
        if !p.is_null() {
            PENDING.set(p);
        }
    }
    pub fn flush_work(work: *mut work_struct) {
        if work.is_null() {
            unsafe { vram::drain(work) }
        } else if PENDING.get() == work {
            PENDING.set(ptr::null_mut());
            unsafe { ((*work).0)(work) }
        }
    }
    pub unsafe fn kfree(p: *mut c_void) {
        unsafe { free(p) };
        ALLOCS.set(ALLOCS.get() - 1)
    }
    pub unsafe fn kvfree(p: *const c_void) {
        unsafe { free(p.cast_mut()) };
        ALLOCS.set(ALLOCS.get() - 1)
    }
    pub unsafe fn __kvmalloc_node_noprof(
        n: usize,
        _: *mut (),
        _: usize,
        _: u32,
        _: i32,
    ) -> *mut c_void {
        if allocate().is_err() {
            return ptr::null_mut();
        }
        unsafe { calloc(n, 1) }
    }
    pub struct Bar {
        pub start: u64,
        pub end: u64,
    }
    pub struct pci_dev {
        pub resource: [Bar; 1],
        pub refs: usize,
    }
    pub unsafe fn pci_dev_get(p: *mut pci_dev) -> *mut pci_dev {
        unsafe { (*p).refs += 1 };
        p
    }
    pub unsafe fn pci_dev_put(p: *mut pci_dev) {
        unsafe { (*p).refs -= 1 }
    }
    pub unsafe fn pci_device_is_present(p: *mut pci_dev) -> bool {
        !p.is_null()
    }
    pub struct Driver {
        pub name: *const i8,
    }
    pub struct device {
        pub driver: *const Driver,
    }
    pub struct Importer {
        pub invalidate_mappings: Option<()>,
    }
    pub struct dma_buf_attachment {
        pub dmabuf: *mut dma_buf,
        pub dev: *mut device,
        pub peer2peer: bool,
        pub revoke: bool,
        pub importer_ops: *const Importer,
    }
    pub unsafe fn dma_buf_attach_revocable(a: *mut dma_buf_attachment) -> bool {
        unsafe { (*a).revoke }
    }
    pub struct dma_buf_export_info {
        pub exp_name: *const i8,
        pub owner: *mut u8,
        pub ops: *const u8,
        pub size: usize,
        pub flags: i32,
        pub resv: *mut Resv,
        pub priv_: *mut c_void,
    }
    pub struct File {
        pub refs: usize,
        pub f_mapping: *mut usize,
    }
    pub struct Resv {
        pub lock: bool,
        pub invalidated: bool,
    }
    pub struct dma_buf {
        pub priv_: *mut c_void,
        pub ops: *const u8,
        pub file: *mut File,
        pub resv: *mut Resv,
    }
    pub fn dma_buf_export(info: &dma_buf_export_info) -> *mut dma_buf {
        let file = Box::into_raw(Box::new(File {
            refs: 1,
            f_mapping: Box::into_raw(Box::new(0)),
        }));
        let resv = if info.resv.is_null() {
            Box::into_raw(Box::new(Resv {
                lock: false,
                invalidated: false,
            }))
        } else {
            info.resv
        };
        Box::into_raw(Box::new(dma_buf {
            priv_: info.priv_,
            ops: info.ops,
            file,
            resv,
        }))
    }
    pub unsafe fn get_file_active(f: *mut *mut File) -> *mut File {
        unsafe {
            (**f).refs += 1;
            *f
        }
    }
    pub unsafe fn dma_buf_get(fd: i32) -> *mut dma_buf {
        let db = FILE.get();
        if db.is_null() || fd != FD.get() {
            return err_ptr(-9);
        }
        unsafe { (*(*db).file).refs += 1 };
        db
    }
    pub unsafe fn dma_buf_put(db: *mut dma_buf) {
        unsafe {
            (*(*db).file).refs -= 1;
            if (*(*db).file).refs == 0 {
                if FILE.get() == db {
                    FILE.set(ptr::null_mut())
                }
                vram::put(db);
                drop(Box::from_raw((*(*db).file).f_mapping));
                drop(Box::from_raw((*db).file));
                drop(Box::from_raw((*db).resv));
                drop(Box::from_raw(db));
            }
        }
    }
    pub fn dma_buf_fd(db: *mut dma_buf, _: i32) -> i32 {
        if FD.get() >= 0 {
            assert!(FILE.replace(db).is_null())
        }
        FD.get()
    }
    pub fn get_unused_fd_flags(_: u32) -> i32 {
        if FD.get() >= 0 {
            assert!(!RESERVED.replace(true))
        }
        FD.get()
    }
    pub fn put_unused_fd(fd: u32) {
        assert_eq!(fd, FD.get() as u32);
        assert!(RESERVED.replace(false))
    }
    pub fn fd_install(fd: u32, file: *mut File) {
        assert!(!file.is_null());
        put_unused_fd(fd)
    }
    pub fn ww_mutex_lock(lock: *mut bool, _: *mut ()) -> i32 {
        unsafe {
            assert!(!*lock);
            *lock = true
        }
        0
    }
    pub fn ww_mutex_trylock(lock: *mut bool, ctx: *mut ()) -> i32 {
        if unsafe { *lock } {
            return 0;
        }
        ww_mutex_lock(lock, ctx);
        1
    }
    pub fn ww_mutex_unlock(lock: *mut bool) {
        unsafe {
            assert!(*lock);
            *lock = false
        }
    }
    pub fn unmap_mapping_range(mapping: *mut usize, _: u64, _: u64, _: u32) {
        unsafe { *mapping += 1 }
    }
    pub fn dma_buf_invalidate_mappings(db: *mut dma_buf) {
        unsafe {
            // Peer quiesce precedes CPU invalidation. Permanent revocation
            // must zap CPU mappings before the importer callback.
            if vram::revoked(db) {
                assert!(*(*(*db).file).f_mapping > 0);
            }
            let r = &mut *(*db).resv;
            assert!(r.lock);
            r.invalidated = true;
        }
    }
    pub fn dma_resv_wait_timeout(r: *mut Resv, _: u32, _: bool, ticks: usize) -> isize {
        if ticks == 0 {
            return 1;
        }
        unsafe { assert!(!(*r).lock && (*r).invalidated) };
        WAITED.set(WAITED.get() + 1);
        1
    }
    pub fn msleep(_: u32) {
        unsafe { jiffies += 1 };
        let pending = PENDING.get();
        if !pending.is_null() {
            flush_work(pending);
        } else {
            assert!(unsafe { jiffies } < 1000, "undrained importer");
        }
    }
    #[derive(Default, Clone, Copy)]
    pub struct segment {
        pub dma_address: u64,
        pub dma_length: u32,
    }
    #[derive(Default)]
    pub struct sg_table {
        pub sgl: *mut segment,
        pub nents: u32,
        pub segments: Vec<segment>,
    }
    pub unsafe fn sg_alloc_table(p: *mut sg_table, n: u32, _: u32) -> i32 {
        unsafe {
            (*p).segments.resize(n as usize, segment::default());
            (*p).sgl = (*p).segments.as_mut_ptr()
        };
        0
    }
    pub fn sg_next(s: *mut segment) -> *mut segment {
        s.wrapping_add(1)
    }
    pub fn sg_free_table(_: *mut sg_table) {}
    pub fn dma_map_resource(_: *mut device, physical: u64, _: usize, _: u32, flags: u64) -> u64 {
        assert_eq!(flags, 32);
        if MAPS.get() + 1 == DMA_FAILURE.get() {
            return u64::MAX;
        }
        MAPS.set(MAPS.get() + 1);
        physical
    }
    pub fn dma_unmap_resource(_: *mut device, _: u64, _: usize, _: u32, flags: u64) {
        assert_eq!(flags, 32);
        MAPS.set(MAPS.get() - 1)
    }
    #[derive(Default)]
    pub struct Range {
        pub vm_start: usize,
        pub vm_end: usize,
    }
    #[derive(Default)]
    pub struct RangeUnion {
        pub __bindgen_anon_1: Range,
    }
    #[derive(Default)]
    pub struct Flags {
        pub __vma_flags: [usize; 1],
    }
    #[derive(Default)]
    pub struct FlagsUnion {
        pub flags: Flags,
    }
    #[derive(Default)]
    pub struct vm_area_struct {
        pub __bindgen_anon_1: RangeUnion,
        pub __bindgen_anon_2: FlagsUnion,
        pub vm_private_data: *mut c_void,
        pub vm_page_prot: usize,
        pub vm_ops: *const u8,
        pub vm_pgoff: usize,
    }
    pub struct Fault {
        pub vma: *mut vm_area_struct,
        pub pgoff: usize,
        pub address: usize,
    }
    pub struct vm_fault {
        pub __bindgen_anon_1: Fault,
    }
    pub fn vmf_insert_pfn(_: *mut vm_area_struct, _: usize, pfn: usize) -> u32 {
        PFN.set(pfn);
        0
    }
}

// Drive the actual UVM ioctl reply path against the same DMA-BUF mock as
// RM. A second cancellation will trip the reservation and refcount checks.
mod uvm_node {
    use super::*;
    use std::ffi::{c_long, c_ulong};
    use std::mem::MaybeUninit;

    thread_local! {
        static LOCKED: Cell<bool> = Cell::new(false);
        static BUFFER: Cell<*mut b::dma_buf> = Cell::new(ptr::null_mut());
    }

    struct Handle {
        state: (*mut c_void,),
    }
    struct UvmGuard;
    impl UvmGuard {
        fn interruptible() -> Result<Self, i32> {
            assert!(!LOCKED.replace(true));
            Ok(Self)
        }
    }
    impl Drop for UvmGuard {
        fn drop(&mut self) {
            assert!(LOCKED.replace(false));
        }
    }
    struct UvmFile;
    impl UvmFile {
        fn external_object(&self, va: u64, size: u64) -> Option<(u32, u32, u64)> {
            assert!(LOCKED.get());
            assert_eq!((va, size), (0x10000, 4096));
            Some((1, 2, 0))
        }
    }
    mod bindings {
        use super::*;
        pub const EFAULT: u32 = 14;
        pub const ERESTARTSYS: u32 = 512;
        pub fn copy_from_user(dst: *mut c_void, _: *const c_void, len: usize) -> usize {
            assert_eq!(len, size_of::<VramRequest>());
            let req = VramRequest {
                va: 0x10000,
                size: 4096,
                flags: 1,
                fd: -1,
                status: 1,
                rm_fd: 3,
            };
            // SAFETY: export_vram supplies space for one uninitialized request.
            unsafe { dst.cast::<VramRequest>().write(req) };
            0
        }
        pub fn copy_to_user(dst: *mut c_void, src: *const c_void, len: usize) -> usize {
            assert!(RESERVED.get());
            assert_eq!(len, size_of::<VramRequest>());
            // SAFETY: export_vram has initialized the complete reply.
            let req = unsafe { &*src.cast::<VramRequest>() };
            assert_eq!((req.fd, req.status), (9, 0));
            usize::from(dst.is_null()) // short copy if the output is unavailable
        }
    }
    // UVM_EXPORT
    pub fn take_buffer() -> *mut b::dma_buf {
        assert!(!LOCKED.get());
        BUFFER.replace(ptr::null_mut())
    }
    pub fn reply(buffer: *mut b::dma_buf, delivered: bool) {
        assert!(BUFFER.replace(buffer).is_null());
        let mut file = UvmFile;
        let mut handle = Handle {
            state: ((&raw mut file).cast(),),
        };
        let rc = export_vram(&raw mut handle, delivered as c_ulong);
        assert_eq!(rc, if delivered { 0 } else { -14 });
        assert!(BUFFER.get().is_null());
        assert!(!RESERVED.get());
    }
}

mod vram {
    use super::*;
    use abi::{Batch, Extent, Pin as MemoryPin, Removal, Table, MAX_EXTENTS, MAX_OBJECTS};
    static REVOKING: Mutex<()> = Mutex::new(());
    struct Lock(Mutex<Registry>);
    impl Lock {
        fn lock(&self) -> std::sync::MutexGuard<'_, Registry> {
            self.0.try_lock().unwrap()
        }
    }
    static REGISTRY: Lock = Lock(Mutex::new(Registry {
        live: ptr::null_mut(),
        revoked: ptr::null_mut(),
        removing: ptr::null_mut(),
        deferred: ptr::null_mut(),
    }));
    static OPS: (u8,) = (7,);
    static VMA_OPS: (u8,) = (9,);
    fn writecombine(_: usize) -> usize {
        1
    }
    fn work() -> *mut b::work_struct {
        ptr::null_mut()
    }
    pub unsafe fn drain(w: *mut b::work_struct) {
        unsafe { unpin_work(w) }
    }
    pub unsafe fn put(db: *mut b::dma_buf) {
        unsafe { release(db) }
    }
    // PENDING
    pub(crate) fn export_vram_object(
        fd: i32,
        source: (u32, u32, u64),
        size: u64,
        allow_mmap: bool,
        status: &mut u32,
        pending: &mut Pending,
    ) -> i32 {
        assert_eq!((fd, source, size, allow_mmap), (3, (1, 2, 0), 4096, true));
        *status = 0;
        pending.reserve(uvm_node::take_buffer())
    }
    // SUSPEND
    // VRAM
    pub unsafe fn revoked(db: *mut b::dma_buf) -> bool {
        unsafe { (*address(db)).revoked }
    }
    pub fn checks(gpu: *mut b::pci_dev) {
        use rmapi_node::ExportPlacement::*;
        unsafe {
            suspend::init();
            suspend::register_block_pdev(gpu).unwrap();
            let mut table = ptr::null_mut();
            let page = P2P_PAGE_SIZE;
            for (dev, offset, len, code) in [
                (ptr::null_mut(), 0, page, EINVAL),
                (gpu, 0, 0, EINVAL),
                (gpu, 4096, page, EINVAL),
                (gpu, 0, 4096, EINVAL),
                (gpu, MIB, page, -34),
            ] {
                assert_eq!(nv_rs_p2p_get_pages(dev, offset, len, &raw mut table), code);
            }
            assert_eq!(nv_rs_p2p_get_pages(gpu, 0, page, ptr::null_mut()), EINVAL);
            assert_eq!(nv_rs_p2p_free_page_table(ptr::null_mut()), EINVAL);
            EVICT.set(true);
            assert_eq!(
                nv_rs_p2p_get_pages(gpu, 0, page, &raw mut table),
                EOPNOTSUPP
            );
            assert_eq!(nv_rs_dmabuf_export_bar1_fd(gpu, 0, 4096), EOPNOTSUPP);
            EVICT.set(false);
            for failure in 1..=5 {
                FAIL.set(failure);
                assert_eq!(
                    nv_rs_p2p_get_pages(gpu, page, 3 * page, &raw mut table),
                    ENOMEM
                );
                assert!(table.is_null());
                assert_eq!(ALLOCS.get(), 0);
            }
            assert_eq!(nv_rs_p2p_get_pages(gpu, page, 3 * page, &raw mut table), 0);
            let descriptor = &*table.cast::<P2PPageTable>();
            assert_eq!(
                (descriptor.version, descriptor.page_size, descriptor.entries),
                (0x10000, 65536, 3)
            );
            for index in 0..3 {
                let item = &**descriptor.pages.add(index);
                assert_eq!(item.physical_address, BASE + (index as u64 + 1) * page);
                assert_eq!(item.registers_volatile, 0);
            }
            assert_eq!(nv_rs_p2p_put_pages(table), 0);
            assert_eq!(ALLOCS.get(), 0);

            for (offset, size, code) in [
                (0, 0, EINVAL),
                (1, 4096, EINVAL),
                (0, 1, EINVAL),
                (MIB, 4096, -34),
            ] {
                assert_eq!(nv_rs_dmabuf_export_bar1_fd(gpu, offset, size), code);
            }
            LIMIT.set(page);
            assert_eq!(nv_rs_dmabuf_export_bar1_fd(gpu, page, 4096), -34);
            PM.set(false);
            assert_eq!(nv_rs_dmabuf_export_bar1_fd(gpu, 0, 4096), -11);
            PM.set(true);
            FD.set(-28);
            assert_eq!(nv_rs_dmabuf_export_bar1_fd(gpu, 0, 4096), -28);
            assert_eq!((LIVE.get(), POWER.get(), (*gpu).refs), (0, 0, 1));
            FD.set(9);
            assert_eq!(nv_rs_dmabuf_export_bar1_fd(gpu, 0, 4096), 9);
            assert_eq!((LIVE.get(), POWER.get(), (*gpu).refs), (1, 1, 2));
            b::dma_buf_put(FILE.get());
            assert_eq!((LIVE.get(), POWER.get(), (*gpu).refs), (0, 0, 1));
            LIMIT.set(u64::MAX);
            (*gpu).resource[0].end = BASE + 2048 * MIB - 1;

            let pin0 = MemoryPin {
                placement: BusAddress,
                dyn_bar1_cookie: 0,
            };
            let pin1 = MemoryPin {
                placement: DynamicOffset,
                dyn_bar1_cookie: 0,
            };
            let a = Extent {
                physical: BASE,
                size: 768 * MIB,
            };
            let second = Extent {
                physical: BASE + a.size,
                size: a.size,
            };
            let mut batch = Batch {
                device: gpu,
                owner: 0xaa,
                client: 0x11,
                gpu: 3,
                total_objects: 2,
                total_size: 2 * a.size,
                allow_mmap: true,
                extents: &a,
                extent_count: 1,
                pins: &pin0,
                pin_count: 1,
            };
            // A short usercopy must cancel the fd and queue transferred pins once.
            let db = nv_rs_vram_export_create(&batch);
            assert!(!is_err(db));
            uvm_node::reply(db, false);
            assert!(!RESERVED.get());
            assert_eq!(LIVE.get(), 0);
            flush_unpins();
            assert_eq!(UNPINS.get(), 1);

            let db = nv_rs_vram_export_create(&batch);
            assert!(!is_err(db));
            uvm_node::reply(db, true);
            FILE.set(db);
            assert!(!RESERVED.get());
            let mut driver = b::Driver {
                name: c"unknown".as_ptr().cast(),
            };
            let mut client = b::device {
                driver: &raw const driver,
            };
            let importer = b::Importer {
                invalidate_mappings: Some(()),
            };
            let mut att = b::dma_buf_attachment {
                dmabuf: db,
                dev: &raw mut client,
                peer2peer: false,
                revoke: false,
                importer_ops: &importer,
            };
            assert_eq!(attach(db, &raw mut att), EOPNOTSUPP);
            att.peer2peer = true;
            assert_eq!(attach(db, &raw mut att), EOPNOTSUPP);
            DYNAMIC.set(true);
            assert_eq!(attach(db, &raw mut att), EOPNOTSUPP);
            for name in [c"amdgpu", c"mlx5_core", c"nvme"] {
                driver.name = name.as_ptr().cast();
                client.driver = &raw const driver;
                att.dev = &raw mut client;
                assert_eq!(attach(db, &raw mut att), 0);
                assert_eq!(pin(&raw mut att), EOPNOTSUPP);
            }
            DYNAMIC.set(false);
            att.revoke = true;
            TOPO.set(2);
            assert_eq!(attach(db, &raw mut att), EOPNOTSUPP);
            TOPO.set(1);
            assert_eq!(attach(db, &raw mut att), 0);
            assert_eq!(pin(&raw mut att), 0);

            let mut vma = b::vm_area_struct::default();
            vma.__bindgen_anon_1.__bindgen_anon_1.vm_end = 4096;
            vma.__bindgen_anon_2.flags.__vma_flags[0] = b::VM_SHARED;
            assert_eq!(map(&raw mut att, 0), err_ptr(EINVAL));
            assert_eq!(mmap(db, &raw mut vma), EINVAL);
            batch.extents = &second;
            batch.owner = 0xbb;
            assert_eq!(nv_rs_vram_export_append(9, 1, &batch), EINVAL);
            batch.owner = 0xaa;
            assert_eq!(nv_rs_vram_export_append(9, 0, &batch), EINVAL);
            batch.pins = &pin1;
            assert_eq!(nv_rs_vram_export_append(9, 1, &batch), EINVAL);
            batch.pins = &pin0;
            assert_eq!(nv_rs_vram_export_append(9, 1, &batch), 0);
            DMA_FAILURE.set(2);
            assert_eq!(map(&raw mut att, 0), err_ptr(EIO));
            assert_eq!(MAPS.get(), 0);
            DMA_FAILURE.set(0);
            let sg = map(&raw mut att, 0);
            assert!(!is_err(sg));
            assert_eq!((*sg).nents, 2);
            let entries = &(*sg).segments;
            assert_eq!(
                (entries[0].dma_address, entries[0].dma_length),
                (BASE, 1 << 30)
            );
            assert_eq!(
                (entries[1].dma_address, entries[1].dma_length),
                (BASE + (1 << 30), 512 << 20)
            );
            unmap(&raw mut att, sg, 0);
            assert_eq!(MAPS.get(), 0);
            vma.__bindgen_anon_2.flags.__vma_flags[0] = 0;
            assert_eq!(mmap(db, &raw mut vma), EINVAL);
            vma.__bindgen_anon_2.flags.__vma_flags[0] = 1;
            assert_eq!(mmap(db, &raw mut vma), 0);
            assert_eq!(vma.__bindgen_anon_2.flags.__vma_flags[0], 31);
            vma_close(&raw mut vma);
            b::dma_buf_put(db);
            flush_unpins();
            assert_eq!(UNPINS.get(), 3);

            // Deferred VRAM offsets are translated together on first use.
            // Gaps between extents are not visible in the CPU address space.
            let ranges = [
                Extent {
                    physical: 0,
                    size: page,
                },
                Extent {
                    physical: 4 * page,
                    size: page,
                },
            ];
            batch.total_objects = 1;
            batch.total_size = 2 * page;
            batch.extents = ranges.as_ptr();
            batch.extent_count = 2;
            batch.pins = &pin1;
            let db = nv_rs_vram_export_create(&batch);
            assert!(!is_err(db));
            att.dmabuf = db;
            let sg = map(&raw mut att, 0);
            assert!(!is_err(sg));
            assert_eq!((*sg).nents, 2);
            assert_eq!(mmap(db, &raw mut vma), 0);
            vma_open(&raw mut vma);
            assert_eq!(PLACED.get(), 1);
            unmap(&raw mut att, sg, 0);
            vma_close(&raw mut vma);
            assert_eq!(PLACED.get(), 1);
            let mut vmf = b::vm_fault {
                __bindgen_anon_1: b::Fault {
                    vma: &raw mut vma,
                    pgoff: 17,
                    address: 0,
                },
            };
            assert_eq!(fault(&raw mut vmf), 0);
            assert_eq!(PFN.get(), (BASE as usize >> 12) + 65);
            vma_close(&raw mut vma);
            assert_eq!(PLACED.get(), 0);
            assert_eq!(mmap(db, &raw mut vma), 0);
            let low = nv_rs_dmabuf_export_bar1(gpu, 0, page);
            let high = nv_rs_dmabuf_export_bar1(gpu, 4 * page, page);
            assert!(!is_err(low) && !is_err(high));
            revoke_dynamic(gpu);
            assert_eq!(fault(&raw mut vmf), b::vm_fault_reason_VM_FAULT_SIGBUS);
            assert_eq!(attach(db, &raw mut att), ENODEV);
            vma_close(&raw mut vma);
            rmapi_ioctl_native::rmapi_globals::with_node_lock(|| drop_revoked_pins(3));
            assert_eq!(PLACED.get(), 0);
            assert_eq!(UNPINS.get(), 4);
            b::dma_buf_put(db);
            revoke_above(gpu, page);
            att.dmabuf = high;
            assert_eq!(attach(high, &raw mut att), ENODEV);
            att.dmabuf = low;
            assert_eq!(attach(low, &raw mut att), 0);
            let mut removing = Removal {
                device: ptr::null_mut(),
                next: ptr::null_mut(),
            };
            nv_rs_vram_export_remove(gpu, &raw mut removing);
            assert_eq!(attach(low, &raw mut att), ENODEV);
            assert_eq!(nv_rs_dmabuf_export_bar1_fd(gpu, 0, page), ENODEV);
            assert_eq!(WAITED.get(), 3);
            nv_rs_vram_export_remove_done(&raw mut removing);
            b::dma_buf_put(low);
            b::dma_buf_put(high);
            assert_eq!(nv_rs_dmabuf_export_bar1_fd(gpu, 0, page), 9);
            b::dma_buf_put(FILE.get());
            assert_eq!(MAPS.get(), 0);
            assert!(REGISTRY.lock().live.is_null());
            lifecycle(gpu, &mut att, &mut vma);
            suspend::unregister_block_pdev(gpu);
            assert_eq!(nv_rs_dmabuf_export_bar1(gpu, 0, page), err_ptr(ENODEV));
        }
    }
    unsafe fn lifecycle(
        gpu: *mut b::pci_dev,
        att: &mut b::dma_buf_attachment,
        vma: &mut b::vm_area_struct,
    ) {
        use suspend::*;
        unsafe fn release(object: *mut c_void) {
            assert!(REGISTRY.0.try_lock().is_ok());
            unsafe { *object.cast::<usize>() += 1 };
        }
        unsafe {
            let page = P2P_PAGE_SIZE;
            let mut owner = 7;
            let mut count = 0usize;
            let object = (&raw mut count).cast();
            let resv = Box::into_raw(Box::new(b::Resv {
                lock: false,
                invalidated: false,
            }));
            assert_eq!(
                nv_rs_dmabuf_export_gem(
                    gpu,
                    BASE + 1,
                    page,
                    2,
                    object,
                    &raw mut owner,
                    resv,
                    release
                ),
                err_ptr(EINVAL)
            );
            let db =
                nv_rs_dmabuf_export_gem(gpu, BASE, page, 2, object, &raw mut owner, resv, release);
            assert!(!is_err(db));
            assert_eq!((*db).resv, resv);
            assert_eq!(nv_rs_dmabuf_import_gem(db, &raw mut owner), object);
            assert!(nv_rs_dmabuf_import_gem(db, &raw mut b::__this_module).is_null());
            att.dmabuf = db;
            assert_eq!(attach(db, att), 0);
            let mut fault_data = b::vm_fault {
                __bindgen_anon_1: b::Fault {
                    vma,
                    pgoff: 0,
                    address: 0,
                },
            };
            assert_eq!(mmap(db, vma), 0);
            let sg = map(att, 0);
            assert!(!is_err(sg));
            unmap(att, sg, 0);
            let pm = block_pdev_pm(gpu);
            assert_eq!(attach(db, att), ENODEV);
            assert_eq!(map(att, 0), err_ptr(ENODEV));
            assert_eq!(fault(&mut fault_data), 0);
            (*resv).lock = true;
            assert_eq!(quiesce_pdev_bounded(gpu, 3, false), Err(-16));
            assert!(!(*resv).invalidated);
            assert_eq!((*(*db).file).refs, 1);
            (*resv).lock = false;
            assert!(quiesce_pdev_bounded(gpu, 100, false).is_ok());
            assert_eq!(*(*(*db).file).f_mapping, 0);
            assert!(commit_pdev_suspend_bounded(gpu, 100).is_ok());
            assert_eq!(*(*(*db).file).f_mapping, 1);
            assert_eq!(fault(&mut fault_data), b::vm_fault_reason_VM_FAULT_SIGBUS);
            let newer = block_pdev_pm(gpu);
            restore_pdev_bounded(gpu, 100, pm);
            assert_eq!(attach(db, att), ENODEV);
            block_pdev_reason(gpu, BLOCK_AER, true);
            restore_pdev_bounded(gpu, 100, newer);
            assert_eq!(fault(&mut fault_data), b::vm_fault_reason_VM_FAULT_SIGBUS);
            restore_aer_pdev(gpu);
            assert_eq!(fault(&mut fault_data), 0);

            let (rt, was_held) = block_pdev_runtime(gpu);
            assert!(!was_held);
            mark_runtime_committed(gpu, rt);
            let (current, held) = block_pdev_runtime(gpu);
            assert!(held);
            rollback_runtime_bounded(gpu, 100, current);
            restore_runtime_bounded(gpu, 100, rt);
            assert_eq!(attach(db, att), ENODEV);
            assert_eq!(fault(&mut fault_data), 0);
            restore_runtime_bounded(gpu, 100, current);
            assert_eq!(attach(db, att), 0);
            vma_close(vma);
            nv_rs_dmabuf_revoke_gem(gpu);
            assert!(nv_rs_dmabuf_import_gem(db, &raw mut owner).is_null());
            assert_eq!(attach(db, att), ENODEV);
            assert_eq!(count, 0);
            b::dma_buf_put(db);
            assert_eq!(count, 1);

            // More than one worker batch. A later publication must not be
            // included in the asynchronous disconnect snapshot.
            let before: [_; 33] = std::array::from_fn(|_| nv_rs_dmabuf_export_bar1(gpu, 0, page));
            assert!(before.iter().all(|&buf| !is_err(buf)));
            let old = before[0];
            invalidate_pdev_nowait(gpu);
            att.dmabuf = old;
            assert_eq!(attach(old, att), ENODEV);
            let fresh = nv_rs_dmabuf_export_bar1(gpu, 0, page);
            assert!(!is_err(fresh));
            att.dmabuf = fresh;
            flush();
            assert!(revoked(old));
            assert_eq!(attach(fresh, att), 0);
            assert_eq!(*(*(*fresh).file).f_mapping, 0);
            for buf in before {
                assert!(revoked(buf));
                assert_eq!((*(*buf).file).refs, 1);
                b::dma_buf_put(buf);
            }
            b::dma_buf_put(fresh);
        }
    }
}
fn main() {
    let mut gpu = b::pci_dev {
        resource: [b::Bar {
            start: BASE,
            end: BASE + MIB - 1,
        }],
        refs: 1,
    };
    vram::checks(&raw mut gpu);
    assert_eq!(
        (ALLOCS.get(), LIVE.get(), POWER.get(), gpu.refs),
        (0, 0, 0, 1)
    );
}
