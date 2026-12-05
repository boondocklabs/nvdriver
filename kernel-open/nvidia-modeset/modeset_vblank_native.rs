// SPDX-License-Identifier: MIT

//! Vblank timing, per-head sequence numbers, and IRQ callback ownership.

use core::{
    mem::offset_of,
    ptr,
    sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering},
};
use kernel::{
    alloc::{flags::GFP_KERNEL, KBox},
    bindings,
    ffi::c_ulong,
    static_lock_class,
    types::Opaque,
};

const EINVAL: i32 = -(bindings::EINVAL as i32);
const HEADS: usize = 4;
const UNBOUND: i32 = bindings::wq_misc_consts_WORK_CPU_UNBOUND as i32;
const DEFAULT_FRAME_MS: u32 = 16;

unsafe extern "C" {
    fn nv_rs_modeset_workqueue() -> *mut bindings::workqueue_struct;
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

struct Head {
    work: Opaque<bindings::delayed_work>,
    gpu: u32,
    index: u32,
    enabled: AtomicBool,
    hardware_seen: AtomicBool,
    irq_slot: AtomicI32,
    frame_ms: AtomicU32,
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
            (*raw).frame_ms.store(DEFAULT_FRAME_MS, Ordering::Relaxed);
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

    fn queue_next(&self) {
        let queue = unsafe { nv_rs_modeset_workqueue() };
        if !queue.is_null() {
            unsafe {
                let delay =
                    bindings::__msecs_to_jiffies(self.frame_ms.load(Ordering::Relaxed)).max(1);
                let delay = if self.hardware_seen.swap(false, Ordering::Relaxed) {
                    (delay * 4).max(bindings::__msecs_to_jiffies(100))
                } else {
                    delay
                };
                bindings::queue_delayed_work_on(UNBOUND, queue, self.work.get(), delay);
            }
        }
    }
}

struct Vblank {
    hotplug_irq: AtomicI32,
    heads: [Head; HEADS],
}

impl Vblank {
    fn head(&self, index: u32) -> Option<&Head> {
        self.heads.get(index as usize)
    }
}

unsafe extern "C" fn vblank_work(work: *mut bindings::work_struct) {
    let raw = unsafe {
        work.cast::<u8>()
            .sub(offset_of!(Head, work) + offset_of!(bindings::delayed_work, work))
            .cast::<Head>()
    };
    let head = unsafe { &*raw };
    if !head.enabled.load(Ordering::Acquire) {
        return;
    }
    head.sequence.fetch_add(1, Ordering::Relaxed);
    unsafe { nv_rs_modeset_notify_vblank(head.gpu, head.index) };
    if head.enabled.load(Ordering::Acquire) {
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
    if !head.enabled.load(Ordering::Acquire) {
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
    }
    // IRQ unregistration joins callbacks and cancel_delayed_work_sync joins the worker.
    drop(unsafe { KBox::from_raw(raw) });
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
        unsafe { bindings::cancel_delayed_work(head.work.get()) };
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
) {
    let Some(head) = (unsafe { &*raw }).head(index) else {
        return;
    };
    head.display.store(display, Ordering::Relaxed);
    if enable {
        let pixels = u64::from(htotal).wrapping_mul(u64::from(vtotal));
        let frame_ms = pixels.checked_div(u64::from(clock_khz)).unwrap_or(0);
        let delay = if (2..=33).contains(&frame_ms) {
            frame_ms as u32
        } else {
            DEFAULT_FRAME_MS
        };
        head.frame_ms.store(delay, Ordering::Relaxed);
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
