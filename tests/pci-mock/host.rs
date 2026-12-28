// SPDX-License-Identifier: MIT

//! Linux PCI, DMA mask, and MMIO model used by the native adapter fixtures.

use crate::native;
use core::{
    cell::{RefCell, UnsafeCell},
    ffi::c_void,
    mem::MaybeUninit,
    ptr,
};
use std::{
    alloc::{alloc_zeroed, dealloc, Layout},
    collections::HashMap,
    sync::{Mutex, MutexGuard},
};

type Raw = *mut c_void;

pub(crate) struct Opaque<T>(UnsafeCell<MaybeUninit<T>>);

impl<T> Opaque<T> {
    pub const fn uninit() -> Self {
        Self(UnsafeCell::new(MaybeUninit::uninit()))
    }
    pub fn get(&self) -> *mut T {
        self.0.get().cast()
    }
    pub fn cast_into(raw: *const Self) -> *mut T {
        raw.cast_mut().cast()
    }
}

const MMIO_BYTES: usize = 0x10b000;

pub(crate) struct Model {
    pub fail_at: u8,
    pub lookup: *mut bindings::pci_dev,
    pub queries: u32,
    pub gets: u32,
    pub puts: u32,
    pub config_reads: u32,
    pub config_error: i32,
    pub config: [u32; 1024],
    pub mmio: Box<[u32]>,
    pub reads: u32,
    pub writes: u32,
    pub allocations: HashMap<usize, Layout>,
    pub module_refs: usize,
    pub owner: Box<bindings::pci_dev>,
    target: Box<bindings::pci_dev>,
    falcon_owner: Raw,
    frame: [u32; 11],
    runtime: [u32; 7],
    response: [u32; 4],
}

impl Model {
    fn new() -> Self {
        Self {
            fail_at: 0,
            lookup: ptr::null_mut(),
            queries: 0,
            gets: 0,
            puts: 0,
            config_reads: 0,
            config_error: 0,
            config: [0; 1024],
            mmio: vec![0; MMIO_BYTES / 4].into_boxed_slice(),
            reads: 0,
            writes: 0,
            allocations: HashMap::new(),
            module_refs: 0,
            owner: bindings::pci_dev::new(),
            target: bindings::pci_dev::new(),
            falcon_owner: ptr::null_mut(),
            frame: [0; 11],
            runtime: [0; 7],
            response: [0; 4],
        }
    }

    fn read_word(&mut self, byte: usize) -> u32 {
        self.reads += 1;
        if !self.falcon_owner.is_null()
            && matches!(
                byte,
                0x10a268 | 0x10a4cc | 0x10a4c8 | 0x10a804 | 0x10a824 | 0x10a1c4
            )
        {
            assert_ne!(unsafe { native::host_irq_locks(self.falcon_owner) } & 8, 0);
            if byte == 0x10a1c4 {
                let control = &mut self.mmio[0x10a1c0 / 4];
                assert_eq!(*control >> 16, 0x200);
                let offset = (*control & 0xffff) as usize;
                *control += 4;
                for (base, words) in [
                    (0x50, &self.runtime[..]),
                    (0x400, &self.response[..]),
                    (0x3000, &self.frame[..]),
                ] {
                    if let Some(index) = offset.checked_sub(base).filter(|i| *i < words.len() * 4) {
                        return words[index / 4];
                    }
                }
                panic!("unexpected Falcon DMEM offset {offset:#x}");
            }
        }
        self.mmio[byte / 4]
    }
}

thread_local! {
    static MODEL: RefCell<Model> = RefCell::new(Model::new());
}

pub(crate) fn model<T>(f: impl FnOnce(&mut Model) -> T) -> T {
    MODEL.with_borrow_mut(f)
}

pub(crate) fn start() -> MutexGuard<'static, ()> {
    static GUARD: Mutex<()> = Mutex::new(());
    let lock = GUARD.lock().unwrap();
    model(|s| *s = Model::new());
    unsafe extern "C" {
        fn nv_rs_pci_init_retained();
    }
    unsafe { nv_rs_pci_init_retained() };
    lock
}

#[allow(non_camel_case_types, non_upper_case_globals)]
pub(crate) mod bindings {
    use super::*;
    use core::ffi::{c_char, CStr};
    use core::sync::atomic::{AtomicI32, Ordering};

    pub const EPERM: u32 = 1;
    pub const ENOENT: u32 = 2;
    pub const EIO: u32 = 5;
    pub const EACCES: u32 = 13;
    pub const ENXIO: u32 = 6;
    pub const EAGAIN: u32 = 11;
    pub const ENOMEM: u32 = 12;
    pub const EBUSY: u32 = 16;
    pub const ENODEV: u32 = 19;
    pub const EINVAL: u32 = 22;
    pub const ENOSPC: u32 = 28;
    pub const ERANGE: u32 = 34;
    pub const EOVERFLOW: u32 = 75;
    pub const ETIMEDOUT: u32 = 110;
    pub const GFP_KERNEL: u32 = 1;
    pub const __GFP_ZERO: u32 = 2;
    pub const IORESOURCE_MEM: u32 = 0x200;
    pub const IORESOURCE_BUSY: u32 = 0x8000_0000;
    pub const IORESOURCE_MEM_64: u32 = 0x0010_0000;
    pub const IORESOURCE_UNSET: u32 = 0x20000000;
    pub const PCI_BASE_CLASS_DISPLAY: u32 = 3;
    pub const PCI_COMMAND: u32 = 4;
    pub const PCI_COMMAND_MEMORY: u32 = 2;
    pub const PCI_COMMAND_MASTER: u32 = 4;
    pub const PCI_EXP_DEVSTA: u32 = 10;
    pub const PCI_EXP_DEVSTA_TRPND: u32 = 0x20;
    pub const pci_channel_io_perm_failure: u32 = 3;
    pub const refcount_saturation_type_REFCOUNT_ADD_NOT_ZERO_OVF: u32 = 0;

    pub type mutex = bool;
    pub type raw_spinlock_t = bool;

    #[derive(Default)]
    pub struct atomic_t {
        pub counter: i32,
    }
    pub struct refcount_t {
        pub refs: atomic_t,
    }

    #[derive(Default)]
    pub struct device {
        pub mutex: mutex,
        pub dma_mask: *mut u64,
        pub stream: u64,
        pub coherent: u64,
        pub infos: u32,
        pub warnings: u32,
    }

    pub struct pci_driver {
        pub name: *const c_char,
    }
    // The driver names refer to immutable string literals for the life of the fixtures.
    unsafe impl Sync for pci_driver {}
    pub static OWN: pci_driver = pci_driver {
        name: c"nvidia_rs".as_ptr(),
    };
    pub static OTHER: pci_driver = pci_driver {
        name: c"other".as_ptr(),
    };

    #[derive(Clone, Copy, Default)]
    pub struct resource {
        pub start: u64,
        pub end: u64,
        pub flags: core::ffi::c_ulong,
        pub child: *mut resource,
    }

    pub struct pci_host_bridge;
    impl pci_host_bridge {
        pub unsafe fn preserve_config_raw(_: *const Self) -> u8 {
            unreachable!()
        }
    }

    pub struct pci_dev {
        pub driver: *const pci_driver,
        pub dev: device,
        pub vendor: u16,
        pub device: u16,
        pub class: u32,
        pub bus: Raw,
        pub resource: [resource; 4],
        pub error_state: u32,
        pub pcie_cap: u8,
        pub current_state: u32,
        pub domain: u32,
        pub bus_number: u32,
        pub devfn: u32,
        pub refs: u32,
        pub enables: u32,
        pub region: bool,
        pub mappings: u32,
        pub master: bool,
        pub master_clears: u32,
        pub saved_config_space: [u32; 16],
        pub state_saved: bool,
        pub pending: bool,
        pub command_error: i32,
        pub status_error: i32,
        pub status: u16,
    }

    impl pci_dev {
        pub unsafe fn is_physfn_raw(_: *const Self) -> u8 {
            0
        }

        pub fn set_state_saved(&mut self, value: u32) {
            self.state_saved = value != 0;
        }

        pub fn new() -> Box<Self> {
            let mut p = Box::new(Self {
                driver: &OWN,
                dev: device::default(),
                vendor: 0x10de,
                device: 0,
                class: 0x030200,
                bus: ptr::null_mut(),
                resource: [resource::default(); 4],
                error_state: 0,
                pcie_cap: 0,
                current_state: 0,
                domain: 0,
                bus_number: 0,
                devfn: 0,
                refs: 1,
                enables: 0,
                region: false,
                mappings: 0,
                master: false,
                master_clears: 0,
                saved_config_space: [0; 16],
                state_saved: false,
                pending: false,
                command_error: 0,
                status_error: 0,
                status: 0,
            });
            p.resource[0] = resource {
                start: 0x100000,
                end: 0x100000 + MMIO_BYTES as u64 - 1,
                flags: IORESOURCE_MEM.into(),
                child: ptr::null_mut(),
            };
            p.dev.dma_mask = &raw mut p.dev.stream;
            p
        }

        pub fn clean(&self) -> bool {
            self.refs == 1 && self.enables == 0 && !self.region && self.mappings == 0
        }

        pub fn raw(&mut self) -> Raw {
            ptr::from_mut(self).cast()
        }
    }

    pub static mut __this_module: u8 = 0;
    pub unsafe fn __module_get(_: *mut u8) {
        model(|s| s.module_refs += 1);
    }
    pub unsafe fn module_put(_: *mut u8) {
        model(|s| s.module_refs -= 1);
    }

    pub unsafe fn __mutex_init(lock: *mut mutex, _: *const c_char, _: *mut u8) {
        unsafe { lock.write(false) };
    }
    pub unsafe fn mutex_lock(lock: *mut mutex) {
        assert_eq!(unsafe { mutex_trylock(lock) }, 1);
    }
    pub unsafe fn mutex_trylock(lock: *mut mutex) -> i32 {
        if unsafe { *lock } {
            0
        } else {
            unsafe { lock.write(true) };
            1
        }
    }
    pub unsafe fn mutex_unlock(lock: *mut mutex) {
        assert!(unsafe { lock.replace(false) });
    }
    pub unsafe fn mutex_destroy(lock: *mut mutex) {
        assert!(!unsafe { *lock });
    }
    pub unsafe fn _raw_spin_lock_irqsave(lock: *mut raw_spinlock_t) -> core::ffi::c_ulong {
        unsafe { mutex_lock(lock) };
        1
    }
    pub unsafe fn _raw_spin_unlock_irqrestore(
        lock: *mut raw_spinlock_t,
        flags: core::ffi::c_ulong,
    ) {
        assert_eq!(flags, 1);
        unsafe { mutex_unlock(lock) };
    }

    pub unsafe fn refcount_set(raw: *mut refcount_t, count: i32) {
        unsafe { (*raw).refs.counter = count };
    }
    pub unsafe fn refcount_dec_and_test(raw: *mut refcount_t) -> bool {
        let counter = unsafe { AtomicI32::from_ptr(&raw mut (*raw).refs.counter) };
        let previous = counter.fetch_sub(1, Ordering::Relaxed);
        assert!(previous > 0);
        previous == 1
    }
    pub unsafe fn refcount_warn_saturate(_: *mut refcount_t, _: u32) {
        unreachable!()
    }

    pub unsafe fn __kmalloc_noprof(bytes: usize, _: u32) -> Raw {
        model(|s| {
            if s.fail_at == 1 {
                return ptr::null_mut();
            }
            let layout = Layout::from_size_align(bytes, 64).unwrap();
            let raw = unsafe { alloc_zeroed(layout) };
            assert!(!raw.is_null());
            assert!(s.allocations.insert(raw.addr(), layout).is_none());
            raw.cast()
        })
    }
    pub unsafe fn kfree(raw: Raw) {
        if !raw.is_null() {
            let layout = model(|s| s.allocations.remove(&raw.addr()).unwrap());
            unsafe { dealloc(raw.cast(), layout) };
        }
    }
    pub unsafe fn strcmp(lhs: *const c_char, rhs: *const c_char) -> i32 {
        i32::from(unsafe { CStr::from_ptr(lhs) != CStr::from_ptr(rhs) })
    }
    pub unsafe fn _dev_info(dev: *mut device, _: *const c_char) {
        unsafe { (*dev).infos += 1 };
    }
    pub unsafe fn _dev_warn(dev: *mut device, _: *const c_char) {
        unsafe { (*dev).warnings += 1 };
    }

    pub unsafe fn pci_dev_get(p: *mut pci_dev) -> *mut pci_dev {
        unsafe { (*p).refs += 1 };
        p
    }
    pub unsafe fn pci_dev_put(p: *mut pci_dev) {
        assert!(unsafe { (*p).refs } > 1);
        unsafe { (*p).refs -= 1 };
        model(|s| {
            if p == s.lookup {
                s.puts += 1;
            }
        });
    }
    pub unsafe fn pci_get_domain_bus_and_slot(domain: i32, bus: u32, devfn: u32) -> *mut pci_dev {
        assert!(domain >= 0 && bus <= 255 && devfn <= 255);
        model(|s| {
            s.queries += 1;
            let p = s.lookup;
            if p.is_null()
                || unsafe { ((*p).domain, (*p).bus_number, (*p).devfn) }
                    != (domain as u32, bus, devfn)
            {
                return ptr::null_mut();
            }
            s.gets += 1;
            unsafe { pci_dev_get(p) }
        })
    }
    pub unsafe fn pci_enable_device_mem(p: *mut pci_dev) -> i32 {
        if model(|s| s.fail_at == 2) {
            return -(EIO as i32);
        }
        unsafe { (*p).enables += 1 };
        0
    }
    pub unsafe fn pci_disable_device(p: *mut pci_dev) {
        unsafe { (*p).enables -= 1 };
    }
    pub unsafe fn pci_request_region(p: *mut pci_dev, bar: i32, _: *const c_char) -> i32 {
        assert_eq!(bar, 0);
        if model(|s| s.fail_at == 3) || unsafe { (*p).region } {
            return -(EBUSY as i32);
        }
        unsafe { (*p).region = true };
        0
    }
    pub unsafe fn pci_release_region(p: *mut pci_dev, bar: i32) {
        assert_eq!(bar, 0);
        assert!(unsafe { (&raw mut (*p).region).replace(false) });
    }
    pub unsafe fn pci_iomap(p: *mut pci_dev, _: i32, _: u64) -> Raw {
        unsafe { pci_iomap_range(p, 0, 0, 0) }
    }
    pub unsafe fn pci_iomap_range(p: *mut pci_dev, _: i32, offset: u64, _: u64) -> Raw {
        model(|s| {
            if s.fail_at == 4 {
                return ptr::null_mut();
            }
            unsafe { (*p).mappings += 1 };
            s.mmio
                .as_mut_ptr()
                .cast::<u8>()
                .wrapping_add(offset as usize)
                .cast()
        })
    }
    pub unsafe fn pci_iounmap(p: *mut pci_dev, _: Raw) {
        unsafe { (*p).mappings -= 1 };
    }

    #[cfg(not(target_arch = "aarch64"))]
    pub unsafe fn ioremap_wc(start: u64, bytes: usize) -> Raw {
        assert_eq!((start, bytes), (0x800000, 4096));
        model(|s| s.mmio.as_mut_ptr().cast())
    }
    #[cfg(target_arch = "aarch64")]
    pub unsafe fn pci_iomap_wc_range(_: *mut pci_dev, bar: i32, offset: u64, bytes: u64) -> Raw {
        assert_eq!((bar, offset, bytes), (1, 0, 4096));
        model(|s| s.mmio.as_mut_ptr().cast())
    }
    pub unsafe fn memset_io(_: Raw, _: core::ffi::c_int, _: usize) {
        unreachable!("the host fixture does not map BAR1 as write-combined memory")
    }
    pub unsafe fn iounmap(address: Raw) {
        assert_eq!(address, model(|s| s.mmio.as_mut_ptr().cast()));
    }

    pub unsafe fn dma_set_mask_and_coherent(d: *mut device, mask: u64) -> i32 {
        if model(|s| s.fail_at == 5) {
            return -(EIO as i32);
        }
        unsafe {
            (*d).stream = mask;
            (*d).coherent = mask;
        }
        0
    }
    pub unsafe fn dma_set_mask(d: *mut device, mask: u64) -> i32 {
        if model(|s| s.fail_at == 6) {
            return -(EIO as i32);
        }
        unsafe { (*d).stream = mask };
        0
    }
    pub unsafe fn dma_set_max_seg_size(_: *mut device, size: u32) {
        assert_eq!(size, u32::MAX);
    }
    pub unsafe fn pci_set_master(p: *mut pci_dev) {
        unsafe { (*p).master = true };
    }
    pub unsafe fn pci_clear_master(p: *mut pci_dev) {
        unsafe { (*p).master = false; (*p).master_clears += 1 };
    }
    pub unsafe fn __udelay(_: u64) {}
    pub unsafe fn pci_save_state(p: *mut pci_dev) -> i32 {
        unsafe {
            (*p).saved_config_space[PCI_COMMAND as usize / 4] =
                if (*p).master { PCI_COMMAND_MASTER } else { 0 };
            (*p).state_saved = true;
        }
        0
    }
    pub unsafe fn pci_read_config_word(p: *mut pci_dev, reg: i32, out: *mut u16) -> i32 {
        assert_eq!(reg, PCI_COMMAND as i32);
        unsafe {
            out.write(if (*p).master {
                PCI_COMMAND_MASTER as u16
            } else {
                0
            });
            (*p).command_error
        }
    }
    pub unsafe fn pci_read_config_dword(p: *mut pci_dev, reg: i32, out: *mut u32) -> i32 {
        model(|s| {
            assert_eq!(p, s.lookup);
            assert!((0..=0xffc).contains(&reg) && reg & 3 == 0);
            s.config_reads += 1;
            unsafe {
                out.write(if s.config_error == 0 {
                    s.config[reg as usize / 4]
                } else {
                    u32::MAX
                });
            }
            s.config_error
        })
    }
    pub unsafe fn pci_wait_for_pending_transaction(p: *mut pci_dev) -> i32 {
        i32::from(!unsafe { (*p).pending })
    }
    pub unsafe fn pcie_capability_read_word(p: *mut pci_dev, reg: i32, out: *mut u16) -> i32 {
        assert_eq!(reg, PCI_EXP_DEVSTA as i32);
        unsafe {
            out.write((*p).status);
            (*p).status_error
        }
    }

    // The ownership fixtures model no resizable apertures. The separate ReBAR
    // suite supplies its own resource assignment and rollback model.
    pub unsafe fn pci_rebar_get_possible_sizes(_: *mut pci_dev, _: i32) -> u64 {
        0
    }
    pub unsafe fn pci_rebar_bytes_to_size(_: u64) -> i32 {
        unreachable!()
    }
    pub unsafe fn pci_find_host_bridge(_: Raw) -> *mut pci_host_bridge {
        unreachable!()
    }
    pub unsafe fn pci_write_config_word(_: *mut pci_dev, _: i32, _: u16) -> i32 {
        unreachable!()
    }
    pub unsafe fn pci_release_resource(_: *mut pci_dev, _: i32) {
        unreachable!()
    }
    pub unsafe fn pci_resize_resource(_: *mut pci_dev, _: i32, _: i32) -> i32 {
        unreachable!()
    }
    pub unsafe fn pci_assign_unassigned_bus_resources(_: Raw) {
        unreachable!()
    }
    pub unsafe fn warn_with_error(_: *mut device, _: *const c_char, _: i32) {
        unreachable!()
    }

    fn offset(s: &Model, raw: Raw, width: usize) -> usize {
        let off = raw.addr().checked_sub(s.mmio.as_ptr().addr()).unwrap();
        assert!(off % width == 0 && off + width <= s.mmio.len() * 4);
        off
    }
    pub unsafe fn readl(raw: Raw) -> u32 {
        model(|s| s.read_word(offset(s, raw, 4)))
    }
    pub unsafe fn writel(value: u32, raw: Raw) {
        model(|s| {
            let i = offset(s, raw, 4) / 4;
            s.mmio[i] = value;
            s.writes += 1;
        });
    }
    pub unsafe fn writel_relaxed(value: u32, raw: Raw) {
        unsafe { writel(value, raw) };
    }
    pub unsafe fn writeq(value: u64, raw: Raw) {
        model(|s| {
            let i = offset(s, raw, 8) / 4;
            s.mmio[i] = value as u32;
            s.mmio[i + 1] = (value >> 32) as u32;
            s.writes += 1;
        });
    }
    pub unsafe fn writeq_relaxed(value: u64, raw: Raw) {
        unsafe { writeq(value, raw) };
    }
    pub unsafe fn wmb() {}
}

pub(crate) unsafe fn nv_rs_fixture_owner() -> Raw {
    model(|s| {
        assert!(s.allocations.is_empty());
        assert_eq!(s.module_refs, 0);
        *s = Model::new();
        s.target.driver = &bindings::OTHER;
        s.target.domain = i32::MAX as u32;
        s.target.bus_number = 255;
        s.target.devfn = 255;
        s.lookup = &raw mut *s.target;
        s.owner.raw()
    })
}

macro_rules! inspect {
    ($name:ident, $type:ty, $state:ident => $value:expr) => {
        pub(crate) unsafe fn $name() -> $type {
            model(|$state| $value)
        }
    };
}

inspect!(nv_rs_fixture_queries, u32, s => s.queries);
inspect!(nv_rs_fixture_balanced, bool, s => s.target.refs == 1 && s.gets == s.puts);
inspect!(nv_rs_fixture_clean, bool, s => s.allocations.is_empty() && s.owner.clean());
inspect!(nv_rs_fixture_no_access, bool, s =>
    s.reads == 0 && s.writes == 0 && s.target.clean() && !s.target.master &&
        ptr::eq(s.target.driver, &bindings::OTHER));
inspect!(nv_rs_fixture_config_reads, u32, s => s.config_reads);
inspect!(nv_rs_fixture_bus_master_enabled, bool, s => s.owner.master);
inspect!(nv_rs_fixture_bus_master_clears, u32, s => s.owner.master_clears);

pub(crate) unsafe fn nv_rs_fixture_command_read_error(error: i32) {
    model(|s| s.owner.command_error = error);
}
inspect!(nv_rs_fixture_pending, u32, s => s.mmio[0x9100 / 4]);
inspect!(nv_rs_fixture_alarm, u32, s => s.mmio[0x9420 / 4]);
inspect!(nv_rs_fixture_countdown, u32, s => s.mmio[0x9428 / 4]);
inspect!(nv_rs_fixture_reads, u32, s => s.reads);
inspect!(nv_rs_fixture_writes, u32, s => s.writes);
inspect!(nv_rs_fixture_pmu_mutex_owner, u32, s => s.mmio[0x10a5a0 / 4]);
inspect!(nv_rs_fixture_pmu_return_id, u32, s => s.mmio[0x10a48c / 4]);
inspect!(nv_rs_fixture_pmu_irq_set, u32, s => s.mmio[0x10a000 / 4]);
inspect!(nv_rs_fixture_pmu_irq_clear, u32, s => s.mmio[0x10a004 / 4]);

pub(crate) unsafe fn nv_rs_fixture_disconnect_target() {
    model(|s| s.target.error_state = bindings::pci_channel_io_perm_failure);
}

pub(crate) unsafe fn nv_rs_fixture_config(offset: u32, value: u32, error: i32) {
    assert!(offset <= 0xffc && offset & 3 == 0);
    model(|s| {
        s.config[offset as usize / 4] = value;
        s.config_error = error;
    });
}

pub(crate) unsafe fn nv_rs_fixture_set_pending(value: u32) {
    model(|s| s.mmio[0x9100 / 4] = value);
}

pub(crate) unsafe fn nv_rs_fixture_set_timer(lo: u32, hi: u32) {
    model(|s| {
        s.mmio[0x9400 / 4] = lo;
        s.mmio[0x9410 / 4] = hi;
    });
}

pub(crate) unsafe fn nv_rs_fixture_lock_state(pci: Raw) -> u32 {
    unsafe { native::host_irq_locks(pci) & 7 }
}

pub(crate) unsafe fn nv_rs_fixture_context_word(offset: usize) -> u32 {
    assert!(matches!(offset, 0x2270 | 0x2274));
    model(|s| s.mmio[offset / 4])
}

pub(crate) unsafe fn nv_rs_fixture_pmu_mutex_setup() {
    model(|s| {
        s.mmio[0x10a5a0 / 4] = 0;
        s.mmio[0x10a488 / 4] = 0x42;
        s.mmio[0x10a48c / 4] = 0xbacd0099;
    });
}

pub(crate) unsafe fn nv_rs_fixture_pmu_init_setup(pci: Raw) {
    model(|s| {
        s.falcon_owner = pci;
        for (offset, word) in [
            (0x100, 1 << 24),
            (0x10a000, 0),
            (0x10a004, 0),
            (0x10a008, 0xff),
            (0x10a018, 0x40),
            (0x10a01c, 0x40),
            (0x10a094, 0),
            (0x10a4c8, 0x3030),
            (0x10a268, 0x40),
            (0x10a4cc, 0x3000),
            (0x10a804, 0x20),
            (0x10a824, 0x20),
        ] {
            s.mmio[offset / 4] = word;
        }
        s.frame = [0x290f, 0, 0, 0, 0, 0x00300020, 0x40, 0, 0x00800400, 0, 0];
    });
}

pub(crate) unsafe fn nv_rs_fixture_pmu_reply_setup(pci: Raw, sequence: u32) {
    model(|s| {
        s.falcon_owner = pci;
        s.mmio[0x10a4c8 / 4] = 0x6c;
        s.mmio[0x10a4cc / 4] = 0x50;
        s.runtime = [0x1802, 0x040f00, 0, 0, 0, 0x100 | sequence, 0x0403];
        s.response = [0x44331002, 0x00003500, 0x12345678, 0xdeadbeef];
    });
}

pub(crate) unsafe fn nv_rs_fixture_pmu_consume_commands() {
    model(|s| s.mmio[0x10a824 / 4] = s.mmio[0x10a804 / 4]);
}

pub(crate) unsafe fn nv_rs_fixture_pmu_init_finish() -> u32 {
    model(|s| {
        assert_eq!(unsafe { native::host_irq_locks(s.falcon_owner) } & 8, 0);
        s.falcon_owner = ptr::null_mut();
        s.mmio[0x10a4cc / 4]
    })
}

#[unsafe(no_mangle)]
extern "C" fn nv_rs_clock_store_process_context() -> bool {
    true
}

#[unsafe(no_mangle)]
extern "C" fn nv_rs_clock_store_alloc(bytes: usize) -> Raw {
    unsafe { bindings::__kmalloc_noprof(bytes, bindings::GFP_KERNEL) }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn nv_rs_clock_store_free(raw: Raw) -> i32 {
    unsafe { bindings::kfree(raw) };
    0
}
