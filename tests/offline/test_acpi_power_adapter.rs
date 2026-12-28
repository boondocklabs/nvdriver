// SPDX-License-Identifier: MIT
//! Linux ACPI, work queue and PCI mocks for the Rust power adapter.
#![allow(non_camel_case_types, non_upper_case_globals, dead_code, unused_unsafe)]

extern crate self as kernel;
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet, VecDeque},
    ffi::{c_char, c_void, CStr},
    ptr,
};

mod power {
    // ACPI_MODULE
}

#[macro_export]
macro_rules! static_lock_class {
    () => {
        c"lock"
    };
}
#[macro_export]
macro_rules! container_of {
    ($ptr:expr, $ty:ty, $field:ident) => {
        ($ptr)
            .cast::<u8>()
            .wrapping_sub(std::mem::offset_of!($ty, $field))
            .cast::<$ty>()
    };
}

const PSR: usize = 1;
const NPCF: usize = 2;
const GPU: usize = 3;
type Notify = unsafe extern "C" fn(*mut c_void, u32, *mut c_void);
type Worker = unsafe extern "C" fn(*mut bindings::work_struct);
type Walk = unsafe extern "C" fn(*mut c_void, u32, *mut c_void, *mut *mut c_void) -> u32;

#[derive(Default)]
struct State {
    notifiers: HashMap<usize, (Notify, *mut c_void)>,
    blocked: bool,
    power: Option<u64>,
    nvpcf_events: u32,
    dsm_enabled: bool,
    reply: u32,
    buffer: bool,
    gps: Vec<(u64, u64, u32)>,
    aux: Vec<u32>,
    battery: Vec<u32>,
    source_error: i32,
    aux_error: i32,
    overrides: Vec<(bool, bool)>,
    locks: HashSet<usize>,
    rm_locked: bool,
    queued: VecDeque<*mut bindings::work_struct>,
    refs: usize,
    allocations: HashMap<usize, Box<[u64]>>,
}
thread_local! { static STATE:RefCell<State>=RefCell::new(State::default()); }
fn state<T>(op: impl FnOnce(&mut State) -> T) -> T {
    STATE.with_borrow_mut(op)
}

fn notify(handle: usize, event: u32) {
    let (cb, ctx) = state(|s| s.notifiers[&handle]);
    // SAFETY: callback and context were installed by the adapter and remain registered.
    unsafe { cb(handle as *mut c_void, event, ctx) }
}
fn drain() -> usize {
    let mut calls = 0;
    while let Some(work) = state(|s| s.queued.pop_front()) {
        calls += 1;
        assert!(calls <= 16, "unbounded notification retry");
        // SAFETY: the queue holds initialized module-lifetime work items.
        unsafe { (*work).callback.unwrap()(work) }
    }
    state(|s| {
        assert_eq!(s.refs, 0);
        assert!(s.locks.is_empty() && !s.rm_locked && s.allocations.is_empty());
    });
    calls
}

mod bindings {
    use super::*;
    pub const EINVAL: u32 = 22;
    pub const ENODEV: u32 = 19;
    pub const ENOSPC: u32 = 28;
    pub const EIO: u32 = 5;
    pub const EOPNOTSUPP: u32 = 95;
    pub const ACPI_ALL_NOTIFY: u32 = 3;
    pub const ACPI_DEVICE_NOTIFY: u32 = 2;
    pub const ACPI_TYPE_DEVICE: u32 = 6;
    pub const ACPI_TYPE_INTEGER: u32 = 1;
    pub const ACPI_TYPE_BUFFER: u32 = 3;
    pub const GFP_KERNEL: u32 = 1;
    pub const __GFP_ZERO: u32 = 2;
    pub const TIMER_IRQSAFE: u32 = 4;
    pub const system_percpu_wq: usize = 0;
    pub const wq_misc_consts_WORK_CPU_UNBOUND: i32 = -1;
    pub type acpi_handle = *mut c_void;
    pub type acpi_status = u32;
    pub type mutex = u8;
    #[derive(Clone, Copy)]
    pub struct guid_t {
        pub b: [u8; 16],
    }
    pub struct acpi_device {
        pub handle: acpi_handle,
        pub fwnode: u8,
    }
    #[derive(Default)]
    pub struct device {
        pub fwnode: *mut u8,
    }
    #[derive(Default)]
    pub struct pci_dev {
        pub dev: device,
    }
    #[repr(C)]
    pub struct work_struct {
        pub callback: Option<Worker>,
    }
    #[repr(C)]
    pub struct delayed_work {
        pub work: work_struct,
        pub timer: u8,
    }
    #[derive(Clone, Copy)]
    #[repr(C)]
    pub struct acpi_object__bindgen_ty_3 {
        pub type_: u32,
        pub length: u32,
        pub pointer: *mut u8,
    }
    #[derive(Clone, Copy)]
    #[repr(C)]
    pub struct Integer {
        pub type_: u32,
        pub value: u64,
    }
    #[repr(C)]
    pub union acpi_object {
        pub type_: u32,
        pub integer: Integer,
        pub buffer: acpi_object__bindgen_ty_3,
    }
    pub fn is_acpi_device_node(p: *mut u8) -> bool {
        !p.is_null()
    }
    pub fn pci_dev_get(p: *mut pci_dev) -> *mut pci_dev {
        assert!(!p.is_null());
        state(|s| s.refs += 1);
        p
    }
    pub fn pci_dev_put(p: *mut pci_dev) {
        assert!(!p.is_null());
        state(|s| s.refs -= 1);
    }
    pub fn __mutex_init(_: *mut mutex, _: *const c_char, _: *const c_char) {}
    pub fn mutex_lock(m: *mut mutex) {
        state(|s| assert!(s.locks.insert(m.addr())))
    }
    pub fn mutex_unlock(m: *mut mutex) {
        state(|s| assert!(s.locks.remove(&m.addr())))
    }
    pub fn __msecs_to_jiffies(ms: u32) -> u32 {
        assert_eq!(ms, 250);
        ms
    }
    pub fn init_work_with_key(
        work: *mut work_struct,
        cb: Option<Worker>,
        _: bool,
        _: *const c_char,
        _: *const c_char,
    ) {
        // SAFETY: init supplies the pinned work object before publication.
        unsafe { (*work).callback = cb };
    }
    pub fn delayed_work_timer_fn() {}
    pub fn timer_init_key(_: *mut u8, _: Option<fn()>, _: u32, _: *const c_char, _: *const c_char) {
    }
    pub fn queue_work_on(_: i32, _: usize, w: *mut work_struct) {
        state(|s| {
            if !s.queued.contains(&w) {
                s.queued.push_back(w)
            }
        });
    }
    pub fn queue_delayed_work_on(cpu: i32, wq: usize, w: *mut delayed_work, delay: u32) {
        assert!(matches!(delay, 0 | 250));
        queue_work_on(cpu, wq, w.cast());
    }
    #[cfg(CONFIG_ACPI)]
    pub use queue_delayed_work_on as mod_delayed_work_on;
    pub fn cancel_work_sync(w: *mut work_struct) {
        state(|s| s.queued.retain(|p| *p != w));
    }
    pub fn cancel_delayed_work_sync(w: *mut delayed_work) {
        cancel_work_sync(w.cast());
    }
    pub fn flush_work(w: *mut work_struct) {
        assert!(!state(|s| s.queued.contains(&w)))
    }
    pub fn acpi_install_notify_handler(
        h: acpi_handle,
        _: u32,
        callback: Option<Notify>,
        context: *mut c_void,
    ) -> u32 {
        state(|s| {
            if h.addr() == PSR && s.blocked {
                return 1;
            }
            assert!(s
                .notifiers
                .insert(h.addr(), (callback.unwrap(), context))
                .is_none());
            0
        })
    }
    pub fn acpi_remove_notify_handler(h: acpi_handle, _: u32, _: Option<Notify>) {
        state(|s| assert!(s.notifiers.remove(&h.addr()).is_some()));
    }
    pub fn acpi_get_handle(h: acpi_handle, name: *mut c_char, out: *mut acpi_handle) -> u32 {
        // SAFETY: the caller supplies NUL-terminated AML names and a writable handle.
        unsafe {
            let handle = match CStr::from_ptr(name).to_bytes() {
                b"_PSR" => {
                    assert_eq!(h.addr(), PSR);
                    PSR
                }
                b"\\_SB.NPCF" => {
                    assert!(h.is_null());
                    NPCF
                }
                _ => return 1,
            };
            out.write(handle as acpi_handle);
        }
        0
    }
    pub fn acpi_walk_namespace(
        _: u32,
        _: acpi_handle,
        _: u32,
        walk: Option<Walk>,
        _: Option<Walk>,
        ctx: *mut c_void,
        out: *mut *mut c_void,
    ) -> u32 {
        // SAFETY: synchronous namespace walk during module initialization.
        unsafe { walk.unwrap()(PSR as acpi_handle, 0, ctx, out) }
    }
    pub fn acpi_evaluate_integer(h: acpi_handle, _: *mut c_char, _: *mut (), out: &mut u64) -> u32 {
        assert_eq!(h.addr(), PSR);
        if let Some(v) = state(|s| s.power) {
            *out = v;
            0
        } else {
            1
        }
    }
    pub fn acpi_check_dsm(h: acpi_handle, guid: &guid_t, rev: u64, _: u64) -> bool {
        if h.addr() == NPCF {
            return state(|s| s.dsm_enabled);
        }
        assert_eq!(h.addr(), GPU);
        if guid.b[0] != 1 {
            return false;
        }
        assert_eq!(rev, 0x200, "GPS 1.x probed after successful GPS 2.x");
        true
    }
    pub fn __kmalloc_noprof(n: usize, _: u32) -> *mut c_void {
        let mut storage = vec![0u64; n.div_ceil(8)].into_boxed_slice();
        let p = storage.as_mut_ptr();
        state(|s| assert!(s.allocations.insert(p.addr(), storage).is_none()));
        p.cast()
    }
    pub fn kfree(p: *mut c_void) {
        state(|s| assert!(s.allocations.remove(&p.addr()).is_some()))
    }
    pub fn acpi_evaluate_dsm(
        h: acpi_handle,
        _: &guid_t,
        rev: u64,
        func: u64,
        input: &mut acpi_object,
    ) -> *mut acpi_object {
        // SAFETY: the adapter passes an ACPI buffer containing at least one u32 in these tests.
        let arg = unsafe {
            assert_eq!(input.type_, ACPI_TYPE_BUFFER);
            assert!(input.buffer.length >= 4);
            input.buffer.pointer.cast::<u32>().read_unaligned()
        };
        let (value, buffer) = state(|s| {
            if h.addr() == GPU {
                s.gps.push((rev, func, arg));
                (4, false)
            } else {
                assert_eq!(h.addr(), NPCF);
                (s.reply, s.buffer)
            }
        });
        let off = std::mem::size_of::<acpi_object>();
        let block = __kmalloc_noprof(off + 4, GFP_KERNEL);
        let obj = block.cast::<acpi_object>();
        // SAFETY: the allocation is aligned for an ACPI object with an inline four-byte reply.
        unsafe {
            if buffer {
                let data = block.cast::<u8>().add(off);
                data.cast::<u32>().write_unaligned(value);
                obj.write(acpi_object {
                    buffer: acpi_object__bindgen_ty_3 {
                        type_: ACPI_TYPE_BUFFER,
                        length: 4,
                        pointer: data,
                    },
                });
            } else {
                obj.write(acpi_object {
                    integer: Integer {
                        type_: ACPI_TYPE_INTEGER,
                        value: value as u64,
                    },
                });
            }
        }
        obj
    }
}

mod pci_adapter_native {
    use super::*;
    pub fn nv_rs_pci_pdev(pci: *mut c_void) -> *mut c_void {
        pci
    }
}
mod gpu_owner_native {
    pub mod params {
        pub mod overrides {
            pub fn transition(changed: bool, rollback: bool) {
                crate::state(|s| s.overrides.push((changed, rollback)));
            }
        }
    }
}
mod rmapi_ioctl_native {
    pub mod rmapi_globals {
        pub fn nv_rs_rmapi_node_lock() {
            crate::state(|s| {
                assert!(!s.rm_locked);
                s.rm_locked = true
            })
        }
        pub fn nv_rs_rmapi_node_unlock() {
            crate::state(|s| {
                assert!(s.rm_locked);
                s.rm_locked = false
            })
        }
    }
    pub fn notify_nvpcf() {
        crate::state(|s| s.nvpcf_events += 1)
    }
}
fn nv_rs_ga10x_set_power_source(
    gpu: u32,
    on_battery: u32,
    aux: &mut u32,
    has_aux: &mut bool,
) -> i32 {
    assert_eq!(gpu, 7);
    *aux = 3;
    *has_aux = true;
    state(|s| {
        assert!(s.rm_locked);
        s.battery.push(on_battery);
        s.source_error
    })
}
fn nv_rs_ga10x_set_aux_power_state(gpu: u32, aux: u32, post: &mut u32, has_aux: &mut bool) -> i32 {
    assert_eq!(gpu, 7);
    *post = aux;
    *has_aux = true;
    state(|s| {
        assert!(s.rm_locked);
        s.aux.push(aux);
        s.aux_error
    })
}

#[cfg(CONFIG_ACPI)]
fn main() {
    use power::*;
    state(|s| {
        s.blocked = true;
        s.power = Some(1)
    });
    // SAFETY: the test is single-threaded and drains or cancels work before exit.
    unsafe { init() };
    assert!(!online());
    // SAFETY: balances the previous initialization.
    unsafe { exit() };
    state(|s| {
        s.blocked = false;
        assert!(s.notifiers.is_empty());
    });
    // SAFETY: no active registration survives the previous exit.
    unsafe { init() };
    assert!(online() && nvpcf_present());
    notify(NPCF, 0x80);
    notify(NPCF, 0xc0);
    state(|s| assert_eq!(s.nvpcf_events, 1));
    let mut out = [0xa5; 8];
    assert_eq!(eval_nvpcf(64, &[], &mut out), None);
    assert_eq!(eval_nvpcf(1, &[], &mut out), None);
    assert_eq!(eval_nvpcf(0, &[], &mut []), None);
    assert_eq!(eval_nvpcf(0, &[], &mut out), Some(4));
    state(|s| s.dsm_enabled = true);
    for buffer in [false, true] {
        state(|s| {
            s.buffer = buffer;
            s.reply = 0x12345678
        });
        assert_eq!(eval_nvpcf(2, &[1; 4], &mut out), Some(4));
        assert_eq!(&out[..4], &0x12345678u32.to_le_bytes());
        assert_eq!(eval_nvpcf(2, &[], &mut out[..3]), None);
        for status in 0x8000_0001..=0x8000_0003 {
            state(|s| s.reply = status);
            assert_eq!(eval_nvpcf(2, &[], &mut out), None);
        }
        state(|s| assert!(s.allocations.is_empty()));
    }
    let mut acpi = bindings::acpi_device {
        handle: GPU as *mut c_void,
        fwnode: 0,
    };
    let mut devices: [bindings::pci_dev; 33] = std::array::from_fn(|_| Default::default());
    devices[0].dev.fwnode = &raw mut acpi.fwnode;
    let p = devices.as_mut_ptr();
    // SAFETY: devices and their ACPI nodes remain pinned for the whole test.
    unsafe {
        assert_eq!(register(ptr::null_mut(), 7), -22);
        assert_eq!(register(p, 7), 0);
    }
    nv_rs_acpi_request_dnotifier(p.cast());
    nv_rs_acpi_sync_initial(p.cast());
    state(|s| {
        assert_eq!(s.battery, [0]);
        assert_eq!(
            s.gps,
            [(0x200, 0x13, 0), (0x200, 0x12, 0), (0x200, 0x13, 0x34)]
        );
    });
    notify(PSR, 0x99);
    assert_eq!(drain(), 0);
    notify(PSR, 0x80);
    assert_eq!(drain(), 2);
    state(|s| assert_eq!(s.battery, [0]));
    nv_rs_acpi_invalidate_gpu(7);
    notify(PSR, 0);
    drain();
    state(|s| assert_eq!(s.battery, [0, 0]));
    state(|s| s.power = None);
    assert!(!online());
    notify(PSR, 0x80);
    assert_eq!(drain(), 5);
    state(|s| {
        assert!(s.overrides.last().unwrap().1);
        s.power = Some(0);
    });
    notify(PSR, 0x80);
    drain();
    state(|s| {
        assert_eq!(s.battery, [0, 0, 1]);
        assert!(!s.overrides.last().unwrap().1);
    });
    notify(GPU, 0xd0);
    assert_eq!(drain(), 0);
    notify(GPU, 0xd3);
    assert_eq!(drain(), 1);
    state(|s| {
        assert_eq!(s.aux, [2]);
        assert_eq!(s.gps.last(), Some(&(0x200, 0x13, 0x24)));
        s.aux_error = -5;
    });
    notify(GPU, 0xd4);
    assert_eq!(drain(), 5);
    state(|s| {
        assert_eq!(s.aux, [2, 3, 3, 3, 3, 3]);
        s.source_error = -5;
        s.battery.clear();
    });
    nv_rs_acpi_invalidate_gpu(7);
    notify(PSR, 0x80);
    drain();
    state(|s| assert_eq!(s.battery, [1, 1, 1, 1]));
    // SAFETY: these are distinct elements of the live, pinned PCI array.
    unsafe {
        for i in 1..32 {
            assert_eq!(register(p.add(i), 7 + i as u32), 0);
        }
        assert_eq!(register(p.add(32), 39), -28);
        for i in 0..32 {
            unregister(p.add(i));
        }
        assert_eq!(register(p.add(32), 39), 0);
        unregister(p.add(32));
        exit();
    }
    assert!(!online() && !nvpcf_present());
    assert_eq!(eval_nvpcf(0, &[], &mut out), None);
    assert_eq!(drain(), 0);
    state(|s| assert!(s.notifiers.is_empty()));
}

#[cfg(not(CONFIG_ACPI))]
fn main() {
    use power::*;
    let mut device = bindings::pci_dev::default();
    // SAFETY: the stub adapter sees a live borrowed PCI device.
    unsafe {
        init();
        assert_eq!(register(&mut device, 9), 0);
        assert!(!online() && !nvpcf_present());
        assert_eq!(eval_nvpcf(0, &[], &mut [0; 8]), None);
        nv_rs_acpi_sync_initial(ptr::null_mut());
        nv_rs_acpi_request_dnotifier(ptr::null_mut());
        nv_rs_acpi_invalidate_gpu(9);
        unregister(&mut device);
        exit();
    }
    assert_eq!(drain(), 0);
}
