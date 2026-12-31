// SPDX-License-Identifier: MIT

//! Standalone KMS device ownership and the KAPI shared with the DRM module.

use super::{
    crc::FrameCrc,
    kms_hw_commit_head_native,
    memory::{self, Inventory, Memory},
    submit_control, HeadControl,
    session::{instance::{self, Candidate}, kms_display_close, kms_display_open, Display, GpuCaps},
    Commit, HeadState,
};
#[cfg(nv_rs_modeset_unified)]
use crate::modeset_connectors_native::{kms_get_edid_native, kms_query_connectors_native};
use core::{cell::UnsafeCell, ffi::c_void, ptr};
use kernel::{
    alloc::{flags::GFP_KERNEL, KBox},
    bindings, static_lock_class,
    types::Opaque,
};

// This adapter shares the connector layout with the NVKMS kind mappings.
#[cfg(not(nv_rs_modeset_unified))]
#[allow(dead_code)]
#[path = "modeset_connector_abi.rs"]
pub(super) mod connector;
#[cfg(nv_rs_modeset_unified)]
use crate::modeset_connectors_native::connector::{Connector, Signal, DP, EDP};
#[cfg(nv_rs_modeset_unified)]
use crate::modeset_semsurf_native::Semaphore;
#[cfg(nv_rs_modeset_unified)]
use crate::modeset_vblank_native::Vblank;
#[cfg(nv_rs_modeset_unified)]
use crate::DrmCallbacks;
#[cfg(not(nv_rs_modeset_unified))]
use connector::{Connector, Signal, DP, EDP};

const EINVAL: i32 = -(bindings::EINVAL as i32);
const ENOMEM: i32 = -(bindings::ENOMEM as i32);
static mut KMS_LOCK: Opaque<bindings::mutex> = Opaque::uninit();
static mut OPEN_LOCK: Opaque<bindings::mutex> = Opaque::uninit();
static mut OPEN_DEVICES: *mut KmsDevice = ptr::null_mut();

// Serialize unregister with the last callback before DRM can unload.
#[cfg(nv_rs_modeset_unified)]
use core::pin::Pin;
#[cfg(nv_rs_modeset_unified)]
use kernel::sync::Mutex;
#[cfg(nv_rs_modeset_unified)]
kernel::sync::global_lock! {
    unsafe(uninit) static DRM_ZAP: Mutex<Option<fn(u32)>> = None;
}

#[cfg(nv_rs_modeset_unified)]
#[no_mangle]
pub fn nv_rs_kms_register_bar1_zap(callback: Option<fn(u32)>) {
    *DRM_ZAP.lock() = callback;
}

#[no_mangle]
extern "C" fn kms_init_backend() {
    #[cfg(nv_rs_modeset_unified)]
    // SAFETY: module initialization precedes callback registration.
    unsafe { DRM_ZAP.init() };
    unsafe {
        bindings::__mutex_init(
            Opaque::cast_into(&raw const KMS_LOCK),
            c"nv_rs_kms_lock".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
        bindings::__mutex_init(
            Opaque::cast_into(&raw const OPEN_LOCK),
            c"nv_rs_kms_open".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
    };
}

struct Guard(*mut bindings::mutex);

impl Guard {
    #[cfg(nv_rs_modeset_unified)]
    fn try_lock(lock: *mut bindings::mutex) -> Result<Self, i32> {
        // Do not wait behind an allocation or close calling back into RM.
        if unsafe { bindings::mutex_trylock(lock) } == 0 {
            return Err(-(bindings::EBUSY as i32));
        }
        Ok(Self(lock))
    }

    fn lock(lock: *mut bindings::mutex) -> Self {
        unsafe { bindings::mutex_lock(lock) };
        Self(lock)
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        unsafe { bindings::mutex_unlock(self.0) };
    }
}

pub(crate) struct KmsDevice {
    // OPEN_LOCK serializes the GPU registry and its reference counts.
    next: UnsafeCell<*mut KmsDevice>,
    references: UnsafeCell<usize>,
    removing: UnsafeCell<bool>,
    // Serializes the Core producer without holding the global KMS lock
    // across a CRC notification wait. Lock order OPEN -> commit -> KMS.
    commit: Opaque<bindings::mutex>,
    display: Display,
    vblank: *mut Vblank,
    memory: UnsafeCell<Inventory>,
    heads: UnsafeCell<[HeadState; 4]>,
    audio: UnsafeCell<super::audio::Audio>,
}

#[cfg(nv_rs_modeset_unified)]
pub(crate) fn bar1_op(gpu: u32, op: u32, deadline: Option<usize>) -> Result<(), i32> {
    if op == 4 {
        // NVKMS currently owns only static BAR1 mappings.
        return Ok(());
    }
    // Unbounded commit and removal must drain even when a file is busy.
    // A bounded PM callback can instead report contention for retry.
    let acquire = |lock| match deadline {
        None => Ok(Guard::lock(lock)),
        Some(_) => Guard::try_lock(lock),
    };
    // RM can restore the runtime synchronously from kms_display_open,
    // which already owns OPEN_LOCK. Link writers take both locks, so
    // KMS_LOCK alone pins this walk without recursively taking OPEN_LOCK.
    let _kms = acquire(Opaque::cast_into(&raw const KMS_LOCK))?;
    // SAFETY: KMS_LOCK serializes registry links and the memory inventory,
    // including publication of new imported RM objects.
    unsafe {
        let mut entry = OPEN_DEVICES;
        while let Some(dev) = entry.as_ref() {
            if dev.display.gpu_id == gpu {
                let blocked = (*dev.memory.get()).bar1_op(op)?;
                (*dev.vblank).controls.set_bar1_blocked(blocked);
                break;
            }
            entry = *dev.next.get();
        }
    }
    drop(_kms);
    // Preparation can still roll back without disturbing userspace. Never
    // hold KMS_LOCK across a page-table walk or a DRM lifetime operation.
    if matches!(op, 1 | 3 | 6) {
        let callback = DRM_ZAP.lock();
        if let Some(zap) = *callback { zap(gpu); }
    }
    Ok(())
}

#[cfg(nv_rs_modeset_unified)]
unsafe extern "Rust" {
    safe fn nv_rs_modeset_replay_device(gpu: u32, client: u32, identity: (u32, u64)) -> Result<(), u32>;
}

#[cfg(nv_rs_modeset_unified)]
fn with_sleep_device<T>(gpu: u32, run: impl FnOnce(&KmsDevice) -> T) -> Option<T> {
    // The PM path has already drained BAR1, and holds neither an RM nor
    // a worker lock. Serialize with open, final close and all producers.
    let _open = Guard::lock(Opaque::cast_into(&raw const OPEN_LOCK));
    // SAFETY: OPEN_LOCK pins the registry and the commit lock excludes
    // an in-progress pushbuffer write or removal of this device.
    unsafe {
        let mut entry = OPEN_DEVICES;
        while let Some(dev) = entry.as_ref() {
            if dev.display.gpu_id == gpu {
                let _commit = Guard::lock(dev.commit.get());
                return (!*dev.removing.get()).then(|| run(dev));
            }
            entry = *dev.next.get();
        }
    }
    None
}

#[cfg(nv_rs_modeset_unified)]
pub(crate) fn suspend_display(gpu: u32) -> u32 {
    with_sleep_device(gpu, |dev| {
        let display = &dev.display;
        if display.caps.is_gsp_rm == 0 || !display.rm_disp_ready
            || display.h_client == 0 || display.identity == (0, 0) {
            return 0;
        }
        {
            let _guard = Guard::lock(Opaque::cast_into(&raw const KMS_LOCK));
            // SAFETY: the commit and KMS locks exclude head and audio changes.
            let (heads, audio) = unsafe { (&mut *dev.heads.get(), &mut *dev.audio.get()) };
            for (index, state) in heads.iter_mut().enumerate() {
                if state.active || state.detach_pending {
                    if let Err(error) = super::detach_head(display, index, state, audio) {
                        kernel::pr_warn!("suspend: head {} detach failed ({})\n", index, error);
                    }
                }
            }
        }
        if !super::session::suspend_channels(display) {
            kernel::pr_warn!("suspend: incomplete display channel release gpu={:#x}\n", gpu);
        }
        display.h_client
    }).unwrap_or(0)
}

#[cfg(nv_rs_modeset_unified)]
pub(crate) fn resume_display(gpu: u32, client: u32) -> Result<(), i32> {
    use core::sync::atomic::Ordering;
    let io = -(bindings::EIO as i32);
    with_sleep_device(gpu, |dev| {
        let display = &dev.display;
        if display.h_client != client || !display.paused.load(Ordering::Acquire) {
            return Err(-(bindings::ENODEV as i32));
        }
        nv_rs_modeset_replay_device(gpu, client, display.identity).map_err(|status| {
            kernel::pr_err!("display RM replay failed gpu={:#x} client={:#x} status={:#x}\n", gpu, client, status);
            io
        })?;
        super::session::resume_channels(display)?;
        if !dev.with_memory(|list| list.rebind_scanout(display)) {
            // No new work may target a partially bound channel tree.
            let _ = super::session::suspend_channels(display);
            kernel::pr_err!("display context rebind failed gpu={:#x}\n", gpu);
            return Err(io);
        }
        kernel::pr_info!("restored display gpu={:#x} client={:#x} core={}\n", gpu, client, display.hw_channels_ready);
        Ok(())
    }).unwrap_or(Ok(()))
}

impl KmsDevice {
    fn paused(&self) -> bool {
        #[cfg(nv_rs_modeset_unified)]
        { self.display.paused.load(core::sync::atomic::Ordering::Acquire) }
        #[cfg(not(nv_rs_modeset_unified))]
        { false }
    }

    /// Use the same route policy and cached sink snapshot as link training.
    /// Validation must not retrain the link or silently fall back to RGB8.
    pub(crate) fn core_class(&self) -> u32 {
        self.display.caps.core_channel_class
    }

    #[cfg(nv_rs_modeset_unified)]
    pub(crate) fn output_fits(&self, info: &Connector, edid: &[u8], khz: u32, deep: bool) -> bool {
        let _open = Guard::lock(Opaque::cast_into(&raw const OPEN_LOCK));
        // SAFETY: begin_remove owns OPEN_LOCK when setting this flag.
        if unsafe { *self.removing.get() } {
            return false;
        }
        let display = &self.display;
        let Some(hz) = khz.checked_mul(1000) else { return false };
        if (matches!(display.caps.core_channel_class, 1..=0xc97c) && hz > i32::MAX as u32)
            || (deep && display.route.rgb8(info.dpy_id, info.connector_type)) {
            return false;
        }
        if info.connector_type == super::HDMI && display.rm_disp_ready && display.h_client != 0 {
            return super::hdmi_sink::Sink::parse(edid).allows(display.caps.core_channel_class, u64::from(hz), deep);
        }
        if !display.rm_disp_ready || display.h_client == 0
            || !matches!(info.connector_type, DP | EDP)
            || !matches!(info.signal(), crate::modeset_connectors_native::connector::Signal::Dp)
        {
            return true;
        }
        let _kms = Guard::lock(Opaque::cast_into(&raw const KMS_LOCK));
        let sink = display.dp.load(info.dpy_id);
        let (_, _, max_bw) = super::dp_caps(display.h_client, info.sor_index, display.caps.uses_gmc_abi());
        sink.plan(hz, deep, max_bw).is_some_and(|(_, ten)| ten == deep)
    }

    /// One snapshot of the committed heads. The caller holds a reference
    /// but neither this lock nor the hot-unplug lock across a sleep.
    #[cfg(nv_rs_modeset_unified)]
    pub(crate) fn busy_base_channels(&self, selected: [u32; 4]) -> [u32; 4] {
        let _open = Guard::lock(Opaque::cast_into(&raw const OPEN_LOCK));
        let display = &self.display;
        // SAFETY: begin_remove sets this flag under OPEN_LOCK and no new
        // MMIO may begin after it has done so.
        if unsafe { *self.removing.get() } || self.paused() || display.bar.is_null() || !display.hw_channels_ready {
            return [0; 4];
        }
        let _kms = Guard::lock(Opaque::cast_into(&raw const KMS_LOCK));
        // SAFETY: KMS_LOCK serializes committed state changes for all heads.
        let heads = unsafe { &*self.heads.get() };
        let mut busy = [0; 4];
        for index in 0..heads.len().min(display.num_heads as usize) {
            if selected[index] & 1 == 0 || !heads[index].active || !display.win_ready[index] {
                continue;
            }
            // Stock uses RM GET_CHANNEL_INFO. The standalone window's
            // PUT/GET pair reports queued work (stock divergence SD-1191).
            let control = display.window_control(index);
            // SAFETY: The committed window is mapped and pinned by the
            // device reference and the hot-unplug guard.
            let put = unsafe { bindings::readl(control) };
            busy[index] = u32::from(put == u32::MAX || put != super::pushbuffer::read_get(control));
        }
        busy
    }

    pub(crate) fn frame_crc(&self, head: u32) -> Result<FrameCrc, i32> {
        if head >= self.display.num_heads || head >= 4 {
            return Err(EINVAL);
        }
        let _commit = Guard::lock(self.commit.get());
        // SAFETY: begin_remove writes the flag under this same guard.
        if unsafe { *self.removing.get() } || self.paused() || self.display.bar.is_null() || !self.display.hw_channels_ready {
            return Err(-(bindings::ENODEV as i32));
        }
        let state = {
            let _kms = Guard::lock(Opaque::cast_into(&raw const KMS_LOCK));
            // SAFETY: The index is bounded and KMS_LOCK protects this snapshot.
            unsafe { (*self.heads.get())[head as usize] }
        };
        if !state.active || state.detach_pending {
            return Err(-(bindings::ENODEV as i32));
        }
        super::completion::capture(&self.display, head, state.sor.unwrap_or(0), state.dp_link)
    }

    fn with_memory<T>(&self, work: impl FnOnce(&mut Inventory) -> T) -> T {
        let _guard = Guard::lock(Opaque::cast_into(&raw const KMS_LOCK));
        // The backend lock covers the list and all token/reference updates.
        work(unsafe { &mut *self.memory.get() })
    }
}

#[cfg(not(nv_rs_modeset_unified))]
#[repr(C)]
struct Vblank {
    _private: [u8; 0],
}
#[cfg(not(nv_rs_modeset_unified))]
#[repr(C)]
struct DrmCallbacks {
    _private: [u8; 0],
}
#[cfg(not(nv_rs_modeset_unified))]
#[repr(C)]
struct Semaphore {
    _private: [u8; 0],
}
type SemWaiter = c_void;
type SemCallback = Option<unsafe extern "C" fn(*mut c_void, i32)>;

unsafe extern "C" {
    fn kms_enumerate_gpus(output: *mut u32, capacity: u32) -> u32;
    fn kms_set_drm_callbacks(callbacks: *const DrmCallbacks) -> i32;
    fn kms_vblank_alloc(gpu: u32) -> *mut Vblank;
    fn kms_vblank_register_irqs(vblank: *mut Vblank, gpu: u32, count: u32);
    fn kms_vblank_destroy(vblank: *mut Vblank);
    fn kms_vblank_enable_native(vblank: *mut Vblank, index: u32) -> i32;
    fn kms_vblank_disable_native(vblank: *mut Vblank, index: u32);
    fn kms_vblank_arm_event(
        raw: *mut Vblank,
        head: u32,
        hardware: bool,
        owner: *const c_void,
        event: *mut c_void,
    ) -> i32;
    fn kms_vblank_cancel_owner(raw: *mut Vblank, owner: *const c_void);
    fn nv_rs_modeset_virtual_display() -> bool;
    fn kms_vblank_record_flip(
        vblank: *mut Vblank,
        index: u32,
        display: u32,
        enable: bool,
        clock: u32,
        htotal: u32,
        vtotal: u32,
        flags: u32,
    );
    #[cfg(not(nv_rs_modeset_unified))]
    fn kms_query_connectors_native(
        client: u32,
        gpu: u32,
        heads: u32,
        sors: u32,
        ready: bool,
        channels: bool,
        physical: *mut bool,
        output: *mut Connector,
        capacity: u32,
        count: *mut u32,
    ) -> i32;
    #[cfg(not(nv_rs_modeset_unified))]
    fn kms_get_edid_native(
        client: u32,
        physical: bool,
        virtual_count: u32,
        id: u32,
        output: *mut u8,
        capacity: u32,
        output_size: *mut u32,
    ) -> i32;
    fn kms_semsurf_create(device: *mut c_void, size: u64) -> *mut Semaphore;
    fn kms_semsurf_import_client(
        client: u32,
        source_client: u32,
        source: u32,
        size: u64,
    ) -> *mut Semaphore;
    fn kms_semsurf_destroy(device: *mut c_void, sem: *mut Semaphore);
    fn kms_semsurf_read(sem: *mut Semaphore, index: u64, value: *mut u64) -> i32;
    fn kms_semsurf_signal(sem: *mut Semaphore, index: u64, value: u64) -> i32;
    fn kms_semsurf_register_waiter(
        sem: *mut Semaphore,
        index: u64,
        threshold: u64,
        cb: SemCallback,
        ctx: *mut c_void,
        out: *mut *mut SemWaiter,
    ) -> i32;
    fn kms_semsurf_cancel_waiter(sem: *mut Semaphore, waiter: *mut SemWaiter) -> bool;
}

unsafe extern "C" fn open_device(gpu: u32, output: *mut *mut KmsDevice) -> i32 {
    if output.is_null() {
        return EINVAL;
    }
    let _open = Guard::lock(Opaque::cast_into(&raw const OPEN_LOCK));
    unsafe {
        let mut entry = OPEN_DEVICES;
        while let Some(dev) = entry.as_ref() {
            if dev.display.gpu_id == gpu {
                if *dev.removing.get() {
                    return -(bindings::ENODEV as i32);
                }
                let refs = dev.references.get();
                let Some(next) = (*refs).checked_add(1) else {
                    return ENOMEM;
                };
                refs.write(next);
                output.write(entry);
                return 0;
            }
            entry = *dev.next.get();
        }
    }
    let Ok(mut owner) = KBox::<KmsDevice>::new_uninit(GFP_KERNEL) else {
        return ENOMEM;
    };
    let vblank = unsafe { kms_vblank_alloc(gpu) };
    if vblank.is_null() {
        return ENOMEM;
    }
    unsafe {
        let raw = owner.as_mut_ptr();
        (&raw mut (*raw).next).write(UnsafeCell::new(OPEN_DEVICES));
        (&raw mut (*raw).removing).write(UnsafeCell::new(false));
        bindings::__mutex_init((*raw).commit.get(), c"nv_rs_commit".as_ptr().cast(), static_lock_class!().as_ptr());
        (&raw mut (*raw).references).write(UnsafeCell::new(1));
        // Display has zero-valid fields, including the initial atomic flag.
        (&raw mut (*raw).display).write_bytes(0, 1);
        (&raw mut (*raw).vblank).write(vblank);
        (&raw mut (*raw).memory).write(UnsafeCell::new(Inventory::new()));
        (&raw mut (*raw).heads).write(UnsafeCell::new([HeadState::default(); 4]));
        (&raw mut (*raw).audio).write(UnsafeCell::new(super::audio::Audio::default()));
        if kms_display_open(&mut (*raw).display, gpu).is_err() {
            // OPEN_LOCK still excludes a new session. No callbacks or list
            // entries exist yet, so release just the resources acquired above.
            kms_vblank_destroy(vblank);
            kms_display_close(&mut (*raw).display);
            bindings::mutex_destroy((*raw).commit.get());
            return -(bindings::EIO as i32);
        }
        if (*raw).display.rm_open {
            // The display has its final address. Close joins all hotplug work
            // before it borrows the display exclusively or releases its memory.
            #[cfg(nv_rs_modeset_unified)]
            (*vblank).bind_display(&(*raw).display);
            kms_vblank_register_irqs(vblank, gpu, (*raw).display.num_heads);
        }
        // Publish to both OPEN_LOCK readers and BAR1 callbacks.
        let _kms = Guard::lock(Opaque::cast_into(&raw const KMS_LOCK));
        OPEN_DEVICES = KBox::into_raw(owner.assume_init());
        output.write(OPEN_DEVICES);
    }
    0
}

unsafe extern "C" fn close_device(raw: *mut KmsDevice) {
    if raw.is_null() {
        return;
    }
    let _open = Guard::lock(Opaque::cast_into(&raw const OPEN_LOCK));
    unsafe {
        let refs = (*raw).references.get();
        *refs -= 1;
        if *refs != 0 {
            return;
        }
        // Only the last reference removes an entry from OPEN_DEVICES.
        // Exclude BAR1 callbacks before destroying the vblank registry.
        let _kms = Guard::lock(Opaque::cast_into(&raw const KMS_LOCK));
        let mut link = &raw mut OPEN_DEVICES;
        while *link != raw {
            link = (**link).next.get();
        }
        *link = *(*raw).next.get();
    }
    // Stop references from callbacks and workers before releasing device state.
    unsafe { kms_vblank_destroy((*raw).vblank) };
    let mut device = unsafe { KBox::from_raw(raw) };
    let device = &mut *device;
    for head in 0..4 {
        device.audio.get_mut().disable(&device.display, head, 0);
    }
    // GPU removal fences off new MMIO, including retries from last close.
    if !*device.removing.get_mut() {
        if let Err(error) = super::retry_pending_detaches(
            &device.display,
            device.heads.get_mut(),
            device.audio.get_mut(),
            None,
        ) {
            kernel::pr_warn!("nvidia_rs_modeset: head detach still pending on close ({})\n", error);
        }
    }
    device.with_memory(|list| list.close(&device.display));
    kms_display_close(&mut device.display);
    // SAFETY: The registry and all callback references are gone.
    unsafe { bindings::mutex_destroy(device.commit.get()) };
}

unsafe extern "Rust" {
    safe fn nv_rs_modeset_query_bound_gpu_caps(gpu: u32, output: &mut GpuCaps) -> i32;
}

fn query_bound_gpu(gpu: u32, output: &mut GpuCaps) -> i32 {
    const ENODEV: i32 = -(bindings::ENODEV as i32);
    {
        let _open = Guard::lock(Opaque::cast_into(&raw const OPEN_LOCK));
        // SAFETY: OPEN_LOCK pins all listed devices and serializes begin_remove.
        unsafe {
            let mut entry = OPEN_DEVICES;
            while let Some(dev) = entry.as_ref() {
                if dev.display.gpu_id == gpu && *dev.removing.get() {
                    return ENODEV;
                }
                entry = *dev.next.get();
            }
        }
    }
    // Removal may have started before the modeset callback was installed.
    // Drop OPEN_LOCK before taking the core registry lock.
    if nv_rs_modeset_query_bound_gpu_caps(gpu, output) != 0 || output.os_device_ptr.is_null() {
        return ENODEV;
    }
    0
}

unsafe extern "C" fn get_gpu_caps(raw: *mut KmsDevice, output: *mut GpuCaps) -> i32 {
    let Some(device) = (unsafe { raw.as_ref() }) else {
        return EINVAL;
    };
    if output.is_null() {
        return EINVAL;
    }
    let mut caps = device.display.caps;
    caps.max_heads = device.display.num_heads as u8;
    unsafe { output.write(caps) };
    0
}

unsafe extern "C" fn query_connectors(
    raw: *mut KmsDevice,
    output: *mut Connector,
    capacity: u32,
    count: *mut u32,
) -> i32 {
    let Some(device) = (unsafe { raw.as_ref() }) else {
        return EINVAL;
    };
    let display = &device.display;
    let mut physical = false;
    let generation = display.dp.begin();
    let rc = unsafe {
        kms_query_connectors_native(
            display.h_client,
            display.gpu_id,
            display.num_heads,
            u32::from(display.caps.max_sors),
            display.rm_disp_ready,
            display.hw_channels_ready,
            &mut physical,
            output,
            capacity,
            count,
        )
    };
    if rc == 0 {
        unsafe { super::session::kms_display_set_physical(display, physical) };
        let route = display.route;
        if physical && !output.is_null() && !count.is_null() {
            let len = unsafe { *count }.min(capacity) as usize;
            let connectors = unsafe { core::slice::from_raw_parts_mut(output, len) };
            let dp_mask = connectors.iter().filter(|c| matches!(c.connector_type, DP | EDP))
                .fold(0, |mask, c| mask | c.dpy_id);
            display.dp_mask.store(dp_mask, core::sync::atomic::Ordering::Release);
            for c in connectors.iter() {
                let sink = if c.connected != 0 && matches!(c.connector_type, DP | EDP) {
                    display.with_aux(c.dpy_id, || super::pushbuffer::probe_sink(display.h_client, c.dpy_id))
                } else {
                    None
                };
                display.dp.publish(c.dpy_id, generation, sink);
            }
            if !route.multi {
                return rc;
            }
            if let Some(boot) = connectors
                .iter_mut()
                .find(|c| c.dpy_id == route.id && c.connector_type == DP)
            {
                boot.boot_head_mask = 1 << route.head;
                let connected = boot.connected != 0;
                display
                    .boot_connected
                    .store(connected, core::sync::atomic::Ordering::Release);
                for c in connectors {
                    c.possible_heads = route.possible(
                        c.dpy_id,
                        if connected { route.id } else { 0 },
                        c.possible_heads,
                    );
                }
            }
        }
    }
    rc
}

const DISPLAY_CONNECTORS: usize = 16;

pub(crate) struct StandaloneDisplay {
    device: *mut KmsDevice,
    // The NVKMS file mutex serializes snapshot updates and connector queries.
    connectors: [Connector; DISPLAY_CONNECTORS],
    count: usize,
    valid: bool,
}

// OPEN_LOCK serializes removal with the last close and the first open.
pub(crate) fn begin_remove(gpu: u32) {
    let _open = Guard::lock(Opaque::cast_into(&raw const OPEN_LOCK));
    unsafe {
        let mut entry = OPEN_DEVICES;
        while let Some(dev) = entry.as_ref() {
            if dev.display.gpu_id == gpu {
                let _commit = Guard::lock(dev.commit.get());
                *dev.removing.get() = true;
                #[cfg(nv_rs_modeset_unified)]
                // SAFETY: OPEN_LOCK pins the Vblank owner. Drain CPU writes to
                // static BAR1 before detaching the device's standalone files.
                (*dev.vblank).controls.begin_remove();
            }
            entry = *dev.next.get();
        }
    }
}

impl StandaloneDisplay {
    pub(crate) fn connector_by_mask(&self, mask: u32) -> Option<(u32, Connector)> {
        let connectors = self.connectors.get(..self.count)?;
        let index = connectors.iter().position(|info| info.dpy_id & mask != 0)?;
        Some((index as u32 + 1, connectors[index]))
    }

    /// Return the first intersecting display in connector order, including
    /// its type ordinal. A multi-bit request need not be a real display ID.
    pub(crate) fn dpy_by_mask(&self, mask: u32) -> Option<(Connector, u32)> {
        let (handle, info) = self.connector_by_mask(mask)?;
        Some((info, info.ordinal(&self.connectors[..handle as usize - 1], false)))
    }

    pub(crate) fn gpu_id(&self) -> u32 {
        // The standalone display owns a reference until its slot is detached.
        unsafe { (*self.device).display.gpu_id }
    }

    #[cfg(nv_rs_modeset_unified)]
    pub(crate) fn semaphore_device(&self) -> (&Vblank, &Display) {
        // SAFETY: Each live slot owns a device and pins its vblank state.
        let device = unsafe { &*self.device };
        // SAFETY: vblank destruction follows the last device put.
        (unsafe { &*device.vblank }, &device.display)
    }

    /// Validation-only FLIP requests require a live display and its Core channel.
    pub(crate) fn flip_ready(&self) -> bool {
        // SAFETY: The live standalone slot holds a KMS device reference.
        let device = unsafe { &*self.device };
        let _open = Guard::lock(Opaque::cast_into(&raw const OPEN_LOCK));
        // SAFETY: begin_remove sets this flag while holding OPEN_LOCK.
        if unsafe { *device.removing.get() } {
            return false;
        }
        let _kms = Guard::lock(Opaque::cast_into(&raw const KMS_LOCK));
        let display = &device.display;
        display.hw_channels_ready && !display.bar.is_null() && !display.core_pb.cpu.is_null()
    }

    pub(crate) fn set_monitor_power(&self, dpy: u32, on: bool) -> Result<(), i32> {
        // The file owns this display throughout the attribute transaction.
        let device = unsafe { self.device.as_ref() }.ok_or(-(bindings::ENODEV as i32))?;
        let _open = Guard::lock(Opaque::cast_into(&raw const OPEN_LOCK));
        // SAFETY: begin_remove sets this flag under OPEN_LOCK.
        if unsafe { *device.removing.get() } || device.paused() || !device.display.dma_admitted() {
            return Err(-(bindings::ENODEV as i32));
        }
        let _commit = Guard::lock(device.commit.get());
        let _guard = Guard::lock(Opaque::cast_into(&raw const KMS_LOCK));
        let (_, info) = self.connector_by_mask(dpy).ok_or(EINVAL)?;
        if matches!(info.connector_type, DP | EDP) && info.signal() == Signal::Dp {
            // SAFETY: commit and KMS guards keep the head state immutable throughout wake.
            let heads = unsafe { &*device.heads.get() };
            return super::dp_power::set(&device.display, dpy, info.connector_type == EDP,
                info.connected != 0, info.sor_index, on, heads);
        }
        super::pushbuffer::kms_set_monitor_power_native(device.display.h_client, dpy, on)
    }

    // Callers hold owner then file. OPEN_LOCK pins the removal decision
    // while KMS_LOCK serializes the route lookup and hardware submission.
    pub(crate) fn control_head(
        &self,
        head: u32,
        op: HeadControl,
        authorize: impl FnOnce(u32) -> Result<(), i32>,
    ) -> Result<u8, i32> {
        // SAFETY: The file retains its device reference throughout the operation.
        let device = unsafe { self.device.as_ref() }.ok_or(-(bindings::ENODEV as i32))?;
        if head >= device.display.num_heads || head >= 4 {
            return Err(EINVAL);
        }
        let _open = Guard::lock(Opaque::cast_into(&raw const OPEN_LOCK));
        // SAFETY: begin_remove writes the flag only under OPEN_LOCK.
        if unsafe { *device.removing.get() } {
            return Err(-(bindings::ENODEV as i32));
        }
        let _commit = Guard::lock(device.commit.get());
        let _kms = Guard::lock(Opaque::cast_into(&raw const KMS_LOCK));
        // SAFETY: KMS_LOCK serializes updates to the bounded head slot.
        let state = unsafe { &mut (*device.heads.get())[head as usize] };
        authorize(state.display)?;
        submit_control(&device.display, head, state, op)
    }

    // Keep the temporary connector snapshot out of the caller's stack frame.
    #[inline(never)]
    fn refresh_connectors(&mut self) -> i32 {
        let mut connectors = [Connector::default(); DISPLAY_CONNECTORS];
        let mut count = 0;
        let status = unsafe {
            query_connectors(
                self.device,
                connectors.as_mut_ptr(),
                DISPLAY_CONNECTORS as u32,
                &mut count,
            )
        };
        // Keep the last successful snapshot across a transient discovery failure.
        if status == 0 {
            self.connectors = connectors;
            self.count = (count as usize).min(DISPLAY_CONNECTORS);
            self.valid = true;
        }
        if self.valid {
            0
        } else {
            status
        }
    }
}

fn live_candidate(instance: u32) -> Option<Candidate> {
    let _open = Guard::lock(Opaque::cast_into(&raw const OPEN_LOCK));
    // SAFETY: OPEN_LOCK protects membership and pins every inspected session.
    unsafe {
        let mut entry = OPEN_DEVICES;
        while let Some(device) = entry.as_ref() {
            let display = &device.display;
            if display.gpu_id != 0 && !*device.removing.get() && *device.references.get() > 0
                && display.rm_open && display.h_client != 0
                && display.instance_key.checked_sub(1) == Some(instance)
            {
                return Some(Candidate { gpu: display.gpu_id, allow_offline: false });
            }
            entry = *device.next.get();
        }
    }
    None
}

// Caller holds FILES_LOCK, serializing publication with hot removal.
pub(crate) fn standalone_open(instance: u32) -> Result<(*mut StandaloneDisplay, u32, u32), i32> {
    let candidate = if let Some(live) = live_candidate(instance) {
        live
    } else {
        let mut gpus = [0u32; 32];
        // SAFETY: Enumeration can fill at most the supplied 32 slots.
        let count = unsafe { kms_enumerate_gpus(gpus.as_mut_ptr(), gpus.len() as u32) };
        if count == 0 {
            // SAFETY: This module parameter is immutable after load.
            if !unsafe { nv_rs_modeset_virtual_display() } {
                return Ok((ptr::null_mut(), 0, 0));
            }
            Candidate { gpu: 0, allow_offline: true }
        } else {
            instance::discover(&gpus[..count as usize], instance)?
        }
    };
    let gpu = candidate.gpu;
    let mut raw = ptr::null_mut();
    // SAFETY: The output slot remains valid and success pins a KMS device.
    let rc = unsafe { open_device(gpu, &mut raw) };
    if rc != 0 || raw.is_null() {
        if gpu == 0 {
            return Ok((ptr::null_mut(), 0, 0));
        }
        return Err(if rc != 0 { rc } else { -(bindings::ENODEV as i32) });
    }
    // SAFETY: The newly acquired reference remains live until close_device.
    let device = unsafe { &*raw };
    let pinned = &device.display;
    if !candidate.verified(instance, pinned.rm_open, pinned.h_client, pinned.instance_key.checked_sub(1)) {
        // SAFETY: The device reference was never published.
        unsafe { close_device(raw) };
        return Err(-(bindings::ENODEV as i32));
    }
    let mut display = StandaloneDisplay {
        device: raw,
        connectors: [Connector::default(); DISPLAY_CONNECTORS],
        count: 0,
        valid: false,
    };
    display.refresh_connectors();
    let heads = if display.count == 0 && pinned.caps.display_present == 0 { 0 } else { pinned.num_heads };
    let Ok(owner) = KBox::new(display, GFP_KERNEL) else {
        // SAFETY: The device reference was never published.
        unsafe { close_device(raw) };
        return Err(ENOMEM);
    };
    Ok((KBox::into_raw(owner), heads, gpu))
}

#[no_mangle]
unsafe extern "C" fn kms_standalone_close(raw: *mut StandaloneDisplay) {
    if raw.is_null() {
        return;
    }
    let display = unsafe { KBox::from_raw(raw) };
    let device = display.device;
    unsafe {
        kms_vblank_cancel_owner((*device).vblank, raw.cast());
        close_device(device);
    }
}

#[no_mangle]
unsafe extern "C" fn kms_standalone_query_display(
    raw: *mut StandaloneDisplay,
    reply: *mut u32,
) -> i32 {
    let display = unsafe { &mut *raw };
    let status = display.refresh_connectors();
    if status != 0 {
        return status;
    }
    let mut valid = 0;
    let boot = unsafe { (*display.device).display.boot_display_mask };
    for (i, connector) in display.connectors[..display.count].iter().enumerate() {
        valid |= connector.dpy_id;
        unsafe { reply.add(5 + i).write(i as u32 + 1) };
    }
    // NVKMS QUERY_DISP reply starts with validDpys, bootDpys and numConnectors at word 4.
    unsafe {
        reply.write(valid);
        reply.add(1).write(boot);
        reply.add(4).write(display.count as u32);
    }
    0
}

#[no_mangle]
unsafe extern "C" fn kms_standalone_connector(
    raw: *const StandaloneDisplay,
    selector: u32,
    by_dpy: bool,
    output: *mut Connector,
) -> u32 {
    let display = unsafe { &*raw };
    let connectors = &display.connectors[..display.count];
    let index = if by_dpy {
        connectors
            .iter()
            .position(|connector| connector.dpy_id == selector)
    } else {
        selector.checked_sub(1).map(|value| value as usize)
    };
    let Some((index, connector)) = index.and_then(|i| connectors.get(i).map(|c| (i, c))) else {
        return 0;
    };
    unsafe { output.write(*connector) };
    index as u32 + 1
}

#[no_mangle]
unsafe extern "C" fn kms_standalone_connector_index(
    raw: *const StandaloneDisplay,
    index: u32,
    legacy: bool,
) -> u32 {
    let display = unsafe { &*raw };
    let connectors = &display.connectors[..display.count];
    let Some(target) = connectors.get(index as usize) else {
        return 0;
    };
    target.ordinal(&connectors[..index as usize], legacy)
}

#[no_mangle]
unsafe extern "C" fn kms_standalone_retain_device(raw: *const StandaloneDisplay) -> *mut KmsDevice {
    let device = unsafe { (*raw).device };
    let mut retained = ptr::null_mut();
    // The standalone owner already pins this GPU in OPEN_DEVICES.
    unsafe { open_device((*device).display.gpu_id, &mut retained) };
    retained
}

#[no_mangle]
unsafe extern "C" fn kms_standalone_put_device(raw: *mut KmsDevice) {
    unsafe { close_device(raw) };
}

#[no_mangle]
unsafe extern "C" fn kms_standalone_get_edid(
    raw: *mut KmsDevice,
    id: u32,
    buffer: *mut u8,
    capacity: u32,
    length: *mut u32,
) -> i32 {
    unsafe { get_edid(raw, id, buffer, capacity, length) }
}

#[no_mangle]
unsafe extern "C" fn kms_standalone_arm_vblank(
    raw: *mut StandaloneDisplay,
    head: u32,
    event: *mut c_void,
) -> i32 {
    let device = unsafe { &*(*raw).device };
    unsafe {
        kms_vblank_arm_event(
            device.vblank,
            head,
            device.display.has_physical_connectors(),
            raw.cast(),
            event,
        )
    }
}

unsafe extern "C" fn get_edid(
    raw: *mut KmsDevice,
    id: u32,
    buffer: *mut u8,
    capacity: u32,
    length: *mut u32,
) -> i32 {
    let Some(device) = (unsafe { raw.as_ref() }) else {
        return EINVAL;
    };
    let display = &device.display;
    display.with_aux(id, || unsafe {
        kms_get_edid_native(
            display.h_client,
            display.rm_disp_ready && display.has_physical_connectors(),
            if display.gpu_id == 0 { display.num_heads } else { 1 },
            id,
            buffer,
            capacity,
            length,
        )
    })
}

unsafe extern "C" fn alloc_memory(
    raw: *mut KmsDevice,
    size: u64,
    tiled: u8,
    compressible: u8,
    flags: u32,
) -> *mut Memory {
    let Some(device) = (unsafe { raw.as_ref() }) else {
        return ptr::null_mut();
    };
    if device.paused() || !device.display.dma_admitted() { return ptr::null_mut(); }
    memory::allocate(&device.display, size, tiled, compressible, flags, |entry| {
        device.with_memory(|list| list.insert(entry))
    })
}

unsafe extern "C" fn import_memory(raw: *mut KmsDevice, handle: u64, _: u64) -> *mut Memory {
    let Some(device) = (unsafe { raw.as_ref() }) else {
        return ptr::null_mut();
    };
    if device.paused() || !device.display.dma_admitted() { return ptr::null_mut(); }
    device.with_memory(|list| list.import(handle))
}

unsafe extern "C" fn import_memory_fd(
    raw: *mut KmsDevice,
    fd: u32,
    size: u64,
    vidmem: u8,
) -> *mut Memory {
    let Some(device) = (unsafe { raw.as_ref() }) else {
        return ptr::null_mut();
    };
    if device.paused() || !device.display.dma_admitted() { return ptr::null_mut(); }
    memory::import_fd(&device.display, fd, size, vidmem, |entry| {
        device.with_memory(|list| list.insert(entry))
    })
}

unsafe extern "C" fn export_memory(
    raw: *mut KmsDevice,
    memory: *mut Memory,
    output: *mut u64,
) -> i32 {
    let Some(device) = (unsafe { raw.as_ref() }) else {
        return EINVAL;
    };
    if memory.is_null() || output.is_null() {
        return EINVAL;
    }
    match device.with_memory(|list| list.export(memory)) {
        Ok(token) => {
            unsafe { output.write(token) };
            0
        }
        Err(status) => status,
    }
}

unsafe extern "C" fn export_memory_fd(raw: *mut KmsDevice, memory: *mut Memory, fd: u32) -> i32 {
    let (Some(device), Some(memory)) = (unsafe { raw.as_ref() }, unsafe { memory.as_ref() }) else {
        return EINVAL;
    };
    if device.paused() || !device.display.dma_admitted() { return -(bindings::ENODEV as i32); }
    memory::export_fd(&device.display, memory, fd)
}

unsafe extern "C" fn export_dmabuf_sgt_fd(
    raw: *mut KmsDevice,
    table: *const bindings::sg_table,
    size: u64,
    fd: u32,
    callback: Option<unsafe extern "C" fn(*mut c_void)>,
    private: *mut c_void,
    owner: *mut bindings::module,
) -> i32 {
    let release = memory::ExternalRelease {
        callback,
        private,
        owner,
    };
    let Some(device) = (unsafe { raw.as_ref() }) else {
        return EINVAL;
    };
    if device.paused() || !device.display.dma_admitted() { return -(bindings::ENODEV as i32); }
    memory::export_external_sgt(&device.display, table, size, fd, release)
}

// Detached entries remain owned by their GEMs. The modeset module stays
// pinned by DRM, and KMS_LOCK also protects this list after device close.
static mut DETACHED: Inventory = Inventory::new();

unsafe extern "C" fn disown_memory(raw: *mut KmsDevice, memory: *mut Memory) {
    let Some(device) = (unsafe { raw.as_ref() }) else { return };
    let _lock = Guard::lock(Opaque::cast_into(&raw const KMS_LOCK));
    unsafe {
        if let Some(entry) = (*device.memory.get()).detach_pages(memory) {
            entry.release_gpu(&device.display);
            (*(&raw mut DETACHED)).insert(entry);
        }
    }
}

unsafe extern "C" fn free_memory(raw: *mut KmsDevice, memory: *mut Memory) {
    let Some(device) = (unsafe { raw.as_ref() }) else {
        let entry = {
            let _lock = Guard::lock(Opaque::cast_into(&raw const KMS_LOCK));
            unsafe { (*(&raw mut DETACHED)).take_reference(memory) }
        };
        if let Some(entry) = entry {
            entry.unmap();
        }
        return;
    };
    if !memory.is_null() {
        if let Some(entry) = device.with_memory(|list| list.take_reference(memory)) {
            entry.destroy(&device.display);
        }
    }
}

unsafe extern "C" fn commit_head(raw: *mut KmsDevice, commit: *const Commit) -> i32 {
    let (Some(device), Some(config)) = (unsafe { raw.as_ref() }, unsafe { commit.as_ref() }) else {
        return EINVAL;
    };
    if config.head >= device.display.num_heads || config.head >= 4 {
        return EINVAL;
    }
    let _commit = Guard::lock(device.commit.get());
    // SAFETY: GPU removal takes the same commit lock before setting the flag.
    if unsafe { *device.removing.get() } || device.paused() {
        return -(bindings::ENODEV as i32);
    }
    let _guard = Guard::lock(Opaque::cast_into(&raw const KMS_LOCK));
    let heads = unsafe { &mut *device.heads.get() };
    let audio = unsafe { &mut *device.audio.get() };
    let wait = match kms_hw_commit_head_native(&device.display, config, heads, audio) {
        Ok(wait) => wait,
        Err(status) => return status,
    };
    drop(_commit);
    // Other heads can commit while this window latches its update.
    if let Some(window) = wait {
        drop(_guard);
        if !window.complete() {
            crate::trace::failure(crate::trace::Failure::WindowIdle, -i64::from(bindings::ETIMEDOUT), 0);
            return -(bindings::ETIMEDOUT as i32);
        }
        if window.armed.is_some() {
            let _guard = Guard::lock(Opaque::cast_into(&raw const KMS_LOCK));
            // SAFETY: The head was validated above and KMS_LOCK is held again.
            let head = unsafe { &mut (*device.heads.get())[config.head as usize] };
            window.confirm(&mut head.pending_off);
        }
    }
    unsafe {
        kms_vblank_record_flip(
            device.vblank,
            config.head,
            config.display,
            config.enable != 0,
            config.mode.pixel_clock_khz,
            config.mode.htotal,
            config.mode.vtotal,
            config.mode.flags,
        );
    }
    0
}

fn vblank_head(raw: *mut KmsDevice, head: u32) -> Option<*mut Vblank> {
    let device = unsafe { raw.as_ref() }?;
    (head < device.display.num_heads).then_some(device.vblank)
}

unsafe extern "C" fn enable_vblank(raw: *mut KmsDevice, head: u32) -> i32 {
    vblank_head(raw, head).map_or(EINVAL, |state| unsafe {
        kms_vblank_enable_native(state, head)
    })
}

unsafe extern "C" fn disable_vblank(raw: *mut KmsDevice, head: u32) {
    if let Some(state) = vblank_head(raw, head) {
        unsafe { kms_vblank_disable_native(state, head) };
    }
}

unsafe extern "C" fn crc(
    raw: *mut KmsDevice,
    head: u32,
    compositor: *mut u32,
    raster: *mut u32,
    output: *mut u32,
) -> i32 {
    let Some(device) = (unsafe { raw.as_ref() }) else {
        return EINVAL;
    };
    let frame = device.frame_crc(head);
    let (code, values) = match frame {
        Ok(frame) => (0, [frame.compositor, frame.raster, frame.output]),
        Err(error) => (error, [0; 3]),
    };
    for (dst, value) in [compositor, raster, output].into_iter().zip(values) {
        if !dst.is_null() {
            unsafe { dst.write(value) };
        }
    }
    code
}

unsafe extern "C" fn semsurf_create(raw: *mut KmsDevice, size: u64) -> *mut Semaphore {
    unsafe { kms_semsurf_create(raw.cast(), size) }
}

unsafe extern "C" fn semsurf_destroy(raw: *mut KmsDevice, semaphore: *mut Semaphore) {
    unsafe { kms_semsurf_destroy(raw.cast(), semaphore) };
}

unsafe extern "C" fn semsurf_import(
    raw: *mut KmsDevice,
    source_client: u32,
    source: u32,
    size: u64,
) -> *mut Semaphore {
    let client = unsafe { raw.as_ref() }.map_or(0, |device| device.display.h_client);
    unsafe { kms_semsurf_import_client(client, source_client, source, size) }
}

unsafe extern "C" {
    fn kms_release_drm_permissions(issuer: u64);
}

unsafe extern "C" fn grant_permissions(
    raw: *mut KmsDevice,
    issuer: u64,
    fd: i32,
    display: u32,
    kind: u32,
) -> i32 {
    let Some(device) = (unsafe { raw.as_ref() }) else {
        return EINVAL;
    };
    let Some(instance) = device.display.instance_key.checked_sub(1) else {
        return -(bindings::ENODEV as i32);
    };
    crate::nvkms_device_native::permissions::kms_grant_drm_permissions(
        issuer, instance, device.display.gpu_id, fd, display, kind,
    )
}

unsafe extern "C" fn revoke_permissions(
    raw: *mut KmsDevice,
    issuer: u64,
    display: u32,
    kind: u32,
) -> i32 {
    let Some(device) = (unsafe { raw.as_ref() }) else {
        return EINVAL;
    };
    let Some(instance) = device.display.instance_key.checked_sub(1) else {
        return -(bindings::ENODEV as i32);
    };
    crate::nvkms_device_native::permissions::kms_revoke_drm_permissions(issuer, instance, display, kind)
}

#[repr(C)]
struct Ops {
    enumerate_gpus: unsafe extern "C" fn(*mut u32, u32) -> u32,
    set_drm_callbacks: unsafe extern "C" fn(*const DrmCallbacks) -> i32,
    open_device: unsafe extern "C" fn(u32, *mut *mut KmsDevice) -> i32,
    close_device: unsafe extern "C" fn(*mut KmsDevice),
    get_gpu_caps: unsafe extern "C" fn(*mut KmsDevice, *mut GpuCaps) -> i32,
    query_connectors: unsafe extern "C" fn(*mut KmsDevice, *mut Connector, u32, *mut u32) -> i32,
    get_edid: unsafe extern "C" fn(*mut KmsDevice, u32, *mut u8, u32, *mut u32) -> i32,
    alloc_memory: unsafe extern "C" fn(*mut KmsDevice, u64, u8, u8, u32) -> *mut Memory,
    import_memory: unsafe extern "C" fn(*mut KmsDevice, u64, u64) -> *mut Memory,
    import_memory_fd: unsafe extern "C" fn(*mut KmsDevice, u32, u64, u8) -> *mut Memory,
    export_memory: unsafe extern "C" fn(*mut KmsDevice, *mut Memory, *mut u64) -> i32,
    export_memory_fd: unsafe extern "C" fn(*mut KmsDevice, *mut Memory, u32) -> i32,
    export_dmabuf_sgt_fd: unsafe extern "C" fn(
        *mut KmsDevice,
        *const bindings::sg_table,
        u64,
        u32,
        Option<unsafe extern "C" fn(*mut c_void)>,
        *mut c_void,
        *mut bindings::module,
    ) -> i32,
    free_memory: unsafe extern "C" fn(*mut KmsDevice, *mut Memory),
    disown_memory: unsafe extern "C" fn(*mut KmsDevice, *mut Memory),
    commit_head: unsafe extern "C" fn(*mut KmsDevice, *const Commit) -> i32,
    enable_vblank: unsafe extern "C" fn(*mut KmsDevice, u32) -> i32,
    disable_vblank: unsafe extern "C" fn(*mut KmsDevice, u32),
    get_crc32: unsafe extern "C" fn(*mut KmsDevice, u32, *mut u32, *mut u32, *mut u32) -> i32,
    semsurf_create: unsafe extern "C" fn(*mut KmsDevice, u64) -> *mut Semaphore,
    semsurf_import: unsafe extern "C" fn(*mut KmsDevice, u32, u32, u64) -> *mut Semaphore,
    semsurf_destroy: unsafe extern "C" fn(*mut KmsDevice, *mut Semaphore),
    semsurf_read: unsafe extern "C" fn(*mut Semaphore, u64, *mut u64) -> i32,
    semsurf_signal: unsafe extern "C" fn(*mut Semaphore, u64, u64) -> i32,
    semsurf_register_waiter: unsafe extern "C" fn(
        *mut Semaphore,
        u64,
        u64,
        SemCallback,
        *mut c_void,
        *mut *mut SemWaiter,
    ) -> i32,
    semsurf_cancel_waiter: unsafe extern "C" fn(*mut Semaphore, *mut SemWaiter) -> bool,
    grant_permissions: unsafe extern "C" fn(*mut KmsDevice, u64, i32, u32, u32) -> i32,
    revoke_permissions: unsafe extern "C" fn(*mut KmsDevice, u64, u32, u32) -> i32,
    release_issuer_permissions: unsafe extern "C" fn(u64),
    query_bound_gpu: fn(u32, &mut GpuCaps) -> i32,
}

const _: () = assert!(core::mem::size_of::<Ops>() == 30 * core::mem::size_of::<usize>());

#[no_mangle]
unsafe extern "C" fn nv_rs_kms_get_ops_v2(
    output: *mut Ops, version: u32, ops_size: usize, commit_size: usize,
) -> i32 {
    if output.is_null() || version != 9 || ops_size != core::mem::size_of::<Ops>()
        || commit_size != core::mem::size_of::<Commit>()
    {
        return EINVAL;
    }
    unsafe {
        output.write(Ops {
            enumerate_gpus: kms_enumerate_gpus,
            set_drm_callbacks: kms_set_drm_callbacks,
            open_device,
            close_device,
            get_gpu_caps,
            query_connectors,
            get_edid,
            alloc_memory,
            import_memory,
            import_memory_fd,
            export_memory,
            export_memory_fd,
            export_dmabuf_sgt_fd,
            free_memory,
            disown_memory,
            commit_head,
            enable_vblank,
            disable_vblank,
            get_crc32: crc,
            semsurf_create,
            semsurf_import,
            semsurf_destroy,
            semsurf_read: kms_semsurf_read,
            semsurf_signal: kms_semsurf_signal,
            semsurf_register_waiter: kms_semsurf_register_waiter,
            semsurf_cancel_waiter: kms_semsurf_cancel_waiter,
            grant_permissions,
            revoke_permissions,
            release_issuer_permissions: kms_release_drm_permissions,
            query_bound_gpu,
        });
    }
    0
}

core::arch::global_asm!(
    ".pushsection .export_symbol,\"a\"",
    ".balign 8",
    "__export_symbol_nv_rs_kms_get_ops_v2:",
    ".asciz \"\"",
    ".ascii \"\\0\"",
    ".balign 8",
    ".quad nv_rs_kms_get_ops_v2",
    ".popsection",
);

#[cfg(nv_rs_modeset_unified)]
core::arch::global_asm!(
    ".pushsection .export_symbol,\"a\"",
    ".balign 8",
    "__export_symbol_nv_rs_kms_register_bar1_zap:",
    ".asciz \"\"",
    ".ascii \"\\0\"",
    ".balign 8",
    ".quad nv_rs_kms_register_bar1_zap",
    ".popsection",
);
