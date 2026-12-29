// SPDX-License-Identifier: MIT

//! One registry per display. The worker takes only the registry lock, never
//! the NVKMS owner or file mutex. Unlink before releasing the RM reference.

use super::{policy, Head, Vblank, EINVAL, ENOMEM, EOPNOTSUPP, HEADS};
use crate::modeset_hw_commit_native::{memory::SemaphoreMap, Display};
use core::{
    cell::UnsafeCell,
    ffi::c_void,
    ptr,
    sync::atomic::{AtomicBool, Ordering},
};
use kernel::{
    alloc::{flags::GFP_KERNEL, KBox},
    bindings, static_lock_class,
    types::Opaque,
};

#[repr(C)]
struct Record {
    accel: u32,
    request: u32,
    flags: u32,
    semaphore: u32,
    count: u64,
}

const _: () = assert!(core::mem::size_of::<Record>() == 24);

#[derive(Clone, Copy, Default)]
struct Previous {
    request: u32,
    release: u64,
    observed: u64,
}

impl Previous {
    /// # Safety
    /// The mapping is pinned and the control mutex serializes CPU writes.
    unsafe fn update(&mut self, data: *mut Record, count: u64, accel: bool) {
        if !accel && count == self.observed {
            // Physical watchdog and initial work are not hardware frames.
            return;
        }
        self.observed = count;
        // SAFETY: RM pins the 8-byte aligned surface. Observe the request
        // before reading its flags and publish the count before the release.
        unsafe {
            let request = if accel {
                (&raw const (*data).accel).read_volatile()
            } else {
                (&raw const (*data).request).read_volatile()
            };
            bindings::mb();
            let action = if accel {
                policy::VBLANK_SEM_RELEASE
            } else {
                let flags = (&raw const (*data).flags).read_volatile();
                policy::vblank_sem_action(request, self.request, flags, count, self.release)
            };
            if action != policy::VBLANK_SEM_SKIP {
                (&raw mut (*data).count).write_volatile(count);
            }
            if action == policy::VBLANK_SEM_RELEASE {
                bindings::mb();
                (&raw mut (*data).semaphore).write_volatile(request);
                self.request = request;
                self.release = count;
            }
        }
    }
}

struct Control {
    next: *mut Control,
    owner: *const c_void,
    display: u32,
    handle: u32,
    mapping: Option<SemaphoreMap>,
    previous: [Previous; HEADS],
}

impl Control {
    // Called under the registry mutex for regular and final releases.
    fn update(&mut self, head: &Head, count: u64, accel: bool, removing: bool) {
        let Some(mapping) = self.mapping.as_ref() else {
            return;
        };
        if removing && mapping.uses_bar1() {
            return;
        }
        let index = head.index as usize;
        // SAFETY: publication validated four aligned records. The registry
        // mutex excludes concurrent unmap and the BAR1 removal barrier.
        unsafe {
            self.previous[index].update(mapping.address.cast::<Record>().add(index), count, accel);
        }
    }
}

pub(crate) struct Controls {
    lock: Opaque<bindings::mutex>,
    list: UnsafeCell<*mut Control>,
    active: AtomicBool,
    removing: AtomicBool,
    bar1_blocked: AtomicBool,
}

impl Controls {
    pub(super) fn init(&self) {
        // SAFETY: The zeroed Vblank owner is pinned before init.
        unsafe {
            bindings::__mutex_init(
                self.lock.get(),
                c"nv_rs_vblank_sem".as_ptr().cast(),
                static_lock_class!().as_ptr(),
            );
        }
    }

    pub(super) fn destroy(&self) {
        // SAFETY: Every owner has been canceled and the worker has joined.
        unsafe { bindings::mutex_destroy(self.lock.get()) };
    }

    pub(super) fn active(&self) -> bool {
        self.active.load(Ordering::Acquire)
    }

    fn locked<T>(&self, work: impl FnOnce(&mut *mut Control) -> T) -> T {
        // SAFETY: The mutex exclusively protects all list links and nodes.
        unsafe {
            bindings::mutex_lock(self.lock.get());
            let result = work(&mut *self.list.get());
            bindings::mutex_unlock(self.lock.get());
            result
        }
    }

    pub(crate) fn set_bar1_blocked(&self, blocked: bool) {
        self.locked(|_| self.bar1_blocked.store(blocked, Ordering::Release));
    }

    pub(crate) fn begin_remove(&self) {
        self.locked(|_| self.removing.store(true, Ordering::Release));
    }

    pub(crate) fn reserve(&self, owner: *const c_void, display: u32) -> Result<u32, i32> {
        let mut control = KBox::new(
            Control {
                next: ptr::null_mut(),
                owner,
                display,
                handle: 1,
                mapping: None,
                previous: [Previous::default(); HEADS],
            },
            GFP_KERNEL,
        )
        .map_err(|_| ENOMEM)?;
        self.locked(|list| {
            // Keep handles sorted so the lowest free per-owner handle is
            // found in one pass, including any outstanding reply copies.
            let mut link = list;
            // SAFETY: No other writer can reassign a link or free its node.
            while let Some(node) = unsafe { (*link).as_mut() } {
                if node.handle > control.handle {
                    break;
                }
                if node.owner == owner && node.display == display && node.handle == control.handle {
                    control.handle = control.handle.checked_add(1).ok_or(ENOMEM)?;
                }
                link = &mut node.next;
            }
            let handle = control.handle;
            control.next = *link;
            *link = KBox::into_raw(control);
            Ok(handle)
        })
    }

    // None removes every pending and published control for an owner. A
    // DISABLE can only see a published control, never an ENABLE reservation.
    fn unlink(
        &self,
        heads: &[Head; HEADS],
        owner: *const c_void,
        target: Option<(u32, u32, bool)>,
    ) -> bool {
        let mut dropped = ptr::null_mut();
        self.locked(|list| {
            let mut link = list;
            let mut active = false;
            // SAFETY: Relink exclusively under the registry mutex. Detached
            // entries are now private and their RM frees run after unlock.
            unsafe {
                while !(*link).is_null() {
                    let raw = *link;
                    let node = &mut *raw;
                    let matches = node.owner == owner
                        && target.is_none_or(|(d, h, published)| {
                            node.display == d
                                && node.handle == h
                                && node.mapping.is_some() == published
                        });
                    if matches {
                        // Disable accelerates only this control, including the
                        // implicit disable on close. Reservations own no map.
                        let removing = self.removing.load(Ordering::Relaxed) || self.bar1_blocked.load(Ordering::Relaxed);
                        for head in heads {
                            node.update(head, head.sem_count(), true, removing);
                        }
                        *link = node.next;
                        node.next = dropped;
                        dropped = raw;
                    } else {
                        active |= node.mapping.is_some();
                        link = &mut node.next;
                    }
                }
            }
            self.active.store(active, Ordering::Release);
        });
        let found = !dropped.is_null();
        while !dropped.is_null() {
            // SAFETY: The nodes were exclusively detached above.
            let control = unsafe { KBox::from_raw(dropped) };
            dropped = control.next;
        }
        found
    }

    pub(super) fn process(&self, head: &Head, accel: bool) {
        self.locked(|list| {
            let mut link = *list;
            let count = head.sem_count();
            let removing = self.removing.load(Ordering::Relaxed) || self.bar1_blocked.load(Ordering::Relaxed);
            // SAFETY: all list links are protected by the registry mutex.
            while let Some(node) = unsafe { link.as_mut() } {
                node.update(head, count, accel, removing);
                link = node.next;
            }
        });
    }
}

impl Head {
    fn sem_count(&self) -> u64 {
        if self.physical.load(Ordering::Acquire) {
            self.irq_sequence.load(Ordering::SeqCst)
        } else {
            self.virtual_sequence.load(Ordering::Acquire)
        }
    }
}

impl Vblank {
    pub(super) fn cancel_controls(&self, owner: *const c_void) {
        self.controls.unlink(&self.heads, owner, None);
    }

    pub(crate) fn remove_control(
        &self,
        owner: *const c_void,
        display: u32,
        handle: u32,
        published: bool,
    ) -> bool {
        self.controls
            .unlink(&self.heads, owner, Some((display, handle, published)))
    }

    pub(crate) fn check_irqs(&self, display: &Display) -> Result<(), i32> {
        if self.controls.removing.load(Ordering::Acquire) {
            return Err(EINVAL);
        }
        let physical = display.has_physical_connectors();
        for head in self.heads.iter().take(display.num_heads as usize) {
            if physical && !head.rearm() {
                return Err(EOPNOTSUPP);
            }
            head.physical.store(physical, Ordering::Release);
        }
        Ok(())
    }

    pub(crate) fn publish_control(
        &self,
        owner: *const c_void,
        display: u32,
        handle: u32,
        mapping: SemaphoreMap,
    ) -> Result<(), i32> {
        // Keep failed imports outside the closure so their RM cleanup runs
        // after the registry mutex is released.
        let mut pending = Some(mapping);
        self.controls.locked(|list| {
            if self.controls.removing.load(Ordering::Relaxed) {
                return Err(EINVAL);
            }
            let mut link = *list;
            // SAFETY: The lock covers both publication and worker access.
            while let Some(node) = unsafe { link.as_mut() } {
                if node.owner == owner
                    && node.display == display
                    && node.handle == handle
                    && node.mapping.is_none()
                {
                    for (head, previous) in self.heads.iter().zip(&mut node.previous) {
                        let count = head.sem_count();
                        previous.release = count;
                        previous.observed = count;
                    }
                    node.mapping = pending.take();
                    self.controls.active.store(true, Ordering::Release);
                    return Ok(());
                }
                link = node.next;
            }
            Err(EINVAL)
        })?;
        for head in &self.heads {
            if head.semaphore_active() {
                head.queue_next();
            }
        }
        Ok(())
    }

    pub(crate) fn accelerate(&self, mask: u32) {
        for head in &self.heads {
            if mask & (1 << head.index) != 0 {
                self.controls.process(head, true);
            }
        }
    }
}
