// SPDX-License-Identifier: MIT

//! Vblank timing, per-head sequence numbers, and IRQ callback ownership.

use core::{
    cell::UnsafeCell,
    ffi::c_void,
    mem::offset_of,
    ptr,
    sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, AtomicUsize, Ordering},
};
use kernel::{
    alloc::{flags::GFP_KERNEL, KBox},
    bindings,
    ffi::c_ulong,
    static_lock_class,
    types::Opaque,
};

const EINVAL: i32 = -(bindings::EINVAL as i32);
const EOPNOTSUPP: i32 = -(bindings::EOPNOTSUPP as i32);
const ENOMEM: i32 = -(bindings::ENOMEM as i32);
const HEADS: usize = 4;
const UNBOUND: i32 = bindings::wq_misc_consts_WORK_CPU_UNBOUND as i32;
const DEFAULT_FRAME_MS: u32 = 16;

unsafe extern "C" {
    fn nv_rs_modeset_workqueue() -> *mut bindings::workqueue_struct;
    fn nv_rs_nvkms_arm_unicast(file: *mut core::ffi::c_void) -> i32;
    fn nv_rs_nvkms_signal_unicast(file: *mut core::ffi::c_void);
    fn nv_rs_modeset_notify_vblank(gpu: u32, head: u32);
    fn nv_rs_modeset_notify_hotplug(gpu: u32, mask: u32);
    fn nv_rs_modeset_register_irq_callback(
        kind: u32,
        gpu: u32,
        head_or_mask: u32,
        line: u32,
        callback: c_ulong,
        data: c_ulong,
    ) -> i32;
    fn nv_rs_modeset_unregister_irq_callback(slot: u32) -> bool;
}

struct Waiter {
    next: *mut Waiter,
    event: *mut bindings::file,
    owner: *const c_void,
    // Virtual waiters have no IRQ sequence requirement.
    armed_irq: Option<u64>,
}

#[derive(Clone, Copy)]
enum Waiters {
    Ready,
    Owner(*const c_void),
    All,
}

struct Head {
    waiters_lock: Opaque<bindings::mutex>,
    delivery_lock: Opaque<bindings::mutex>,
    waiters: UnsafeCell<*mut Waiter>,
    pending: AtomicBool,
    irq_sequence: AtomicU64,
    work: Opaque<bindings::delayed_work>,
    gpu: u32,
    index: u32,
    enabled: AtomicBool,
    hardware_seen: AtomicBool,
    irq_slot: AtomicI32,
    frame_jiffies: AtomicUsize,
    display: AtomicU32,
    sequence: AtomicU32,
    flips: AtomicU32,
}

impl Head {
    unsafe fn init(raw: *mut Self, gpu: u32, index: u32) {
        unsafe {
            ptr::addr_of_mut!((*raw).gpu).write(gpu);
            ptr::addr_of_mut!((*raw).index).write(index);
            (*raw).irq_slot.store(-1, Ordering::Relaxed);
            (*raw).frame_jiffies.store(
                bindings::__msecs_to_jiffies(DEFAULT_FRAME_MS).max(1),
                Ordering::Relaxed,
            );
            bindings::__mutex_init(
                (*raw).waiters_lock.get(),
                c"nv_rs_vblank_waiters".as_ptr().cast(),
                static_lock_class!().as_ptr(),
            );
            bindings::__mutex_init(
                (*raw).delivery_lock.get(),
                c"nv_rs_vblank_delivery".as_ptr().cast(),
                static_lock_class!().as_ptr(),
            );
            let work = (*raw).work.get();
            bindings::init_work_with_key(
                &raw mut (*work).work,
                Some(vblank_work),
                false,
                c"nv_rs_vblank".as_ptr().cast(),
                static_lock_class!().as_ptr(),
            );
            bindings::timer_init_key(
                &raw mut (*work).timer,
                Some(bindings::delayed_work_timer_fn),
                bindings::TIMER_IRQSAFE,
                c"nv_rs_vblank_timer".as_ptr().cast(),
                static_lock_class!().as_ptr(),
            );
        }
    }

    fn queue(&self, delay: usize) {
        let queue = unsafe { nv_rs_modeset_workqueue() };
        if !queue.is_null() {
            unsafe { bindings::queue_delayed_work_on(UNBOUND, queue, self.work.get(), delay) };
        }
    }

    // Called under delivery_lock to synchronize delivery and owner teardown.
    fn take_waiters(&self, selection: Waiters) -> *mut Waiter {
        let mut ready = ptr::null_mut();
        unsafe {
            bindings::mutex_lock(self.waiters_lock.get());
            let irq = self.irq_sequence.load(Ordering::SeqCst);
            let mut link = self.waiters.get();
            while let Some(waiter) = (*link).as_mut() {
                let matches = match selection {
                    Waiters::Owner(owner) => waiter.owner == owner,
                    Waiters::Ready => waiter.armed_irq != Some(irq),
                    Waiters::All => true,
                };
                if matches {
                    let detached = *link;
                    *link = waiter.next;
                    waiter.next = ready;
                    ready = detached;
                } else {
                    link = &raw mut waiter.next;
                }
            }
            self.pending
                .store(!(*self.waiters.get()).is_null(), Ordering::SeqCst);
            // Pair with the IRQ path so a new IRQ after this pass's sequence
            // snapshot causes another delivery pass.
            if matches!(selection, Waiters::Ready)
                && self.pending.load(Ordering::SeqCst)
                && self.irq_sequence.load(Ordering::SeqCst) != irq
            {
                self.queue(0);
            }
            bindings::mutex_unlock(self.waiters_lock.get());
        }
        ready
    }

    fn frame_delay(&self) -> usize {
        self.frame_jiffies.load(Ordering::Relaxed).max(1)
    }

    fn queue_next(&self) {
        let delay = self.frame_delay();
        let delay = if self.hardware_seen.swap(false, Ordering::Relaxed) {
            (delay * 4).max(unsafe { bindings::__msecs_to_jiffies(100) })
        } else {
            delay
        };
        self.queue(delay);
    }
}

pub(crate) struct Vblank {
    hotplug_irq: AtomicI32,
    heads: [Head; HEADS],
}

impl Vblank {
    fn head(&self, index: u32) -> Option<&Head> {
        self.heads.get(index as usize)
    }
}

fn retire_waiters(mut raw: *mut Waiter, notify: bool) {
    while !raw.is_null() {
        // The worker or teardown detached each waiter under the head lock.
        let waiter = unsafe { KBox::from_raw(raw) };
        raw = waiter.next;
        unsafe {
            if notify {
                nv_rs_nvkms_signal_unicast(waiter.event.cast());
            }
            bindings::fput(waiter.event);
        }
    }
}

unsafe extern "C" fn vblank_work(work: *mut bindings::work_struct) {
    let raw = unsafe {
        work.cast::<u8>()
            .sub(offset_of!(Head, work) + offset_of!(bindings::delayed_work, work))
            .cast::<Head>()
    };
    let head = unsafe { &*raw };
    unsafe { bindings::mutex_lock(head.delivery_lock.get()) };
    retire_waiters(head.take_waiters(Waiters::Ready), true);
    unsafe { bindings::mutex_unlock(head.delivery_lock.get()) };
    if head.enabled.load(Ordering::Acquire) {
        head.sequence.fetch_add(1, Ordering::Relaxed);
        unsafe { nv_rs_modeset_notify_vblank(head.gpu, head.index) };
        if head.enabled.load(Ordering::Acquire) {
            head.queue_next();
        }
    }
}

unsafe extern "C" fn vblank_irq(data: c_ulong, index: u32) {
    let Some(head) = (unsafe { (data as *const Head).as_ref() }) else {
        return;
    };
    if head.index != index {
        return;
    }
    head.hardware_seen.store(true, Ordering::Relaxed);
    head.irq_sequence.fetch_add(1, Ordering::SeqCst);
    if !head.enabled.load(Ordering::Acquire) && !head.pending.load(Ordering::SeqCst) {
        return;
    }
    let queue = unsafe { nv_rs_modeset_workqueue() };
    if !queue.is_null() {
        unsafe { bindings::mod_delayed_work_on(UNBOUND, queue, head.work.get(), 0) };
    }
}

unsafe extern "C" fn hotplug_irq(data: c_ulong, mask: u32) {
    unsafe { nv_rs_modeset_notify_hotplug(data as u32, mask) };
}

#[no_mangle]
extern "C" fn kms_vblank_alloc(gpu: u32) -> *mut Vblank {
    let Ok(mut state) = KBox::<Vblank>::new_uninit(GFP_KERNEL) else {
        return ptr::null_mut();
    };
    // Atomic integers and booleans accept zero; Opaque stores uninitialized Linux work.
    unsafe {
        let raw = state.as_mut_ptr();
        raw.write_bytes(0, 1);
        (*raw).hotplug_irq.store(-1, Ordering::Relaxed);
        let heads = (&raw mut (*raw).heads).cast::<Head>();
        for index in 0..HEADS {
            Head::init(heads.add(index), gpu, index as u32);
        }
        KBox::into_raw(state.assume_init())
    }
}

#[no_mangle]
unsafe extern "C" fn kms_vblank_register_irqs(raw: *mut Vblank, gpu: u32, count: u32) {
    let state = unsafe { &*raw };
    let slot = unsafe {
        nv_rs_modeset_register_irq_callback(
            1,
            gpu,
            u32::MAX,
            0,
            hotplug_irq as *const () as c_ulong,
            gpu as c_ulong,
        )
    };
    state.hotplug_irq.store(slot, Ordering::Relaxed);
    for head in state.heads.iter().take(count as usize) {
        let slot = unsafe {
            nv_rs_modeset_register_irq_callback(
                2,
                gpu,
                head.index,
                0,
                vblank_irq as *const () as c_ulong,
                ptr::from_ref(head) as c_ulong,
            )
        };
        head.irq_slot.store(slot, Ordering::Relaxed);
    }
}

#[no_mangle]
unsafe extern "C" fn kms_vblank_destroy(raw: *mut Vblank) {
    let Some(state) = (unsafe { raw.as_ref() }) else {
        return;
    };
    for head in &state.heads {
        head.enabled.store(false, Ordering::Release);
        let slot = head.irq_slot.load(Ordering::Relaxed);
        if slot >= 0 {
            unsafe { nv_rs_modeset_unregister_irq_callback(slot as u32) };
        }
    }
    let slot = state.hotplug_irq.load(Ordering::Relaxed);
    if slot >= 0 {
        unsafe { nv_rs_modeset_unregister_irq_callback(slot as u32) };
    }
    for head in &state.heads {
        unsafe { bindings::cancel_delayed_work_sync(head.work.get()) };
        retire_waiters(head.take_waiters(Waiters::All), false);
        unsafe { bindings::mutex_destroy(head.delivery_lock.get()) };
        unsafe { bindings::mutex_destroy(head.waiters_lock.get()) };
    }
    // IRQ unregistration joins callbacks and cancel_delayed_work_sync joins the worker.
    drop(unsafe { KBox::from_raw(raw) });
}

// The caller holds the device alive. Ownership of the event reference transfers
// to the waiter only when the function succeeds.
#[no_mangle]
unsafe extern "C" fn kms_vblank_arm_event(
    raw: *mut Vblank,
    index: u32,
    hardware: bool,
    owner: *const c_void,
    event: *mut c_void,
) -> i32 {
    let Some(head) = (unsafe { &*raw }).head(index) else {
        return EINVAL;
    };
    if hardware && head.irq_slot.load(Ordering::Relaxed) < 0 {
        return EOPNOTSUPP;
    }
    let Ok(mut waiter) = KBox::new(
        Waiter {
            next: ptr::null_mut(),
            event: event.cast(),
            owner,
            armed_irq: None,
        },
        GFP_KERNEL,
    ) else {
        return ENOMEM;
    };
    let rc = unsafe { nv_rs_nvkms_arm_unicast(event) };
    if rc != 0 {
        return rc;
    }
    unsafe {
        bindings::mutex_lock(head.waiters_lock.get());
        let irq = head.irq_sequence.load(Ordering::SeqCst);
        waiter.armed_irq = hardware.then_some(irq);
        waiter.next = *head.waiters.get();
        *head.waiters.get() = KBox::into_raw(waiter);
        head.pending.store(true, Ordering::SeqCst);
        if !hardware {
            head.queue(head.frame_delay());
        } else if irq != head.irq_sequence.load(Ordering::SeqCst) {
            head.queue(0);
        }
        bindings::mutex_unlock(head.waiters_lock.get());
    }
    0
}

#[no_mangle]
unsafe extern "C" fn kms_vblank_cancel_owner(raw: *mut Vblank, owner: *const c_void) {
    let state = unsafe { &*raw };
    for head in &state.heads {
        unsafe { bindings::mutex_lock(head.delivery_lock.get()) };
        retire_waiters(head.take_waiters(Waiters::Owner(owner)), false);
        unsafe { bindings::mutex_unlock(head.delivery_lock.get()) };
    }
}

#[no_mangle]
unsafe extern "C" fn kms_vblank_enable_native(raw: *mut Vblank, index: u32) -> i32 {
    let Some(head) = (unsafe { &*raw }).head(index) else {
        return EINVAL;
    };
    head.hardware_seen.store(false, Ordering::Relaxed);
    if !head.enabled.swap(true, Ordering::AcqRel) {
        head.queue_next();
    }
    0
}

#[no_mangle]
unsafe extern "C" fn kms_vblank_disable_native(raw: *mut Vblank, index: u32) {
    if let Some(head) = (unsafe { &*raw }).head(index) {
        head.enabled.store(false, Ordering::Release);
    }
}

#[no_mangle]
unsafe extern "C" fn kms_vblank_record_flip(
    raw: *mut Vblank,
    index: u32,
    display: u32,
    enable: bool,
    clock_khz: u32,
    htotal: u32,
    vtotal: u32,
    flags: u32,
) {
    let Some(head) = (unsafe { &*raw }).head(index) else {
        return;
    };
    head.display.store(display, Ordering::Relaxed);
    if enable {
        let delay = if htotal == 0 || vtotal == 0 || clock_khz == 0 {
            unsafe { bindings::__msecs_to_jiffies(DEFAULT_FRAME_MS) }.max(1)
        } else {
            let mut ticks = u64::from(htotal) * u64::from(vtotal) * u64::from(bindings::HZ);
            let mut clock_hz = u64::from(clock_khz) * 1000;
            if flags & (1 << 4) != 0 {
                clock_hz *= 2;
            }
            if flags & (1 << 5) != 0 {
                ticks *= 2;
            }
            ((ticks + clock_hz / 2) / clock_hz).max(1) as usize
        };
        head.frame_jiffies.store(delay, Ordering::Relaxed);
        head.flips.fetch_add(1, Ordering::Relaxed);
    }
}

#[no_mangle]
unsafe extern "C" fn kms_vblank_get_crc_native(
    raw: *mut Vblank,
    index: u32,
    compositor: *mut u32,
    raster: *mut u32,
    output: *mut u32,
) -> i32 {
    let Some(head) = (unsafe { &*raw }).head(index) else {
        return EINVAL;
    };
    unsafe {
        if !compositor.is_null() {
            compositor.write(head.flips.load(Ordering::Relaxed) ^ 0x5a5a_0000);
        }
        if !raster.is_null() {
            raster.write(head.sequence.load(Ordering::Relaxed));
        }
        if !output.is_null() {
            output.write(head.display.load(Ordering::Relaxed));
        }
    }
    0
}
