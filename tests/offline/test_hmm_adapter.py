# SPDX-License-Identifier: MIT
"""Exercise native fault resolution, migration and DMA lifetime with a mock Linux MM.

The Rust adapter shares its notifier, eviction and feature-mask coverage with
test_uvm_hmm_{end_invalidate,eviction,module_config}. This fixture supplies no
GPU and never dereferences the synthetic PFN, PCI or DMA address tokens.
"""
import unittest

from native_fixture import KERNEL, function, run_rust_case


HMM = (KERNEL / "nvidia/uvm_hmm.rs").read_text()
DEVICE = (KERNEL / "nvidia/uvm_device_native.rs").read_text()
POLICY = KERNEL.parent / "src/nvidia/src/uvm/hmm_migration.rs"

COMMON = r"""
#![allow(dead_code, non_camel_case_types, non_upper_case_globals, unused_unsafe, unused_imports, unused_variables)]
extern crate self as kernel;
use std::{cell::UnsafeCell, ffi::{c_void, c_ulong}, ptr};
mod page { pub const PAGE_SIZE: usize = 4096; }
mod mm { pub mod virt { pub(crate) use crate::VmaRef; } }
use hm::PAGE;

static FOPS: u8 = 0;
struct File { f_op: *const u8 }
#[derive(Default)]
struct Chain { next: *mut Chain, prev: *mut Chain }
#[derive(Default)]
struct UserFault { ctx: *mut () }
#[derive(Default)]
struct Vma {
    vm_file: *mut File, vm_ops: *mut (), vm_userfaultfd_ctx: UserFault,
    anon_vma: *mut linux::anon_vma, anon_vma_chain: Chain,
}
#[derive(Default)]
struct VmaRef { raw: UnsafeCell<Vma>, flags: u64 }
impl VmaRef {
    fn flags(&self) -> u64 { self.flags }
    fn as_ptr(&self) -> *mut Vma { self.raw.get() }
    fn start(&self) -> usize { 0x1000 }
    fn end(&self) -> usize { 0x4000 }
}
mod flags {
    pub const VM_READ: u64 = 1;
    pub const VM_WRITE: u64 = 2;
    pub const VM_IO: u64 = 4;
    pub const VM_DONTEXPAND: u64 = 8;
    pub const VM_PFNMAP: u64 = 16;
    pub const VM_MIXEDMAP: u64 = 32;
    pub const VM_HUGETLB: u64 = 64;
    pub const VM_SHARED: u64 = 128;
    pub const EFAULT: i32 = 14;
    pub const EBUSY: i32 = 16;
    pub const EINVAL: i32 = 22;
    pub const ENOMEM: i32 = 12;
    pub const EIO: i32 = 5;
    pub const ENODEV: i32 = 19;
    pub const EOPNOTSUPP: i32 = 95;
}
""" + f'#[path = "{POLICY}"] mod hm;\n'


RESOLVE = r"""
mod b { pub use crate::flags::*; }
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering::*};
static BUSY: AtomicBool = AtomicBool::new(false);
static LOCKED: AtomicBool = AtomicBool::new(false);
static MM_LOCK: AtomicBool = AtomicBool::new(false);
static CODE: AtomicI32 = AtomicI32::new(0);
static PFN: AtomicU64 = AtomicU64::new(0);
static REQUESTED: AtomicU64 = AtomicU64::new(0);
static DMA_FAIL: AtomicBool = AtomicBool::new(false);
static MM: u8 = 0;
struct MmWithUser { vma: VmaRef }
struct Read<'a>(&'a VmaRef);
impl MmWithUser {
    fn as_raw(&self) -> *const u8 { &raw const MM }
    fn mmap_read_trylock(&self) -> Option<Read<'_>> {
        if BUSY.load(Relaxed) { return None; }
        assert!(!MM_LOCK.swap(true, Relaxed)); Some(Read(&self.vma))
    }
}
impl Read<'_> {
    fn vma_lookup(&self, page: usize) -> Option<&VmaRef> {
        (self.0.start()..self.0.end()).contains(&page).then_some(self.0)
    }
}
impl Drop for Read<'_> { fn drop(&mut self) { assert!(MM_LOCK.swap(false, Relaxed)); } }
mod linux {
    use super::*;
    pub struct anon_vma { pub num_children: usize }
    pub const hmm_pfn_flags_HMM_PFN_ERROR: u64 = 1 << 63;
    pub const hmm_pfn_flags_HMM_PFN_VALID: u64 = 1 << 62;
    pub const hmm_pfn_flags_HMM_PFN_WRITE: u64 = 1 << 61;
    pub const hmm_pfn_flags_HMM_PFN_FLAGS: u64 = 7 << 61;
    pub const hmm_pfn_flags_HMM_PFN_REQ_FAULT: u64 = 1;
    pub const hmm_pfn_flags_HMM_PFN_REQ_WRITE: u64 = 2;
    pub struct hmm_range {
        pub notifier: *mut Notifier, pub notifier_seq: u64, pub start: u64, pub end: u64,
        pub hmm_pfns: *mut u64, pub default_flags: u64, pub pfn_flags_mask: u64,
        pub dev_private_owner: *mut (),
    }
    pub unsafe fn hmm_range_fault(r: &mut hmm_range) -> i32 {
        assert!(MM_LOCK.load(Relaxed) && !LOCKED.load(Relaxed));
        assert_eq!((r.start, r.end, r.notifier_seq), (0x1000, 0x2000, 17));
        REQUESTED.store(r.default_flags, Relaxed);
        // SAFETY: resolve supplies one exclusive PFN word.
        unsafe { r.hmm_pfns.write(PFN.load(Relaxed)) };
        CODE.load(Relaxed)
    }
}
struct Notifier { mm: *const u8, invalidate_seq: u64 }
struct State { drain: hm::Drain, invalidating: usize }
struct Block { start: u64, end: u64, notifier: UnsafeCell<Notifier>, state: State }
impl Block {
    fn locked<T>(&self, run: impl FnOnce(&State) -> T) -> T {
        assert!(!LOCKED.swap(true, Relaxed));
        let result = run(&self.state);
        assert!(LOCKED.swap(false, Relaxed)); result
    }
}
#[derive(Clone, Copy)]
struct Request { page: u64, gpu: u32, write: bool }
impl Request { fn key(self) -> Self { self } fn write(self) -> bool { self.write } }
struct SystemPageRef;
impl SystemPageRef {
    fn acquire(physical: u64) -> Result<Self, ()> {
        assert!(MM_LOCK.load(Relaxed) && LOCKED.load(Relaxed));
        assert_eq!(physical, 0x42000); Ok(Self)
    }
}
struct PinnedSystemRoot;
impl PinnedSystemRoot {
    fn map(gpu: u32, _: SystemPageRef) -> Result<Self, ()> {
        assert!(!MM_LOCK.load(Relaxed) && !LOCKED.load(Relaxed));
        assert_eq!(gpu, 3);
        if DMA_FAIL.load(Relaxed) { Err(()) } else { Ok(Self) }
    }
}
mod pagemap {
    pub fn owner() -> *mut () { std::ptr::dangling_mut() }
    pub unsafe fn pin_local(frame: u64, _: super::Request) -> Result<Option<u64>, i32> {
        assert!(super::LOCKED.load(super::Relaxed));
        Ok((frame == 0x73).then_some(frame))
    }
}
enum PagePin { System(SystemPageRef), #[cfg(nv_rs_folio_pgmap)] Local(u64) }
enum Backing { System(PinnedSystemRoot), #[cfg(nv_rs_folio_pgmap)] Local(u64) }
struct Resident { frame: u64, backing: Backing }
struct Pending { request: Request, seq: u64, writable: bool, page: Resident }
struct Interval<T> { block: Block, _marker: std::marker::PhantomData<T> }
mod wrapper { pub mod adapter {
    use crate::*;
    impl Interval<Resident> {
        fn begin(&self) -> u64 { 17 }
        // RESOLVE
    }
}}
fn main() {
    use linux::{hmm_pfn_flags_HMM_PFN_VALID as VALID, hmm_pfn_flags_HMM_PFN_WRITE as WRITE,
                hmm_pfn_flags_HMM_PFN_ERROR as ERROR};
    let mut mm = MmWithUser { vma: VmaRef::default() };
    let mut interval = Interval::<Resident> {
        block: Block {
            start: 0x1000, end: 0x5000,
            notifier: UnsafeCell::new(Notifier { mm: mm.as_raw(), invalidate_seq: 17 }),
            state: State { invalidating: 0, drain: hm::Drain::default() },
        },
        _marker: std::marker::PhantomData,
    };
    let read = Request { gpu: 3, page: 0x1000, write: false };
    let write = Request { write: true, ..read };
    macro_rules! resolve { ($r:expr) => { interval.resolve(&mm, $r, true) }; }
    macro_rules! error { ($r:expr, $e:expr) => { assert_eq!(resolve!($r).err(), Some($e)) }; }
    for page in [0, 0x1001, 0x5000, u64::MAX] { error!(Request { page, ..read }, -22); }
    error!(Request { page: 0x4000, ..read }, -14);
    BUSY.store(true, Relaxed); error!(read, -16); BUSY.store(false, Relaxed);
    for flags in [0, b::VM_READ | b::VM_IO, b::VM_READ | b::VM_PFNMAP] {
        mm.vma.flags = flags;
        error!(read, -14);
    }
    mm.vma.flags = b::VM_READ;
    error!(write, -14);
    let mut file = File { f_op: &raw const FOPS };
    mm.vma.raw.get_mut().vm_file = &raw mut file;
    error!(read, -14);
    mm.vma.raw.get_mut().vm_file = ptr::null_mut();
    mm.vma.raw.get_mut().vm_userfaultfd_ctx.ctx = ptr::dangling_mut();
    error!(read, -14);
    mm.vma.raw.get_mut().vm_userfaultfd_ctx.ctx = ptr::null_mut();
    assert_eq!(REQUESTED.load(Relaxed), 0);
    CODE.store(-11, Relaxed); error!(read, -11); CODE.store(0, Relaxed);
    for bad in [0, VALID | ERROR, VALID | (1 << 60)] {
        PFN.store(bad, Relaxed); error!(read, -14);
    }
    PFN.store(VALID | WRITE | 0x42, Relaxed);
    let p = resolve!(read).unwrap();
    assert_eq!((p.seq, p.page.frame, p.writable, REQUESTED.load(Relaxed)), (17, 0x42, false, 1));
    mm.vma.flags |= b::VM_WRITE;
    assert!(resolve!(write).unwrap().writable);
    assert_eq!(REQUESTED.load(Relaxed), 3);
    PFN.store(VALID | 0x42, Relaxed); error!(write, -14);
    interval.block.state.invalidating = 1; error!(read, -16);
    interval.block.state.invalidating = 0;
    interval.block.notifier.get_mut().invalidate_seq = 18; error!(read, -16);
    interval.block.notifier.get_mut().invalidate_seq = 17;
    DMA_FAIL.store(true, Relaxed); error!(read, -5);
    #[cfg(nv_rs_folio_pgmap)] {
        PFN.store(VALID | 0x73, Relaxed);
        assert!(matches!(resolve!(read).unwrap().page.backing, Backing::Local(0x73)));
    }
    assert!(!MM_LOCK.load(Relaxed) && !LOCKED.load(Relaxed));
}
"""


class HmmAdapterHostTests(unittest.TestCase):
    def test_resolve_permissions_notifier_sequence_and_dma(self):
        resolve = "pub(crate) " + function(HMM, "resolve", "        ")
        for flags in [("CONFIG_USERFAULTFD",), ("CONFIG_USERFAULTFD", "nv_rs_folio_pgmap")]:
            with self.subTest(cfg=flags):
                run_rust_case(COMMON + RESOLVE.replace("// RESOLVE", resolve), "hmm_resolve", cfg=flags)

    def test_migration_needs_folio_support_and_opt_in(self):
        source = DEVICE[DEVICE.index("static mut UVM_HMM_MIGRATION:"):DEVICE.index(
            "#[used(compiler)]", DEVICE.index("static mut UVM_HMM_MIGRATION:"))]
        for flags in [(), ("nv_rs_folio_pgmap",)]:
            run_rust_case(source + """
fn main() {
    assert!(!hmm_migration_enabled());
    // SAFETY: Single-threaded module initialization precedes any readers.
    unsafe { UVM_HMM_MIGRATION = true };
    assert_eq!(hmm_migration_enabled(), cfg!(nv_rs_folio_pgmap));
}
""", "hmm_opt_in", cfg=flags)

    def test_slots_are_reusable_only_after_folio_release(self):
        # Only mock the RM allocation and kernel Vec/Arc constructors.
        # Exercise the real Allocation methods and Slot destructor.
        slots = HMM[HMM.index("    pub(crate) struct Allocation {"):HMM.index("    impl Allocation {")]
        methods = HMM[HMM.index("        pub(crate) fn instance(&self)"):HMM.index("    struct Setup(")]
        run_rust_case(COMMON + r"""
pub use std::sync;
use sync::{Arc, atomic::{AtomicU64, Ordering}};
use hm::ROOT;
type KVVec<T> = Vec<T>;
static DRAINS: AtomicU64 = AtomicU64::new(0);
static FREES: AtomicU64 = AtomicU64::new(0);
struct RmapiGuard;
mod workers {
    pub fn schedule_deferred_drain() { super::DRAINS.fetch_add(1, super::Ordering::Relaxed); }
}
mod rmapi_node {
    #[derive(Clone, Copy)]
    pub struct HmmGpu(pub u32);
    pub unsafe fn hmm_vram_root_free(gpu: HmmGpu, handle: u32) {
        assert_eq!((gpu.0, handle), (7, 13));
        super::FREES.fetch_add(1, super::Ordering::Relaxed);
    }
}
mod linux { pub struct anon_vma; }
mod wrapper { pub mod adapter {
    use crate::*;
""" + slots + "impl Allocation {\n" + methods + r"""
    pub fn run() {
        let mut root = Allocation {
            gpu: rmapi_node::HmmGpu(7), mm: 5,
            pages: Arc::new(hm::Root::new(ROOT, 13, 2 * ROOT).unwrap()),
            addresses: Arc::new((0..hm::PAGES).map(|_| AtomicU64::new(0)).collect()),
        };
        let mut pages = Vec::new();
        for n in 0..hm::PAGES {
            let va = (n as u64 + 1) * PAGE;
            let slot = root.reserve(va).unwrap();
            assert_eq!(slot.offset(), ROOT + n as u64 * PAGE);
            assert_eq!(root.address(slot.offset()).load(Ordering::Acquire), va);
            pages.push(slot);
        }
        assert!(root.reserve(0x123000).is_none());
        assert!(root.pages.resident().next().is_none());
        let recycled = pages[64].offset();
        assert!(root.pages.publish(recycled));
        assert_eq!(root.pages.resident().collect::<Vec<_>>(), [recycled]);
        let mut root = root.try_free(&RmapiGuard).err().unwrap();
        drop(pages.swap_remove(64));
        let slot = root.reserve(0xabc000).unwrap();
        assert_eq!(slot.offset(), recycled);
        assert_eq!(root.address(recycled).load(Ordering::Acquire), 0xabc000);
        assert!(root.pages.resident().next().is_none());
        drop(pages);
        assert_eq!(DRAINS.load(Ordering::Relaxed), 0);
        drop(slot);
        assert_eq!(DRAINS.load(Ordering::Relaxed), 1);
        assert_eq!(FREES.load(Ordering::Relaxed), 0);
        assert!(root.try_free(&RmapiGuard).is_ok());
        assert_eq!(FREES.load(Ordering::Relaxed), 1);
    }
}}
fn main() { wrapper::adapter::run(); }
""", "hmm_root_reuse")

    def test_private_page_isolation_dma_rollback_and_quarantine(self):
        source = HMM[HMM.index("    struct Setup(linux::migrate_vma);"):HMM.index("    pub(crate) mod pagemap {")]
        source = source[:source.rindex("    #[cfg(nv_rs_folio_pgmap)]")]
        run_rust_case(COMMON + MIGRATION.replace("// ADAPTER", source), "hmm_migrate",
                      cfg=("CONFIG_USERFAULTFD", "nv_rs_folio_pgmap"))


MIGRATION = r"""
use std::{cell::Cell, sync::{Mutex, atomic::Ordering}};
use hm::{Transfer, Outcome, CopyError};
#[derive(PartialEq, Clone, Copy, Debug)]
enum Case {
    Device, Ram, Zero, Declined, SetupError, NoSource, Alias, FailedRetire,
    Stale, Dead, Busy, Oom, DmaError, Bounce, Rejected, Timeout,
}
thread_local! { static CASE: Cell<Case> = const { Cell::new(Case::Device) }; }
fn case() -> Case { CASE.get() }
static LOG: Mutex<Vec<&str>> = Mutex::new(Vec::new());
fn log(action: &'static str) { LOG.lock().unwrap().push(action); }
fn expect(sequence: &[&str]) { assert_eq!(LOG.lock().unwrap().drain(..).collect::<Vec<_>>(), sequence, "{:?}", case()); }
const GFP_KERNEL_ACCOUNT: u32 = 0;

struct Storage<T>(std::marker::PhantomData<T>);
struct KBox<T>(Box<T>);
impl<T> KBox<T> {
    fn new_uninit(_: u32) -> Result<Storage<T>, ()> {
        if case() == Case::Oom { Err(()) } else { Ok(Storage(std::marker::PhantomData)) }
    }
    fn into_inner(Self(value): Self) -> T { *value }
    fn into_raw(Self(value): Self) -> *mut T { Box::into_raw(value) }
    unsafe fn from_raw(raw: *mut T) -> Self {
        // SAFETY: The adapter removes each quarantined box from HELD once.
        Self(unsafe { Box::from_raw(raw) })
    }
}
impl<T> Storage<T> { fn write(self, value: T) -> KBox<T> { KBox(Box::new(value)) } }
impl<T> std::ops::Deref for KBox<T> { type Target = T; fn deref(&self) -> &T { &self.0 } }
impl<T> std::ops::DerefMut for KBox<T> { fn deref_mut(&mut self) -> &mut T { &mut self.0 } }
struct RmapiGuard;
impl RmapiGuard { fn try_lock() -> Option<Self> { (case() != Case::Busy).then_some(Self) } }
struct UvmGuard;
impl UvmGuard { fn try_lock() -> Option<Self> { Some(Self) } }

mod b {
    use super::*;
    pub use flags::*;
    pub type dma_addr_t = u64;
    pub const PAGE_SHIFT: u32 = 12;
    pub struct page;
    pub struct device;
    pub struct release_pages_arg { pub pages: *mut *mut page }
    #[derive(Clone, Copy)]
    pub enum dma_data_direction { DMA_BIDIRECTIONAL }
    pub unsafe fn release_pages(arg: release_pages_arg, count: u32) {
        assert_eq!(count, 1);
        // SAFETY: put() provides an initialized, live word for this call.
        match unsafe { *arg.pages }.addr() {
            1 => log("put-src"), 2 => log("put-dst"), _ => panic!(),
        }
    }
    pub unsafe fn unlock_page(_: *mut page) { log("unlock"); }
    pub unsafe fn get_device(_: *mut device) { log("get-dev"); }
    pub unsafe fn put_device(_: *mut device) { log("put-dev"); }
    pub unsafe fn dma_map_page_attrs(_: *mut device, p: *mut page, off: usize, bytes: usize,
                                     _: dma_data_direction, _: u32) -> u64 {
        assert_eq!((off, bytes), (0, 4096));
        assert_eq!(p.addr(), if case() == Case::Ram { 2 } else { 1 });
        log("map");
        if case() == Case::DmaError { u64::MAX } else { 0x8000 }
    }
    pub unsafe fn dma_unmap_page_attrs(_: *mut device, dma: u64, bytes: usize,
                                       _: dma_data_direction, _: u32) {
        assert_eq!((dma, bytes), (0x8000, 4096)); log("unmap");
    }
}
mod uvm_page_native {
    pub mod page_layout { pub fn physical(page: *mut super::super::b::page) -> u64 { (page.addr() as u64) << 12 } }
    pub unsafe fn get_page_reference(_: *mut super::b::page) { super::log("get-src"); }
}
mod rmapi_ioctl_native { pub mod rmapi_host_dma {
    use crate::*;
    pub unsafe fn address_needs_sync(_: *mut b::device, _: u64, _: *mut b::page) -> bool { case() == Case::Bounce }
}}
mod ga10x {
    use super::*;
    pub struct Mem;
    impl Mem { pub fn hw_gone(&self) -> bool { case() == Case::Dead } }
    pub struct Gpu { pub pci: *mut c_void, pub mem: Mem }
    pub fn get_hmm(id: u32) -> Option<Gpu> {
        assert_eq!(id, 7); Some(Gpu { pci: ptr::dangling_mut(), mem: Mem })
    }
}
mod rmapi_node {
    use super::*;
    #[derive(Clone, Copy)]
    pub struct HmmGpu { pub id: u32 }
    pub unsafe fn hmm_instance_live(_: HmmGpu) -> bool { case() != Case::Stale }
}
mod uvm_kchan {
    use super::*;
    pub unsafe fn migrate_page(gpu: u32, transfer: Transfer) -> Result<(), CopyError> {
        assert_eq!(gpu, 7);
        assert_eq!(transfer, match case() {
            Case::Ram => Transfer::ToRam { vram: 0x1000, dma: 0x8000 },
            Case::Zero => Transfer::Zero { vram: 0x1000 },
            _ => Transfer::ToDevice { dma: 0x8000, vram: 0x1000 },
        });
        log("copy");
        match case() {
            Case::Rejected => Err(CopyError::Rejected(-5)),
            Case::Timeout => Err(CopyError::Unconfirmed),
            _ => Ok(()),
        }
    }
}
mod pagemap {
    use super::*;
    pub enum State { Active }
    pub fn state(_: u64, _: rmapi_node::HmmGpu) -> Option<State> { Some(State::Active) }
    pub unsafe fn publish(_: *mut b::page) { log("publish"); }
    pub fn stopped(_: u32) {}
}
mod linux {
    use super::*;
    pub const MIGRATE_PFN_VALID: u64 = 1;
    pub const MIGRATE_PFN_MIGRATE: u64 = 2;
    pub const MIGRATE_PFN_SHIFT: u32 = 8;
    pub struct anon_vma { pub num_children: usize }
    pub struct migrate_vma {
        pub vma: *mut Vma, pub start: u64, pub end: u64, pub src: *mut u64, pub dst: *mut u64,
        pub pgmap_owner: *mut c_void, pub fault_page: *mut b::page, pub flags: u32,
    }
    pub unsafe fn migrate_vma_setup(args: &mut migrate_vma) -> i32 {
        assert_eq!((args.start, args.end), (0x1000, 0x2000));
        assert_eq!(args.flags, if case() == Case::Ram { 2 } else { 1 });
        log("setup");
        if case() == Case::SetupError { return -11; }
        // SAFETY: migrate_one owns both PFN words until finalization.
        unsafe { args.src.write(match case() { Case::Zero => 2, Case::NoSource => 0, _ => 0x103 }) };
        0
    }
    pub unsafe fn migrate_vma_pages(args: &mut migrate_vma) {
        log("install");
        // SAFETY: The setup guard pins both PFN words.
        unsafe {
            assert_eq!(args.dst.read(), 0x201);
            if case() == Case::Declined { *args.src &= !MIGRATE_PFN_MIGRATE; }
        }
    }
    pub unsafe fn migrate_vma_finalize(_: &mut migrate_vma) { log("finalize"); }
}
mod wrapper { pub mod adapter {
    use crate::*;
    // ADAPTER

    pub fn run() {
        let mut vma = VmaRef::default();
        for flag in [b::VM_IO, b::VM_DONTEXPAND, b::VM_PFNMAP, b::VM_MIXEDMAP, b::VM_HUGETLB, b::VM_SHARED] {
            vma.flags = flag;
            assert!(!may_move_to_device(&vma));
        }
        vma.flags = b::VM_READ | b::VM_WRITE;
        assert!(may_move_to_device(&vma));
        vma.raw.get_mut().vm_ops = ptr::dangling_mut();
        assert!(!may_move_to_device(&vma));
        vma.raw.get_mut().vm_ops = ptr::null_mut();
        vma.raw.get_mut().vm_userfaultfd_ctx.ctx = ptr::dangling_mut();
        assert!(!may_move_to_device(&vma));
        vma.raw.get_mut().vm_userfaultfd_ctx.ctx = ptr::null_mut();
        let mut anon = linux::anon_vma { num_children: 2 };
        let raw = vma.raw.get_mut();
        raw.anon_vma = &raw mut anon;
        raw.anon_vma_chain.next = ptr::dangling_mut();
        raw.anon_vma_chain.prev = raw.anon_vma_chain.next;
        assert!(!may_move_to_device(&vma));
        anon.num_children = 1;
        assert_eq!(anon.num_children, 1);
        assert!(may_move_to_device(&vma));
        vma.raw.get_mut().anon_vma_chain.prev = ptr::null_mut();
        assert!(!may_move_to_device(&vma));
        vma.raw.get_mut().anon_vma = ptr::null_mut();

        let gpu = rmapi_node::HmmGpu { id: 7 };
        let src = ptr::without_provenance_mut::<b::page>(1);
        let dst = ptr::without_provenance_mut::<b::page>(2);
        let run = |scenario, address| {
            CASE.set(scenario);
            let fault = if scenario == Case::Ram { src } else { ptr::null_mut() };
            // SAFETY: One simulated MM, exclusive isolation, and a synchronous mock copy.
            // PFNs are opaque tokens. Only the local setup words are dereferenced.
            unsafe {
                migrate_one(&vma, address, gpu, ptr::dangling_mut(), fault, |frame| {
                    assert_eq!(frame, if scenario == Case::Zero { None } else { Some(1) });
                    Some(Endpoints {
                        pci: ptr::dangling_mut(), dev: ptr::dangling_mut(),
                        source: if frame.is_some() { src } else { ptr::null_mut() },
                        destination: if scenario == Case::Alias { src } else { dst }, vram: 0x1000,
                    })
                }, || { log("retire"); scenario != Case::FailedRetire })
            }
        };
        for addr in [0, 0x1001, 0x4000] { assert_eq!(run(Case::Device, addr), Err(-22)); }
        expect(&[]);
        for (scenario, result, sequence) in [
            (Case::Device, Ok(Outcome::Moved), &["setup","map","retire","copy","unmap","install","publish","finalize"][..]),
            (Case::Ram, Ok(Outcome::Moved), &["setup","map","retire","copy","unmap","install","finalize"]),
            (Case::Zero, Ok(Outcome::Moved), &["setup","retire","copy","install","publish","finalize"]),
            (Case::Declined, Ok(Outcome::Retry), &["setup","map","retire","copy","unmap","install","finalize"]),
            (Case::SetupError, Err(-11), &["setup"]),
            (Case::NoSource, Ok(Outcome::Retry), &["setup","finalize"]),
            (Case::Alias, Err(-22), &["setup","unlock","put-src","finalize"]),
            (Case::Busy, Ok(Outcome::Retry), &["setup","unlock","put-dst","finalize"]),
            (Case::Stale, Ok(Outcome::Retry), &["setup","unlock","put-dst","finalize"]),
            (Case::Dead, Ok(Outcome::Retry), &["setup","unlock","put-dst","finalize"]),
            (Case::Oom, Err(-12), &["setup","unlock","put-dst","finalize"]),
            (Case::DmaError, Err(-5), &["setup","map","unlock","put-dst","finalize"]),
            (Case::Bounce, Err(-95), &["setup","map","unmap","unlock","put-dst","finalize"]),
            (Case::FailedRetire, Ok(Outcome::Retry), &["setup","map","retire","unmap","unlock","put-dst","finalize"]),
            (Case::Rejected, Ok(Outcome::Rejected(-5)), &["setup","map","retire","copy","unmap","unlock","put-dst","finalize"]),
            (Case::Timeout, Ok(Outcome::Held), &["setup","map","retire","copy","get-src","get-dev","unlock","finalize"]),
        ] {
            assert_eq!(run(scenario, 0x1000), result, "{scenario:?}");
            expect(sequence);
        }
        let rm = RmapiGuard;
        assert!(Reservation::holds(&rm, src) && Reservation::holds(&rm, dst));
        // SAFETY: Single-threaded removal holds the RM guard and DMA has stopped.
        unsafe { quiesced(9) };
        expect(&[]);
        assert!(Reservation::holds(&rm, src));
        // SAFETY: As above, now stopping the owning GPU.
        unsafe { quiesced(7); quiesced(7); }
        assert!(!Reservation::holds(&rm, src) && !Reservation::holds(&rm, dst));
        expect(&["unmap","put-dev","put-src","put-dst"]);
    }
}}
fn main() { wrapper::adapter::run(); }
"""
