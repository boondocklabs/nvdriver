// SPDX-License-Identifier: MIT

//! Kernel platform bus, power, and VMA services for the Rust fixtures.

use core::{
    cell::RefCell,
    ffi::{c_char, c_void, CStr},
    mem::ManuallyDrop,
    ops::{Deref, DerefMut},
    ptr,
    sync::atomic::{AtomicI32, Ordering},
};

use bindings::*;

pub(super) const GFP_KERNEL: u32 = 0;

pub(super) struct KBox<T>(Box<T>);

impl<T> KBox<T> {
    pub(super) fn new(value: T, _: u32) -> Result<Self, ()> {
        let fail = with(|s| {
            if s.fail == Failure::Alloc {
                true
            } else {
                s.allocated += 1;
                false
            }
        });
        if fail {
            Err(())
        } else {
            Ok(Self(Box::new(value)))
        }
    }

    pub(super) fn into_raw(value: Self) -> *mut T {
        let value = ManuallyDrop::new(value);
        Box::into_raw(unsafe { ptr::read(&value.0) })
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
        with(|s| s.allocated -= 1);
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum Failure {
    #[default]
    None,
    Map,
    Resume,
    Prepare(usize),
    Enable(usize),
    Reset,
    Alloc,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum PowerStep {
    RuntimeEnable,
    RuntimeResume,
    Prepare(usize),
    Enable(usize),
    ResetDeassert,
    RmapiAdd,
    RmapiRemove,
    ResetAssert,
    Disable(usize),
    Unprepare(usize),
    RuntimeIdle,
    RuntimeDisable,
}

type Reader = unsafe extern "C" fn(*mut c_void, u64, *mut u32) -> i32;

pub(super) struct Listing {
    pub boot0: u32,
    pub chip: u16,
    pub irq: u32,
    pub bits: u8,
    pub bars: [u64; 4],
    pub early_boot42: u32,
    pub reader: Reader,
    pub cookie: *mut c_void,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Zap {
    pub map: usize,
    pub start: i64,
    pub len: i64,
}

#[derive(Default)]
pub(super) struct State {
    pub registered: Option<*mut platform_driver>,
    pub listing: Option<Listing>,
    pub add_error: i32,
    pub allocated: usize,
    pub fail: Failure,
    pub steps: Vec<PowerStep>,
    pub irqs: Vec<u32>,
    pub reset_gets: usize,
    pub pfns: Vec<usize>,
    pub zaps: Vec<Zap>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
}

pub(super) fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with_borrow_mut(f)
}

fn step(action: PowerStep) {
    with(|s| s.steps.push(action));
}

fn fails(failure: Failure) -> bool {
    with(|s| s.fail == failure)
}

#[allow(non_camel_case_types, non_upper_case_globals)]
pub(super) mod bindings {
    use super::*;

    pub const EIO: u32 = 5;
    pub const ENXIO: u32 = 6;
    pub const ENOMEM: u32 = 12;
    pub const ENODEV: u32 = 19;
    pub const EINVAL: u32 = 22;
    pub const ERANGE: u32 = 34;
    pub const IORESOURCE_MEM: u32 = 0x200;
    pub const RPM_GET_PUT: u32 = 4;
    pub const PAGE_SHIFT: u32 = 12;
    pub const vm_fault_reason_VM_FAULT_SIGBUS: vm_fault_t = 2;
    pub const NOPAGE: vm_fault_t = 0x100;

    pub type vm_fault_t = u32;

    #[derive(Default)]
    pub struct atomic_t {
        pub counter: i32,
    }

    #[derive(Default)]
    pub struct dev_pm_info {
        pub usage_count: atomic_t,
    }

    #[derive(Default)]
    pub struct device {
        pub driver_data: *mut c_void,
        pub pm_domain: *mut c_void,
        pub power: dev_pm_info,
        pub pm_enabled: bool,
        pub dma_mask: u64,
        pub coherent: u64,
        pub max_streaming: u8,
        pub max_coherent: u8,
    }

    #[derive(Clone, Copy, Default)]
    pub struct resource {
        pub start: u64,
        pub end: u64,
        pub present: bool,
    }

    pub struct clk {
        pub index: usize,
        pub prepared: bool,
        pub enabled: bool,
    }

    #[repr(C)]
    pub struct platform_device {
        pub dev: device,
        pub regions: [resource; 2],
        pub registers: [*mut u32; 2],
        pub irq: [i32; 2],
        pub clocks: [clk; 3],
        pub reset: bool,
    }

    pub struct of_device_id {
        pub compatible: [c_char; 128],
    }

    pub struct device_driver {
        pub name: *const c_char,
        pub of_match_table: *const of_device_id,
    }

    pub struct platform_driver {
        pub probe: Option<unsafe extern "C" fn(*mut platform_device) -> i32>,
        pub remove: Option<unsafe extern "C" fn(*mut platform_device)>,
        pub driver: device_driver,
    }

    pub static mut __this_module: u8 = 0;

    pub unsafe fn __platform_driver_register(
        driver: *mut platform_driver,
        _: *mut u8,
        name: *const c_char,
    ) -> i32 {
        assert_eq!(unsafe { CStr::from_ptr(name) }, c"nvidia_rs_gv11b");
        let d = unsafe { &(*driver).driver };
        assert_eq!(unsafe { CStr::from_ptr(d.name) }, c"nvidia_rs_gv11b");
        let ids = unsafe { core::slice::from_raw_parts(d.of_match_table, 2) };
        assert_eq!(
            unsafe { CStr::from_ptr(ids[0].compatible.as_ptr()) },
            c"nvidia,gv11b"
        );
        assert_eq!(ids[1].compatible[0], 0);
        with(|s| assert!(s.registered.replace(driver).is_none()));
        0
    }

    pub unsafe fn platform_driver_unregister(driver: *mut platform_driver) {
        with(|s| assert_eq!(s.registered.take(), Some(driver)));
    }

    pub unsafe fn platform_get_resource(
        pdev: *mut platform_device,
        flags: u32,
        index: u32,
    ) -> *mut resource {
        assert_eq!(flags, IORESOURCE_MEM);
        let region = unsafe { &raw mut (*pdev).regions[index as usize] };
        if unsafe { (*region).present } {
            region
        } else {
            ptr::null_mut()
        }
    }

    pub unsafe fn devm_ioremap_resource(d: *mut device, r: *mut resource) -> *mut c_void {
        if fails(Failure::Map) {
            return ptr::without_provenance_mut((-5isize) as usize);
        }
        let p = d.cast::<platform_device>();
        for i in 0..2 {
            if ptr::eq(r, unsafe { &raw mut (*p).regions[i] }) {
                return unsafe { (*p).registers[i].cast() };
            }
        }
        unreachable!()
    }

    pub unsafe fn readl(address: *mut c_void) -> u32 {
        unsafe { address.cast::<u32>().read_volatile() }
    }

    pub unsafe fn dma_set_mask(d: *mut device, mask: u64) -> i32 {
        if mask.count_ones() > u32::from(unsafe { (*d).max_streaming }) {
            return -5;
        }
        unsafe { (*d).dma_mask = mask };
        0
    }

    pub unsafe fn dma_set_coherent_mask(d: *mut device, mask: u64) -> i32 {
        if mask.count_ones() > u32::from(unsafe { (*d).max_coherent }) {
            return -5;
        }
        unsafe { (*d).coherent = mask };
        0
    }

    pub unsafe fn devm_clk_get_optional(d: *mut device, name: *const c_char) -> *mut clk {
        let i = match unsafe { CStr::from_ptr(name) }.to_bytes() {
            b"gpu" => 0,
            b"pwr" => 1,
            b"fuse" => 2,
            _ => unreachable!(),
        };
        unsafe { &raw mut (*d.cast::<platform_device>()).clocks[i] }
    }

    pub unsafe fn pm_runtime_enable(d: *mut device) {
        assert!(!unsafe { (*d).pm_enabled });
        unsafe { (*d).pm_enabled = true };
        step(PowerStep::RuntimeEnable);
    }

    pub unsafe fn __pm_runtime_resume(d: *mut device, flags: i32) -> i32 {
        assert_eq!(flags, RPM_GET_PUT as i32);
        assert!(unsafe { (*d).pm_enabled });
        unsafe { AtomicI32::from_ptr(&raw mut (*d).power.usage_count.counter) }
            .fetch_add(1, Ordering::Relaxed);
        step(PowerStep::RuntimeResume);
        if fails(Failure::Resume) {
            -5
        } else {
            0
        }
    }

    pub unsafe fn __pm_runtime_idle(d: *mut device, flags: i32) -> i32 {
        assert_eq!(flags, RPM_GET_PUT as i32);
        let n = unsafe { AtomicI32::from_ptr(&raw mut (*d).power.usage_count.counter) }
            .fetch_sub(1, Ordering::Relaxed);
        assert_eq!(n, 1);
        step(PowerStep::RuntimeIdle);
        0
    }

    pub unsafe fn __pm_runtime_disable(d: *mut device, barrier: bool) {
        assert!(barrier);
        assert_eq!(unsafe { (*d).power.usage_count.counter }, 0);
        unsafe { (*d).pm_enabled = false };
        step(PowerStep::RuntimeDisable);
    }

    pub unsafe fn clk_prepare(p: *mut clk) -> i32 {
        let index = unsafe { (*p).index };
        step(PowerStep::Prepare(index));
        if fails(Failure::Prepare(index)) {
            return -5;
        }
        assert!(!unsafe { (*p).prepared });
        unsafe { (*p).prepared = true };
        0
    }

    pub unsafe fn clk_enable(p: *mut clk) -> i32 {
        let index = unsafe { (*p).index };
        step(PowerStep::Enable(index));
        if fails(Failure::Enable(index)) {
            return -5;
        }
        assert!(unsafe { (*p).prepared });
        unsafe { (*p).enabled = true };
        0
    }

    pub unsafe fn clk_disable(p: *mut clk) {
        assert!(unsafe { (*p).enabled });
        unsafe { (*p).enabled = false };
        step(PowerStep::Disable(unsafe { (*p).index }));
    }

    pub unsafe fn clk_unprepare(p: *mut clk) {
        assert!(unsafe { (*p).prepared && !(*p).enabled });
        unsafe { (*p).prepared = false };
        step(PowerStep::Unprepare(unsafe { (*p).index }));
    }

    pub unsafe fn platform_get_irq(p: *mut platform_device, index: u32) -> i32 {
        with(|s| s.irqs.push(index));
        unsafe { (*p).irq[index as usize] }
    }

    pub unsafe fn platform_get_irq_optional(p: *mut platform_device, index: u32) -> i32 {
        unsafe { platform_get_irq(p, index) }
    }

    pub struct address_space {
        pub id: usize,
    }

    pub struct file {
        pub f_mapping: *mut address_space,
        pub refs: usize,
    }

    #[derive(Clone, Copy, Default)]
    pub struct vm_area_struct {
        pub vm_pgoff: usize,
        pub vm_private_data: *mut c_void,
        pub vm_ops: *const vm_operations_struct,
        pub vm_page_prot: u64,
    }

    #[derive(Clone, Copy)]
    pub struct FaultInput {
        pub vma: *mut vm_area_struct,
        pub address: usize,
        pub pgoff: usize,
    }

    pub struct vm_fault {
        pub __bindgen_anon_1: FaultInput,
    }

    pub struct vm_operations_struct {
        pub open: Option<unsafe extern "C" fn(*mut vm_area_struct)>,
        pub close: Option<unsafe extern "C" fn(*mut vm_area_struct)>,
        pub fault: Option<unsafe extern "C" fn(*mut vm_fault) -> vm_fault_t>,
    }

    pub unsafe fn vmf_insert_pfn_prot(
        vma: *mut vm_area_struct,
        _: usize,
        pfn: usize,
        prot: u64,
    ) -> vm_fault_t {
        assert_eq!(unsafe { (*vma).vm_page_prot }, prot);
        with(|s| s.pfns.push(pfn));
        NOPAGE
    }

    pub unsafe fn get_file_active(input: *mut *mut file) -> *mut file {
        let f = unsafe { *input };
        if unsafe { (*f).refs } == 0 {
            return ptr::null_mut();
        }
        unsafe { (*f).refs += 1 };
        f
    }

    pub unsafe fn fput(f: *mut file) {
        assert!(unsafe { (*f).refs } > 1);
        unsafe { (*f).refs -= 1 };
    }

    pub unsafe fn unmap_mapping_range(map: *mut address_space, start: i64, len: i64, even: i32) {
        assert_eq!(even, 1);
        with(|s| {
            s.zaps.push(Zap {
                map: unsafe { (*map).id },
                start,
                len,
            })
        });
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn __devm_reset_control_get(
    d: *mut device,
    name: *const c_char,
    index: i32,
    flags: u32,
) -> *mut c_void {
    assert_eq!(unsafe { CStr::from_ptr(name) }, c"gpu");
    assert_eq!((index, flags), (0, 6));
    assert!(unsafe { (*d).pm_domain.is_null() });
    with(|s| s.reset_gets += 1);
    unsafe { (&raw mut (*d.cast::<platform_device>()).reset).cast() }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn reset_control_deassert(reset: *mut c_void) -> i32 {
    step(PowerStep::ResetDeassert);
    if fails(Failure::Reset) {
        return -5;
    }
    let before = unsafe { reset.cast::<bool>().replace(true) };
    assert!(!before);
    0
}

#[unsafe(no_mangle)]
unsafe extern "C" fn reset_control_assert(reset: *mut c_void) -> i32 {
    assert!(unsafe { reset.cast::<bool>().replace(false) });
    step(PowerStep::ResetAssert);
    0
}

#[unsafe(no_mangle)]
unsafe extern "C" fn nv_rs_rmapi_platform_add(
    dev: *mut device,
    boot0: u32,
    chip: u16,
    irq: u32,
    bits: u8,
    bars: *const [u64; 4],
    reader: Reader,
    cookie: *mut c_void,
) -> i32 {
    assert!(unsafe { (*dev).pm_enabled && (*dev).driver_data == cookie });
    step(PowerStep::RmapiAdd);
    let error = with(|s| s.add_error);
    if error != 0 {
        return error;
    }
    let mut early_boot42 = 0;
    assert_eq!(unsafe { reader(cookie, 0xa00, &mut early_boot42) }, 0);
    let parts = Listing {
        boot0,
        chip,
        irq,
        bits,
        bars: unsafe { *bars },
        early_boot42,
        reader,
        cookie,
    };
    with(|s| assert!(s.listing.replace(parts).is_none()));
    0
}

#[unsafe(no_mangle)]
unsafe extern "C" fn nv_rs_rmapi_platform_remove(dev: *mut device) {
    assert!(unsafe { (*dev).pm_enabled });
    step(PowerStep::RmapiRemove);
    with(|s| assert!(s.listing.take().is_some()));
}
