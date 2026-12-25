// SPDX-License-Identifier: MIT
#![allow(non_camel_case_types, unused_imports, unused_unsafe, dead_code)]
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering::SeqCst};
extern crate self as kernel;
pub mod sync {
    pub use crate::mock_lock as global_lock;
}
#[macro_export]
macro_rules! mock_lock {
    (unsafe(uninit) static TABLE: Mutex<$t:ty> = $init:expr;) => {
        struct Lock(std::sync::Mutex<$t>);
        impl Lock {
            fn lock(&self) -> std::sync::MutexGuard<'_, $t> {
                self.0.lock().unwrap()
            }
            fn init(&self) {}
        }
        static TABLE: Lock = Lock(std::sync::Mutex::new($init));
    };
}
static ENABLE: AtomicBool = AtomicBool::new(false);
static DELAY: AtomicU32 = AtomicU32::new(500);
static COUNT: AtomicI32 = AtomicI32::new(1);
static ACTIVE: AtomicBool = AtomicBool::new(false);
static BLOCK: AtomicBool = AtomicBool::new(false);
static ENTERED: AtomicBool = AtomicBool::new(false);
static RETIRING: AtomicBool = AtomicBool::new(false);
mod gpu_owner_native {
    pub mod params {
        use super::super::*;
        pub fn rtd3_enabled() -> bool {
            ENABLE.load(SeqCst)
        }
        pub fn rtd3_delay() -> u32 {
            DELAY.load(SeqCst)
        }
    }
}
mod bindings {
    use super::*;
    pub const EAGAIN: u32 = 11;
    pub const RPM_ASYNC: u32 = 1;
    pub const RPM_AUTO: u32 = 8;
    pub const RPM_GET_PUT: u32 = 4;
    pub struct Power {
        pub last_busy: u64,
    }
    pub struct device {
        pub power: Power,
    }
    pub struct pci_dev {
        pub dev: device,
    }
    pub fn ktime_get_mono_fast_ns() -> u64 {
        123
    }
    pub fn __pm_runtime_suspend(_: *mut device, flags: i32) {
        assert_eq!(flags, 13);
        dec();
    }
    pub fn __pm_runtime_resume(_: *mut device, flags: i32) {
        assert_eq!(flags, 4);
        inc();
    }
    pub fn pm_runtime_set_autosuspend_delay(_: *mut device, ms: i32) {
        assert_eq!(ms, 500);
    }
    pub fn __pm_runtime_use_autosuspend(_: *mut device, _: bool) {}
    pub fn pm_runtime_allow(_: *mut device) {}
    pub fn pm_runtime_forbid(_: *mut device) {}
    pub fn pm_runtime_get_if_active(_: *mut device) -> i32 {
        if ACTIVE.load(SeqCst) {
            inc();
            1
        } else {
            0
        }
    }
    pub fn msleep(_: u32) {
        RETIRING.store(true, SeqCst);
        std::thread::yield_now();
    }
}
fn inc() {
    COUNT.fetch_add(1, SeqCst);
}
fn dec() {
    assert!(COUNT.fetch_sub(1, SeqCst) > 0);
}
const ENODEV: i32 = -19;
const EBUSY: i32 = -16;
struct Lease(*mut bindings::device);
impl Lease {
    fn dev(&self) -> *mut bindings::device {
        self.0
    }
}
fn put_noidle(_: &Lease) {
    dec();
}
fn usage_count(_: &Lease) -> &'static AtomicI32 {
    &COUNT
}
fn nv_rs_pci_power_get(_: *mut c_void) -> i32 {
    if BLOCK.load(SeqCst) {
        ENTERED.store(true, SeqCst);
        while !RETIRING.load(SeqCst) {
            std::thread::yield_now();
        }
    }
    ACTIVE.store(true, SeqCst);
    inc();
    0
}
fn nv_rs_pci_power_put(_: *mut c_void) {
    dec();
}
#[path = "RTD3_SOURCE"]
mod rtd3;
fn main() {
    use rtd3::*;
    let mut pci = bindings::pci_dev {
        dev: bindings::device {
            power: bindings::Power { last_busy: 0 },
        },
    };
    let device = &raw mut pci;
    let dev = &raw mut pci.dev;
    let mut lease = Lease(dev);
    unsafe {
        init();
        arm(dev);
    }
    assert_eq!(COUNT.load(SeqCst), 1);
    assert!(binding(device).unwrap().is_none());
    ENABLE.store(true, SeqCst);
    DELAY.store(u32::MAX, SeqCst);
    assert_eq!(delay(), None);
    DELAY.store(500, SeqCst);
    unsafe {
        register(device, &raw mut lease).unwrap();
        arm(dev);
    }
    assert_eq!(COUNT.load(SeqCst), 0);
    assert_eq!(pci.dev.power.last_busy, 123);
    let old = binding(device).unwrap().unwrap();
    assert!(matches!(active(device), Err(-11)));
    let file = old.wake().unwrap();
    let export = active(device).unwrap().unwrap();
    assert_eq!(COUNT.load(SeqCst), 2);
    drop(export);
    assert_eq!(COUNT.load(SeqCst), 1);
    BLOCK.store(true, SeqCst);
    let task = std::thread::spawn(move || old.wake());
    while !ENTERED.load(SeqCst) {
        std::thread::yield_now();
    }
    unsafe {
        disarm(dev);
    }
    retire(device);
    assert!(matches!(task.join().unwrap(), Err(ENODEV)));
    assert_eq!(COUNT.load(SeqCst), 1);
    BLOCK.store(false, SeqCst);
    unsafe {
        register(device, &raw mut lease).unwrap();
        arm(dev);
    }
    let new = binding(device).unwrap().unwrap();
    assert!(old != new);
    assert!(matches!(old.wake(), Err(ENODEV)));
    let hold = new.wake().unwrap();
    drop(file);
    assert_eq!(COUNT.load(SeqCst), 1);
    std::mem::forget(hold);
    close(device);
    assert_eq!(COUNT.load(SeqCst), 0);
    unsafe {
        disarm(dev);
    }
    retire(device);
    assert_eq!(COUNT.load(SeqCst), 1);
}
