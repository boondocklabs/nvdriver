// SPDX-License-Identifier: MIT

//! Semaphore value storage and explicit-sync waiter lifetime.

use crate::trace::{semsurf, Sem};
use core::{
    cell::UnsafeCell,
    ffi::c_void,
    ptr,
    sync::atomic::{AtomicU64, AtomicUsize, Ordering},
};
use kernel::{
    alloc::{flags::GFP_KERNEL, KBox, KVVec},
    bindings,
    ffi::c_ulong,
    static_lock_class,
    types::Opaque,
};

const EINVAL: i32 = -(bindings::EINVAL as i32);
const ENOMEM: i32 = -(bindings::ENOMEM as i32);
const DEVICE: u32 = 0x00080001;
const SUBDEVICE: u32 = 0x00080002;

type Callback = unsafe extern "C" fn(*mut c_void, i32);

unsafe extern "C" {
    fn kms_rm_free(client: u32, parent: u32, handle: u32) -> bool;
    fn kms_rm_dup(
        client: u32,
        parent: u32,
        handle: u32,
        source_client: u32,
        source: u32,
        flags: u32,
    ) -> u32;
    fn kms_rm_control(
        client: u32,
        handle: u32,
        command: u32,
        params: *mut c_void,
        size: u32,
    ) -> u32;
}

static NEXT_WAITER: AtomicUsize = AtomicUsize::new(0);
static NEXT_RM_HANDLE: AtomicU64 = AtomicU64::new(1);

#[no_mangle]
extern "C" fn kms_next_handle() -> u64 {
    NEXT_RM_HANDLE
        .fetch_add(1, Ordering::Relaxed)
        .wrapping_add(1)
}

struct Waiter {
    next: *mut Waiter,
    id: usize,
    index: usize,
    threshold: u64,
    callback: Option<Callback>,
    ctx: *mut c_void,
}

struct Waiters {
    head: *mut Waiter,
    tail: *mut Waiter,
}

impl Waiters {
    const fn new() -> Self {
        Self {
            head: ptr::null_mut(),
            tail: ptr::null_mut(),
        }
    }

    fn append(&mut self, waiter: KBox<Waiter>) {
        let raw = KBox::into_raw(waiter);
        if self.tail.is_null() {
            self.head = raw;
        } else {
            unsafe { (*self.tail).next = raw };
        }
        self.tail = raw;
    }

    fn take_matching(&mut self, mut matches: impl FnMut(&Waiter) -> bool) -> Self {
        let mut ready = Self::new();
        let mut previous: *mut Waiter = ptr::null_mut();
        let mut cursor = self.head;
        while !cursor.is_null() {
            let next = unsafe { (*cursor).next };
            if matches(unsafe { &*cursor }) {
                if previous.is_null() {
                    self.head = next;
                } else {
                    unsafe { (*previous).next = next };
                }
                if self.tail == cursor {
                    self.tail = previous;
                }
                unsafe { (*cursor).next = ptr::null_mut() };
                ready.append(unsafe { KBox::from_raw(cursor) });
            } else {
                previous = cursor;
            }
            cursor = next;
        }
        ready
    }

    fn pop(&mut self) -> Option<KBox<Waiter>> {
        if self.head.is_null() {
            return None;
        }
        let raw = self.head;
        self.head = unsafe { (*raw).next };
        if self.head.is_null() {
            self.tail = ptr::null_mut();
        }
        Some(unsafe { KBox::from_raw(raw) })
    }
}

impl Drop for Waiters {
    fn drop(&mut self) {
        while self.pop().is_some() {}
    }
}

struct State {
    values: KVVec<u64>,
    waiters: Waiters,
}

struct RmHandles {
    client: u32,
    surface: u32,
    semaphore: u32,
    maximum: u32,
}

pub(crate) struct Semaphore {
    lock: Opaque<bindings::spinlock_t>,
    state: UnsafeCell<State>,
    rm: RmHandles,
}

pub(super) struct Guard(*mut bindings::spinlock_t, c_ulong);

impl Guard {
    pub(super) fn acquire(lock: *mut bindings::spinlock_t) -> Self {
        #[cfg(CONFIG_PREEMPT_RT)]
        {
            unsafe { bindings::spin_lock(lock) };
            Self(lock, 0)
        }
        #[cfg(not(CONFIG_PREEMPT_RT))]
        {
            let flags = unsafe { bindings::_raw_spin_lock_irqsave(lock.cast()) };
            Self(lock, flags)
        }
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        #[cfg(CONFIG_PREEMPT_RT)]
        unsafe {
            let _ = self.1;
            bindings::spin_unlock(self.0);
        }
        #[cfg(not(CONFIG_PREEMPT_RT))]
        unsafe {
            bindings::_raw_spin_unlock_irqrestore(self.0.cast(), self.1);
        }
    }
}

impl Semaphore {
    fn create(size: u64) -> Option<KBox<Self>> {
        let size = if size < 8 {
            bindings::PAGE_SIZE as u64
        } else {
            size
        };
        let count = (size / 8).min(4096) as usize;
        let mut values = KVVec::with_capacity(count, GFP_KERNEL).ok()?;
        values.resize(count, 0, GFP_KERNEL).ok()?;
        KBox::new(
            Self {
                lock: Opaque::uninit(),
                state: UnsafeCell::new(State {
                    values,
                    waiters: Waiters::new(),
                }),
                rm: RmHandles {
                    client: 0,
                    surface: 0,
                    semaphore: 0,
                    maximum: 0,
                },
            },
            GFP_KERNEL,
        )
        .ok()
    }

    fn publish(sem: KBox<Self>) -> *mut Self {
        let raw = KBox::into_raw(sem);
        unsafe {
            bindings::__spin_lock_init(
                (*raw).lock.get(),
                c"nv_rs_kms_semsurf".as_ptr().cast(),
                static_lock_class!().as_ptr(),
            );
        }
        raw
    }

    fn with_state<T>(&self, action: impl FnOnce(&mut State) -> T) -> T {
        let _guard = Guard::acquire(self.lock.get());
        // The IRQ-safe lock serializes access to the semaphore values and waiter list.
        action(unsafe { &mut *self.state.get() })
    }
}

#[no_mangle]
extern "C" fn kms_semsurf_create(_: *mut c_void, size: u64) -> *mut Semaphore {
    Semaphore::create(size).map_or(ptr::null_mut(), Semaphore::publish)
}

#[no_mangle]
extern "C" fn kms_semsurf_import_client(
    client: u32,
    source_client: u32,
    source: u32,
    size: u64,
) -> *mut Semaphore {
    let Some(mut sem) = Semaphore::create(size) else {
        return ptr::null_mut();
    };
    if client == 0 || source_client == 0 || source == 0 {
        return Semaphore::publish(sem);
    }
    let duplicate = 0x000b_0000 | (kms_next_handle() as u32 & 0xffff);
    if unsafe { kms_rm_dup(client, SUBDEVICE, duplicate, source_client, source, 0) } == 0 {
        let mut memory = [0u32; 2];
        sem.rm.client = client;
        sem.rm.surface = duplicate;
        let rc =
            unsafe { kms_rm_control(client, duplicate, 0x00da0001, memory.as_mut_ptr().cast(), 8) };
        if rc == 0 {
            [sem.rm.semaphore, sem.rm.maximum] = memory;
        }
    }
    Semaphore::publish(sem)
}

#[no_mangle]
unsafe extern "C" fn kms_semsurf_destroy(device: *mut c_void, raw: *mut Semaphore) {
    if raw.is_null() {
        return;
    }
    // The KAPI caller has retired its semaphore references before destruction.
    let sem = unsafe { KBox::from_raw(raw) };
    let pending = sem.with_state(|state| core::mem::replace(&mut state.waiters, Waiters::new()));
    drop(pending);
    let handles = &sem.rm;
    if !device.is_null() && handles.client != 0 {
        unsafe {
            if handles.maximum != 0 && handles.maximum != handles.semaphore {
                kms_rm_free(handles.client, DEVICE, handles.maximum);
            }
            if handles.semaphore != 0 {
                kms_rm_free(handles.client, DEVICE, handles.semaphore);
            }
            if handles.surface != 0 {
                kms_rm_free(handles.client, SUBDEVICE, handles.surface);
            }
        }
    }
}

unsafe extern "Rust" {
    safe fn nv_rs_modeset_read_semsurf(client: u32, surface: u32, index: u64) -> Result<u64, i32>;
}

fn read_value(sem: &Semaphore, index: u64) -> Result<u64, i32> {
    if sem.rm.client != 0 && sem.rm.surface != 0 {
        return nv_rs_modeset_read_semsurf(sem.rm.client, sem.rm.surface, index);
    }
    let slot = usize::try_from(index).map_err(|_| EINVAL)?;
    sem.with_state(|state| state.values.get(slot).copied().ok_or(EINVAL))
}

#[no_mangle]
unsafe extern "C" fn kms_semsurf_read(raw: *mut Semaphore, index: u64, out: *mut u64) -> i32 {
    // SAFETY: The fence retains the semaphore and provides a writable output slot.
    let (Some(sem), Some(out)) = (unsafe { raw.as_ref() }, unsafe { out.as_mut() }) else {
        return EINVAL;
    };
    match read_value(sem, index) {
        Ok(value) => {
            *out = value;
            0
        }
        Err(error) => error,
    }
}

#[no_mangle]
unsafe extern "C" fn kms_semsurf_signal(raw: *mut Semaphore, index: u64, value: u64) -> i32 {
    let (Some(sem), Ok(index)) = (unsafe { raw.as_ref() }, usize::try_from(index)) else {
        return EINVAL;
    };
    let Some(mut ready) = sem.with_state(|state| {
        *state.values.get_mut(index)? = value;
        Some(
            state
                .waiters
                .take_matching(|waiter| waiter.index == index && value >= waiter.threshold),
        )
    }) else {
        return EINVAL;
    };
    let obj = u64::from(sem.rm.surface);
    semsurf(Sem::SetValue, obj, index as u64, value, 0, 0);
    while let Some(waiter) = ready.pop() {
        semsurf(Sem::WaiterFire, obj, index as u64, waiter.threshold, waiter.id as u64, 0);
        let callback = waiter.callback;
        let ctx = waiter.ctx;
        drop(waiter);
        if let Some(callback) = callback {
            unsafe { callback(ctx, 0) };
        }
    }
    0
}

#[no_mangle]
unsafe extern "C" fn kms_semsurf_register_waiter(
    raw: *mut Semaphore,
    index: u64,
    threshold: u64,
    callback: Option<Callback>,
    ctx: *mut c_void,
    out: *mut *mut c_void,
) -> i32 {
    let (Some(sem), Ok(index)) = (unsafe { raw.as_ref() }, usize::try_from(index)) else {
        return EINVAL;
    };
    if out.is_null() || !sem.with_state(|state| index < state.values.len()) {
        return EINVAL;
    }
    unsafe { out.write(ptr::null_mut()) };
    let Ok(mut waiter) = KBox::new(
        Waiter {
            next: ptr::null_mut(),
            id: 0,
            index,
            threshold,
            callback,
            ctx,
        },
        GFP_KERNEL,
    ) else {
        return ENOMEM;
    };
    let id = loop {
        let id = NEXT_WAITER.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
        if id != 0 {
            break id;
        }
    };
    waiter.id = id;
    let status = sem.with_state(|state| {
        let Some(&value) = state.values.get(index) else {
            return Err(EINVAL);
        };
        if value >= threshold {
            return Ok(Some(waiter));
        }
        unsafe { out.write(id as *mut c_void) };
        state.waiters.append(waiter);
        Ok(None)
    });
    let rc = match status {
        Ok(None) => 0,
        Ok(Some(_waiter)) => 1,
        Err(rc) => rc,
    };
    semsurf(Sem::WaiterRegister, u64::from(sem.rm.surface), index as u64, threshold, id as u64, rc);
    rc
}

#[no_mangle]
unsafe extern "C" fn kms_semsurf_cancel_waiter(raw: *mut Semaphore, token: *mut c_void) -> bool {
    let Some(sem) = (unsafe { raw.as_ref() }) else {
        return false;
    };
    if token.is_null() {
        return false;
    }
    let removed = sem.with_state(|state| {
        state
            .waiters
            .take_matching(|waiter| waiter.id == token as usize)
    });
    !removed.head.is_null()
}
