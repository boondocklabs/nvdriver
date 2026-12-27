// SPDX-License-Identifier: MIT
//! Exercise the real Vblank control list and ioctl with simulated IRQ and RM lifetimes.
#![allow(non_camel_case_types, dead_code, unused_imports)]
extern crate self as kernel;
use std::{
    cell::{Cell, UnsafeCell},
    sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering},
};
const EINVAL: i32 = -22;
const ENOMEM: i32 = -12;
const EOPNOTSUPP: i32 = -95;
const HEADS: usize = 4;
type Status<T = ()> = Result<T, i32>;
thread_local! {
    static IRQ_ERROR:Cell<u32>=const { Cell::new(u32::MAX) };
    static LOCKS:Cell<u32>=const{Cell::new(0)};
    static MAPPED:Cell<bool>=const{Cell::new(false)};
    static VIDEO:Cell<bool>=const{Cell::new(false)};
    static REPLY:Cell<u32>=const{Cell::new(0)};
    static STARTED:Cell<u32>=const{Cell::new(0)};
    static RECORDS:UnsafeCell<[u64;12]>=const{UnsafeCell::new([0;12])};
}
#[macro_export]
macro_rules! static_lock_class {
    () => {
        std::ptr::NonNull::<u8>::dangling()
    };
}
pub mod alloc {
    pub mod flags {
        pub const GFP_KERNEL: u32 = 0;
    }
    pub struct KBox<T>(Box<T>);
    impl<T> KBox<T> {
        pub fn new(t: T, _: u32) -> Result<Self, ()> {
            Ok(Self(Box::new(t)))
        }
        pub fn into_raw(t: Self) -> *mut T {
            Box::into_raw(t.0)
        }
        pub unsafe fn from_raw(t: *mut T) -> Self {
            Self(unsafe { Box::from_raw(t) })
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
pub mod types {
    pub type Opaque<T> = std::cell::UnsafeCell<T>;
}
pub mod bindings {
    use super::*;
    pub type mutex = u32;
    pub unsafe fn mutex_lock(_: *mut mutex) {
        assert_eq!(LOCKS.get() & 4, 0);
        LOCKS.set(LOCKS.get() | 4);
    }
    pub unsafe fn mutex_unlock(_: *mut mutex) {
        assert_eq!(LOCKS.get() & 4, 4);
        LOCKS.set(LOCKS.get() & !4);
    }
    pub unsafe fn __mutex_init(_: *mut mutex, _: *const i8, _: *mut u8) {}
    pub unsafe fn mutex_destroy(_: *mut mutex) {}
    pub unsafe fn mb() {
        assert_eq!(LOCKS.get() & 4, 4);
    }
}
pub mod modeset_hw_commit_native {
    pub struct Display {
        pub num_heads: u32,
        pub physical: bool,
    }
    impl Display {
        pub fn has_physical_connectors(&self) -> bool {
            self.physical
        }
    }
    pub mod memory {
        use super::super::*;
        pub struct SemaphoreMap {
            pub address: *mut u8,
        }
        impl SemaphoreMap {
            pub fn uses_bar1(&self) -> bool {
                VIDEO.get()
            }

            pub unsafe fn import(_: &super::Display, _: &(), _: u64, _: u64) -> Status<Self> {
                assert_eq!(LOCKS.get(), 3);
                assert!(!MAPPED.replace(true));
                Ok(Self {
                    address: RECORDS.with(|data| data.get().cast()),
                })
            }
        }
        impl Drop for SemaphoreMap {
            fn drop(&mut self) {
                assert_eq!(LOCKS.get() & 4, 0);
                assert!(MAPPED.replace(false));
            }
        }
    }
}
// POLICY
// REGISTRY
fn nv_rs_modeset_rearm_vblank_intr(_: u32, head: u32) -> i32 {
    if IRQ_ERROR.get() == head {
        -19
    } else {
        0
    }
}
#[derive(Default)]
struct Head {
    index: u32,
    gpu: u32,
    irq_slot: AtomicI32,
    irq_armed: AtomicBool,
    active: AtomicBool,
    enabled: AtomicBool,
    physical: AtomicBool,
    virtual_sequence: AtomicU64,
    irq_sequence: AtomicU64,
    controls: *const semaphore::Controls,
}
impl Head {
    // HEAD
    fn queue_next(&self) {
        STARTED.set(STARTED.get() + 1);
    }
}
struct Vblank {
    heads: [Head; 4],
    controls: semaphore::Controls,
}
struct Slot {
    vblank: Vblank,
    display: modeset_hw_commit_native::Display,
}
impl Slot {
    fn semaphore_device(&self) -> (&Vblank, &modeset_hw_commit_native::Display) {
        (&self.vblank, &self.display)
    }
}
struct Owner;
impl Drop for Owner {
    fn drop(&mut self) {
        assert_eq!(LOCKS.replace(0), 1);
    }
}
fn owner_lock() -> Owner {
    assert_eq!(LOCKS.replace(1), 0);
    Owner
}
struct File {
    slot: *mut Slot,
    owner: bool,
}
impl File {
    fn with_state<T>(&self, f: impl FnOnce(*mut Slot) -> T) -> T {
        assert_eq!(LOCKS.replace(3), 1);
        let r = f(self.slot);
        assert_eq!(LOCKS.replace(1), 3);
        r
    }
}
struct Request {
    command: u32,
    size: u32,
    words: [u32; 6],
    on_reply: fn() -> Status,
}
impl Request {
    fn exact(&self, n: u32) -> Status {
        if n == self.size {
            Ok(())
        } else {
            Err(EINVAL)
        }
    }
    fn write(&self, o: usize, h: &u32) -> Status {
        assert_eq!((o, LOCKS.get(), MAPPED.get()), (24, 0, false));
        REPLY.set(*h);
        (self.on_reply)()
    }
}
fn read_words<const N: usize>(r: &Request) -> Status<[u32; N]> {
    Ok(std::array::from_fn(|i| r.words[i]))
}
mod permissions {
    use super::*;
    pub fn require_sub_owner(_: *mut Slot, file: &File, _: u32) -> Status {
        if file.owner {
            Ok(())
        } else {
            Err(-1)
        }
    }
}
mod queries {
    use super::*;
    pub fn display_slot(slot: *mut Slot, device: u32, display: u32) -> Status<*mut Slot> {
        if (device, display) == (1, 1) {
            Ok(slot)
        } else {
            Err(EINVAL)
        }
    }
}
mod surface {
    use super::*;
    pub unsafe fn with_rm_file<T>(
        _: &File,
        _: u32,
        surface: u32,
        offset: u64,
        use_file: impl FnOnce(&(), u64) -> Status<T>,
    ) -> Status<T> {
        if surface != 5 || !policy::vblank_sem_offset_ok(offset, 96) {
            return Err(EINVAL);
        }
        use_file(&(), 96)
    }
}
mod ioctl {
    use super::*;
    // CONTROL
}
fn record(index: usize) -> u64 {
    RECORDS.with(|r| unsafe { (*r.get())[index] })
}
fn main() {
    use ioctl::semaphore_control as call;
    let mut slot = Slot {
        vblank: Vblank {
            heads: std::array::from_fn(|i| Head {
                index: i as u32,
                ..Head::default()
            }),
            controls: unsafe { std::mem::zeroed() },
        },
        display: modeset_hw_commit_native::Display {
            num_heads: 2,
            physical: true,
        },
    };
    let owner = File {
        slot: &raw mut slot,
        owner: true,
    };
    let peer = File {
        slot: owner.slot,
        owner: false,
    };
    let v = &mut slot.vblank;
    v.controls.init();
    for head in &mut v.heads {
        head.controls = &v.controls;
    }
    let h = &v.heads[0];
    h.active.store(true, Ordering::Release);
    let mut req = Request {
        command: 61,
        size: 32,
        words: [1, 1, 5, 0, 0, 0],
        on_reply: || Ok(()),
    };
    IRQ_ERROR.set(1);
    assert_eq!(call(&owner, &req), Err(EOPNOTSUPP));
    assert_eq!(REPLY.get(), 0);
    IRQ_ERROR.set(9);
    req.on_reply = || Err(-14);
    assert_eq!(call(&owner, &req), Err(-14));
    assert_eq!(REPLY.get(), 1);
    req.on_reply = || {
        IRQ_ERROR.set(0);
        Ok(())
    };
    assert_eq!(call(&owner, &req), Err(EOPNOTSUPP));
    assert!(!h.irq_armed.load(Ordering::Acquire));
    IRQ_ERROR.set(9);
    req.on_reply = || Ok(());
    assert_eq!(call(&owner, &req), Ok(()));
    assert!(h.irq_armed.load(Ordering::Acquire));
    assert_eq!(REPLY.get(), 1);
    assert!(MAPPED.get() && h.periodic());
    assert_eq!(STARTED.get(), 1);
    RECORDS.with(|r| unsafe {
        (*r.get())[0] = 7 << 32 | 9;
        (*r.get())[1] = 2;
    });
    v.controls.process(h, false);
    assert_eq!(record(1), 2);
    h.irq_sequence.store(1, Ordering::Release);
    v.controls.process(h, false);
    assert_eq!(record(1), 2);
    h.irq_sequence.store(2, Ordering::Release);
    v.controls.process(h, false);
    assert_eq!((record(1), record(2)), (7 << 32 | 2, 2));
    h.irq_sequence.store(3, Ordering::Release);
    v.controls.process(h, false);
    assert_eq!(record(2), 3);
    req.command = 63;
    req.size = 16;
    req.words[2] = 1;
    assert_eq!(call(&peer, &req), Err(EINVAL));
    assert_eq!(call(&owner, &req), Ok(()));
    assert_eq!(record(1), 9 << 32 | 2);
    let reserved = v.controls.reserve(owner.slot.cast(), 1).unwrap();
    assert_eq!(reserved, 2);
    assert!(!v.remove_control(owner.slot.cast(), 1, reserved, true));
    // Explicit disable releases the pending accelerated request on all
    // heads, even if the next regular vblank has not yet arrived.
    RECORDS.with(|r| unsafe {
        (*r.get())[0] = 8 << 32 | 11;
        (*r.get())[9] = 17;
    });
    h.irq_sequence.store(4, Ordering::Release);
    v.heads[3].virtual_sequence.store(23, Ordering::Release);
    req.command = 62;
    assert_eq!(call(&owner, &req), Ok(()));
    assert_eq!((record(1), record(2)), (11 << 32 | 2, 4));
    assert_eq!((record(10), record(11)), (17 << 32, 23));
    assert!(!MAPPED.get() && !h.periodic());
    assert_eq!(call(&owner, &req), Err(EINVAL));
    assert_eq!(v.controls.reserve(owner.slot.cast(), 1), Ok(1));
    v.cancel_controls(owner.slot.cast());
    // Implicit close follows the same path.
    req.command = 61;
    req.size = 32;
    req.words[2] = 5;
    assert_eq!(call(&owner, &req), Ok(()));
    RECORDS.with(|r| unsafe {
        (*r.get())[0] = 12;
    });
    v.cancel_controls(owner.slot.cast());
    assert_eq!(record(1), 12 << 32 | 2);
    assert!(!MAPPED.get());
    // Once static BAR1 has been revoked, neither the worker nor final
    // disable can write to the mapping. A racing ENABLE cannot publish it.
    VIDEO.set(true);
    assert_eq!(call(&owner, &req), Ok(()));
    RECORDS.with(|r| unsafe {
        (*r.get())[0] = 21 << 32 | 22;
    });
    v.controls.begin_remove();
    h.irq_sequence.store(7, Ordering::Release);
    v.controls.process(h, false);
    v.accelerate(1);
    v.cancel_controls(owner.slot.cast());
    assert_eq!((record(1), record(2)), (12 << 32 | 2, 4));
    assert!(!MAPPED.get());
    assert_eq!(call(&owner, &req), Err(EINVAL));
    v.controls.destroy();
}
