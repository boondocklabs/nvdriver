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

#[path = "../../src/nvidia/src/nvkms/vblank.rs"]
pub(crate) mod policy;
#[cfg(nv_rs_modeset_unified)]
#[path = "modeset_vblank_sem.rs"]
pub(crate) mod semaphore;

unsafe extern "Rust" {
    safe fn nv_rs_modeset_rearm_vblank_intr(gpu: u32, head: u32) -> i32;
}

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
        armed: *mut bool,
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

fn frame_ticks(clock_khz: u32, htotal: u32, vtotal: u32, flags: u32, frequency: u32) -> Option<u64> {
    if clock_khz == 0 || !(1..=65535).contains(&htotal) || !(1..=65535).contains(&vtotal) {
        return None;
    }
    let mut ticks = u64::from(htotal) * u64::from(vtotal) * u64::from(frequency);
    let mut hz = u64::from(clock_khz) * 1000;
    if flags & (1 << 4) != 0 { hz *= 2; }
    if flags & (1 << 5) != 0 { ticks *= 2; }
    Some(((ticks + hz / 2) / hz).max(1))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tick {
    Early,
    Waiters,
    Frame,
}

struct VirtualClock {
    deadline: u64,
    next_frame: u64,
    period: u64,
}

impl VirtualClock {
    fn set_period(&mut self, now: u64, period: u64, pending: bool) {
        let period = period.max(1_000_000);
        if period == self.period { return; }
        self.period = period;
        if self.deadline != 0 {
            let next = now.saturating_add(period);
            if pending && self.deadline < next {
                // Keep a one-shot due under the previous mode without
                // reporting an early physical frame to DRM.
                self.next_frame = next;
            } else {
                self.next_frame = 0;
                self.deadline = next;
            }
        }
    }

    fn cancel_waiters(&mut self, periodic: bool) {
        if !periodic {
            self.deadline = 0;
        } else if self.next_frame != 0 {
            self.deadline = self.next_frame;
        }
        self.next_frame = 0;
    }

    fn tick(&mut self, now: u64, repeat: bool) -> Tick {
        if self.deadline == 0 || now < self.deadline {
            return Tick::Early;
        }
        let frame = if self.next_frame == 0 { self.deadline } else { self.next_frame };
        self.next_frame = 0;
        self.deadline = if !repeat || self.period == 0 {
            0
        } else if now < frame {
            frame
        } else {
            now.saturating_add(self.period - (now - frame) % self.period)
        };
        if now < frame { Tick::Waiters } else { Tick::Frame }
    }
}

const ABSOLUTE: bindings::hrtimer_mode = bindings::hrtimer_mode_HRTIMER_MODE_ABS;

struct Head {
    timer: Opaque<bindings::hrtimer>,
    timer_lock: Opaque<bindings::spinlock_t>,
    clock: UnsafeCell<VirtualClock>,
    waiters_lock: Opaque<bindings::mutex>,
    delivery_lock: Opaque<bindings::mutex>,
    waiters: UnsafeCell<*mut Waiter>,
    pending: AtomicBool,
    active: AtomicBool,
    physical: AtomicBool,
    #[cfg(nv_rs_modeset_unified)]
    controls: *const semaphore::Controls,
    virtual_sequence: AtomicU64,
    irq_sequence: AtomicU64,
    work: Opaque<bindings::delayed_work>,
    gpu: u32,
    index: u32,
    enabled: AtomicBool,
    hardware_seen: AtomicBool,
    irq_slot: AtomicI32,
    irq_armed: AtomicBool,
    frame_jiffies: AtomicUsize,
    display: AtomicU32,
    sequence: AtomicU32,
    flips: AtomicU32,
}

impl Head {
    unsafe fn init(raw: *mut Self, gpu: u32, index: u32) {
        unsafe {
            ptr::addr_of_mut!((*raw).gpu).write(gpu);
            if gpu == 0 {
                (*raw).clock.get().write(VirtualClock { deadline: 0, next_frame: 0, period: 16_000_000 });
                bindings::__spin_lock_init(
                    (*raw).timer_lock.get(), c"nv_rs_virtual_clock".as_ptr().cast(),
                    static_lock_class!().as_ptr(),
                );
                bindings::hrtimer_setup(
                    (*raw).timer.get(), Some(virtual_expired), bindings::CLOCK_MONOTONIC as _, ABSOLUTE,
                );
            }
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

    fn rearm(&self) -> bool {
        if self.irq_slot.load(Ordering::Acquire) >= 0 {
            let armed = nv_rs_modeset_rearm_vblank_intr(self.gpu, self.index) == 0;
            self.irq_armed.store(armed, Ordering::Release);
            return armed;
        }
        false
    }

    fn semaphore_active(&self) -> bool {
        #[cfg(nv_rs_modeset_unified)]
        {
            // SAFETY: The embedding Vblank joins this head's work and IRQs before destruction.
            self.active.load(Ordering::Acquire) && unsafe { &*self.controls }.active()
        }
        #[cfg(not(nv_rs_modeset_unified))]
        { false }
    }

    fn periodic(&self) -> bool {
        self.enabled.load(Ordering::Acquire) || self.semaphore_active()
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
            if self.gpu == 0 && matches!(selection, Waiters::Owner(_))
                && !self.pending.load(Ordering::SeqCst)
            {
                self.update_clock(|clock, _| clock.cancel_waiters(self.periodic()));
            }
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

    // Virtual heads alone own a timer. DRM can disable vblank from softirq.
    fn update_clock<T>(&self, update: impl FnOnce(&mut VirtualClock, u64) -> T) -> T {
        let _guard = super::modeset_semsurf_native::Guard::acquire(self.timer_lock.get());
        let clock = unsafe { &mut *self.clock.get() };
        let previous = clock.deadline;
        let result = update(clock, unsafe { bindings::ktime_get() as u64 });
        if clock.deadline != previous && clock.deadline != 0 {
            unsafe { bindings::hrtimer_start_range_ns(self.timer.get(), clock.deadline as i64, 0, ABSOLUTE) };
        }
        result
    }

    fn start_virtual(&self) {
        self.update_clock(|clock, now| {
            if clock.deadline == 0 && clock.period != 0
                && (self.periodic() || self.pending.load(Ordering::SeqCst))
            {
                clock.deadline = now.saturating_add(clock.period);
            }
            true
        });
    }

    fn frame_delay(&self) -> usize {
        self.frame_jiffies.load(Ordering::Relaxed).max(1)
    }

    fn queue_next(&self) {
        if self.gpu == 0 {
            self.start_virtual();
            return;
        }
        let delay = self.frame_delay();
        let delay = if self.hardware_seen.swap(false, Ordering::Relaxed) {
            delay.saturating_mul(4).max(unsafe { bindings::__msecs_to_jiffies(100) })
        } else {
            delay
        };
        self.queue(delay);
    }
}

pub(crate) struct Vblank {
    #[cfg(nv_rs_modeset_unified)]
    display: *const crate::modeset_hw_commit_native::Display,
    #[cfg(nv_rs_modeset_unified)]
    pub(crate) controls: semaphore::Controls,
    hotplug_irq: AtomicI32,
    hotplug_mask: AtomicU32,
    hotplug_work: Opaque<bindings::work_struct>,
    heads: [Head; HEADS],
}

impl Vblank {
    /// # Safety
    /// Before IRQ registration only. The display must stay pinned until
    /// kms_vblank_destroy returns, including throughout cancel_work_sync.
    #[cfg(nv_rs_modeset_unified)]
    pub(crate) unsafe fn bind_display(&mut self, display: &crate::modeset_hw_commit_native::Display) {
        self.display = ptr::from_ref(display);
    }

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

unsafe extern "C" fn virtual_expired(timer: *mut bindings::hrtimer) -> bindings::hrtimer_restart {
    // Destruction cancels this timer synchronously before draining delivery work.
    let head = unsafe { &*timer.byte_sub(offset_of!(Head, timer)).cast::<Head>() };
    head.queue(0);
    bindings::hrtimer_restart::HRTIMER_NORESTART
}

unsafe extern "C" fn vblank_work(work: *mut bindings::work_struct) {
    let raw = unsafe {
        work.cast::<u8>()
            .sub(offset_of!(Head, work) + offset_of!(bindings::delayed_work, work))
            .cast::<Head>()
    };
    let head = unsafe { &*raw };
    unsafe { bindings::mutex_lock(head.delivery_lock.get()) };
    let tick = if head.gpu == 0 {
        head.update_clock(|clock, now| clock.tick(now, head.periodic()))
    } else {
        Tick::Frame
    };
    if tick == Tick::Early {
        // SAFETY: The worker holds the head's delivery lock.
        unsafe { bindings::mutex_unlock(head.delivery_lock.get()) };
        return;
    }
    let waiters = head.take_waiters(Waiters::Ready);
    if tick == Tick::Frame {
        head.virtual_sequence.fetch_add(1, Ordering::Release);
        #[cfg(nv_rs_modeset_unified)]
        if head.semaphore_active() {
            // SAFETY: Vblank joins this work before freeing the registry.
            unsafe { &*head.controls }.process(head, false);
        }
    }
    // Stock publishes semaphore releases before unicast notifications.
    retire_waiters(waiters, true);
    // SAFETY: The worker holds the head's delivery lock.
    unsafe { bindings::mutex_unlock(head.delivery_lock.get()) };
    if tick == Tick::Frame && head.enabled.load(Ordering::Acquire) {
        head.sequence.fetch_add(1, Ordering::Relaxed);
        // SAFETY: Destruction joins this worker before callbacks are released.
        unsafe { nv_rs_modeset_notify_vblank(head.gpu, head.index) };
    }
    if head.gpu != 0 && head.periodic() {
        head.queue_next();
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
    if !head.periodic() && !head.pending.load(Ordering::SeqCst) {
        return;
    }
    let queue = unsafe { nv_rs_modeset_workqueue() };
    if !queue.is_null() {
        unsafe { bindings::mod_delayed_work_on(UNBOUND, queue, head.work.get(), 0) };
    }
}

unsafe extern "C" fn hotplug_irq(data: c_ulong, mask: u32) {
    // SAFETY: unregister joins the callback before cancellation and free.
    let state = unsafe { &*(data as *const Vblank) };
    state.hotplug_mask.fetch_or(mask, Ordering::Release);
    // Requeue even if work is currently running. Linux coalesces pending
    // requests. A probe waiting on AUX must never delay IRQ dispatch.
    unsafe {
        bindings::queue_work_on(UNBOUND, bindings::system_freezable_wq, state.hotplug_work.get());
    }
}

unsafe extern "C" fn hotplug_worker(work: *mut bindings::work_struct) {
    // SAFETY: Vblank owns this embedded work until cancel_work_sync returns.
    let state = unsafe { &*work.cast::<u8>().sub(offset_of!(Vblank, hotplug_work)).cast::<Vblank>() };
    let mask = state.hotplug_mask.swap(0, Ordering::Acquire);
    // SAFETY: bind_display pins the session through cancellation. Publish
    // fresh capabilities before DRM gets the event, including a zero-mask rescan.
    #[cfg(nv_rs_modeset_unified)]
    if let Some(display) = unsafe { state.display.as_ref() } {
        display.refresh_hotplug(mask);
    }
    unsafe { nv_rs_modeset_notify_hotplug(state.heads[0].gpu, mask) };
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
        bindings::init_work_with_key(
            (*raw).hotplug_work.get(), Some(hotplug_worker), false,
            c"nv_rs_hotplug".as_ptr().cast(), static_lock_class!().as_ptr(),
        );
        #[cfg(nv_rs_modeset_unified)]
        (*raw).controls.init();
        let heads = (&raw mut (*raw).heads).cast::<Head>();
        for index in 0..HEADS {
            Head::init(heads.add(index), gpu, index as u32);
            #[cfg(nv_rs_modeset_unified)]
            { (*heads.add(index)).controls = &raw const (*raw).controls; }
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
            raw as c_ulong,
            ptr::null_mut(),
        )
    };
    state.hotplug_irq.store(slot, Ordering::Relaxed);
    for head in state.heads.iter().take(count as usize) {
        let mut armed = false;
        let slot = unsafe {
            nv_rs_modeset_register_irq_callback(
                2,
                gpu,
                head.index,
                0,
                vblank_irq as *const () as c_ulong,
                ptr::from_ref(head) as c_ulong,
                &mut armed,
            )
        };
        head.irq_slot.store(slot, Ordering::Relaxed);
        head.irq_armed.store(slot >= 0 && armed, Ordering::Release);
    }
}

#[no_mangle]
unsafe extern "C" fn kms_vblank_destroy(raw: *mut Vblank) {
    let Some(state) = (unsafe { raw.as_ref() }) else {
        return;
    };
    for head in &state.heads {
        head.enabled.store(false, Ordering::Release);
        head.active.store(false, Ordering::Release);
        let slot = head.irq_slot.load(Ordering::Relaxed);
        if slot >= 0 {
            unsafe { nv_rs_modeset_unregister_irq_callback(slot as u32) };
        }
    }
    let slot = state.hotplug_irq.load(Ordering::Relaxed);
    if slot >= 0 {
        unsafe { nv_rs_modeset_unregister_irq_callback(slot as u32) };
    }
    // No new work can be submitted after the hotplug callback has joined.
    unsafe { bindings::cancel_work_sync(state.hotplug_work.get()) };
    for head in &state.heads {
        if head.gpu == 0 {
            head.update_clock(|clock, _| clock.cancel_waiters(false));
            unsafe { bindings::hrtimer_cancel(head.timer.get()) };
        }
        unsafe { bindings::cancel_delayed_work_sync(head.work.get()) };
        retire_waiters(head.take_waiters(Waiters::All), false);
        unsafe { bindings::mutex_destroy(head.delivery_lock.get()) };
        unsafe { bindings::mutex_destroy(head.waiters_lock.get()) };
    }
    // IRQ unregistration joins callbacks and cancel_delayed_work_sync joins the worker.
    #[cfg(nv_rs_modeset_unified)]
    state.controls.destroy();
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
    if hardware && !head.rearm() {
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
        bindings::mutex_lock(head.delivery_lock.get());
        bindings::mutex_lock(head.waiters_lock.get());
        let irq = head.irq_sequence.load(Ordering::SeqCst);
        waiter.armed_irq = hardware.then_some(irq);
        waiter.next = *head.waiters.get();
        *head.waiters.get() = KBox::into_raw(waiter);
        head.pending.store(true, Ordering::SeqCst);
        if head.gpu == 0 {
            head.start_virtual();
        } else if !hardware {
            head.queue(head.frame_delay());
        } else if irq != head.irq_sequence.load(Ordering::SeqCst) {
            head.queue(0);
        }
        bindings::mutex_unlock(head.waiters_lock.get());
        bindings::mutex_unlock(head.delivery_lock.get());
    }
    0
}

#[no_mangle]
unsafe extern "C" fn kms_vblank_cancel_owner(raw: *mut Vblank, owner: *const c_void) {
    let state = unsafe { &*raw };
    #[cfg(nv_rs_modeset_unified)]
    state.cancel_controls(owner);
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
    head.rearm();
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
        if head.gpu == 0 {
            head.update_clock(|clock, _| {
                // A timer already firing is harmless. The worker checks the deadline.
                if !head.pending.load(Ordering::SeqCst) && !head.periodic() {
                    clock.cancel_waiters(false);
                }
                true
            });
        }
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
    head.active.store(enable, Ordering::Release);
    if enable {
        if head.gpu == 0 {
            let period = frame_ticks(clock_khz, htotal, vtotal, flags, 1_000_000_000).unwrap_or(16_000_000);
            head.update_clock(|clock, now| {
                clock.set_period(now, period, head.pending.load(Ordering::SeqCst));
            });
        } else {
            let delay = frame_ticks(clock_khz, htotal, vtotal, flags, bindings::HZ as u32)
                .map_or_else(|| unsafe { bindings::__msecs_to_jiffies(DEFAULT_FRAME_MS) }.max(1),
                    |ticks| ticks as usize);
            head.frame_jiffies.store(delay, Ordering::Relaxed);
        }
        head.flips.fetch_add(1, Ordering::Relaxed);
        if head.semaphore_active() {
            head.queue_next();
        }
    }
}
