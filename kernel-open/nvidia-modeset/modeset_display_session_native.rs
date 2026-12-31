// SPDX-License-Identifier: MIT

//! Display RM session and lifetime of its BAR and DMA pushbuffers.

use core::{
    cell::UnsafeCell,
    ffi::c_void,
    mem::size_of,
    ptr,
    sync::atomic::{AtomicBool, Ordering},
};
use kernel::bindings;

use super::crc::{self, FrameCrc};

#[path = "modeset_instance.rs"]
pub(crate) mod instance;

const MAX_HEADS: usize = 4;
use super::pushbuffer::{self, PUT_LIMIT};
use super::CHANNEL_STRIDE;

const NOTIFIER_MEMORY: u32 = 0x40;
pub(super) const NOTIFIER_CONTEXT: u32 = 0x41;
const CRC_DMA_BYTES: u64 = (crc::NOTIFIER_WORDS * size_of::<u32>()) as u64;
const CORE_MMIO_OFFSET: u64 = 0x0068_0000;
const DISPLAY_MMIO_BYTES: u64 = 0x6_0000;
const CHANNEL_DMA_BYTES: u64 = 0x1000;
const GET_NUM_HEADS: u32 = 0x0073_0102;
const GET_BOOT_DISPLAYS: u32 = 0x0073_011e;

const DEVICE: u32 = 0x0008_0001;
const SUBDEVICE: u32 = 0x0008_0002;
const DISP_COMMON: u32 = 0x0008_0003;
pub(crate) const NVDISPLAY: u32 = 0x0008_0004;
const SF_USER: u32 = 0x0008_0005;
const HOTPLUG_EVENT: u32 = 0x0008_0006;
const CORE_PB_MEM: u32 = 0x0008_0008;
const CORE_PB_CTX: u32 = 0x0008_0009;
const WIN_PB_MEM_BASE: u32 = 0x0008_0010;
const WIN_PB_CTX_BASE: u32 = 0x0008_0018;
const CORE_CHANNEL: u32 = 0x0008_0020;
const WIN_CHANNEL_BASE: u32 = 0x0008_0030;
const CURSOR_CHANNEL_BASE: u32 = 0x0008_0040;
const CRC_MEM_BASE: u32 = 0x0008_0050;
const CRC_CTX_BASE: u32 = 0x0008_0058;

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct GpuCaps {
    pub(crate) gpu_id: u32,
    boot0: u32,
    arch_family: u32,
    pub(crate) display_present: u8,
    pub(super) is_gsp_rm: u8,
    pub(crate) max_heads: u8,
    pub(crate) max_sors: u8,
    pub(crate) max_windows: u8,
    pub(crate) generic_page_kind: u8,
    pub(super) page_kind_generation: u8,
    pub(super) sector_layout: u8,
    disp_class: u32,
    sf_user_class: u32,
    pub(crate) core_channel_class: u32,
    pub(crate) window_channel_class: u32,
    window_imm_channel_class: u32,
    pub(crate) cursor_channel_class: u32,
    rm_abi_flags: u32,
    bar0_phys: u64,
    bar0_size: u64,
    pub(crate) bar1_phys: u64,
    bar1_size: u64,
    pub(super) os_device_ptr: *mut c_void,
}

#[repr(C)]
pub(crate) struct Dma {
    pub(crate) cpu: *mut c_void,
    dma_addr: u64,
    pub(crate) size: u64,
    owner: *mut c_void,
}

// Zero-valid: a zero context keeps a partially registered notifier disarmed.
#[repr(C)]
struct CrcNotifier {
    buffer: Dma,
    context: u32,
}

impl CrcNotifier {
    fn allocate(&mut self, gpu: u32, client: u32, head: u32, setup: &mut Setup) {
        let context = CRC_CTX_BASE + head;
        if alloc_dma_context(gpu, client, CRC_MEM_BASE + head, context, 0x003e, CRC_DMA_BYTES,
            &mut self.buffer, setup, "CRC notifier DMA alloc", "CRC notifier ctxdma")
            && setup.rm("CRC notifier bind", unsafe { nv_rs_modeset_gsp_bind_ctxdma(gpu, client, CORE_CHANNEL, context) })
        {
            self.context = context;
        }
        // Even on a partial bind failure, keep the DMA allocation until the RM
        // client has been destroyed. An RM memory object may already reference it.
    }

    fn sample(&self) -> Option<FrameCrc> {
        if self.context == 0 || self.buffer.cpu.is_null()
            || self.buffer.size < (crc::NOTIFIER_WORDS * size_of::<u32>()) as u64
        {
            return None;
        }
        let words = self.buffer.cpu.cast::<u32>();
        crc::latest(crc::NOTIFIER_WORDS, |index| unsafe {
            let word = words.add(index).read_volatile();
            bindings::dma_rmb();
            u32::from_le(word)
        })
    }
}

#[repr(C)]
pub(crate) struct Display {
    pub(crate) gpu_id: u32,
    pub(super) dma_session: u64,
    // Zero before verification. The next 32 values encode RM instances 0..31.
    pub(super) instance_key: u32,
    pub(crate) h_client: u32,
    pub(crate) rm_open: bool,
    pub(crate) rm_disp_ready: bool,
    pub(crate) hw_channels_ready: bool,
    core_ready: bool,
    has_physical_connectors: AtomicBool,
    pub(crate) caps: GpuCaps,
    pub(crate) bar: *mut c_void,
    pub(crate) core_pb: Dma,
    pub(super) core_notifier: Dma,
    pub(super) notify_bound: bool,
    pub(super) notify_slot: core::sync::atomic::AtomicU32,
    pub(super) crc_pending: core::sync::atomic::AtomicU32,
    pub(crate) core_put: UnsafeCell<u32>,
    pub(crate) win_pb: [Dma; MAX_HEADS],
    pub(crate) win_put: UnsafeCell<[u32; MAX_HEADS]>,
    pub(crate) win_ready: [bool; MAX_HEADS],
    pub(crate) cursor_ready: [bool; MAX_HEADS],
    crc_notifiers: [CrcNotifier; MAX_HEADS],
    pub(crate) num_heads: u32,
    pub(crate) boot_display_mask: u32,
    pub(super) route: super::route::Route,
    pub(super) boot_connected: AtomicBool,
    pub(super) dp: super::dp::Cache,
    pub(super) dp_mask: core::sync::atomic::AtomicU32,
    pub(super) dp_down: core::sync::atomic::AtomicU32,
    pub(super) dp_wake: [core::sync::atomic::AtomicU8; 32],
    aux: [kernel::types::Opaque<bindings::mutex>; 32],
    pub(super) identity: (u32, u64),
    // While suspended the ready flags describe the channels to recreate,
    // not live instances that a final close can detach from the new GSP.
    #[cfg(nv_rs_modeset_unified)]
    pub(super) paused: AtomicBool,
}

#[repr(C)]
#[derive(Default)]
struct DmaChannelParams {
    channel_instance: u32,
    object_buffer: u32,
    object_notify: u32,
    offset: u32,
    control: u64,
    flags: u32,
    initial_get_put_offset: u32,
    object_error: u32,
    pad: u32,
}

#[repr(C)]
#[derive(Default)]
struct CursorChannelParams {
    channel_instance: u32,
    object_notify: u32,
    control: u64,
}

const _: () = {
    assert!(size_of::<DmaChannelParams>() == 40);
    assert!(size_of::<CursorChannelParams>() == 16);
};

#[cfg(target_pointer_width = "64")]
const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<GpuCaps>() == 88);
    assert!(size_of::<Dma>() == 32);
    assert!(offset_of!(GpuCaps, bar0_phys) == 48);
    assert!(offset_of!(GpuCaps, os_device_ptr) == 80);
};

unsafe extern "Rust" {
    safe fn nv_rs_modeset_dma_gpu_current_session(gpu: u32) -> u64;
    safe fn nv_rs_modeset_dma_gpu_session_stop_confirmed(gpu: u32, session: u64) -> bool;
    safe fn nv_rs_modeset_query_gpu_caps(gpu: u32, caps: &mut GpuCaps) -> i32;
    safe fn nv_rs_modeset_client_identity(gpu: u32, client: u32) -> (u32, u64);
    fn nv_rs_modeset_retry_scanout(gpu: u32);
    fn nv_rs_modeset_gsp_detach_pushbuf(gpu: u32, client: u32, class: u32, instance: u32) -> u32;
    fn nv_rs_modeset_park_dma(client: u32, identity: (u32, u64), owner: *mut c_void);
    fn nv_rs_modeset_release_client(gpu: u32, client: u32, identity: (u32, u64));
}

unsafe extern "C" {
    #[cfg(not(nv_rs_modeset_unified))]
    fn nv_rs_modeset_virtual_heads() -> u32;
    fn kms_rm_alloc_root(out_client: *mut u32) -> u32;
    fn kms_rm_alloc(client: u32, parent: u32, handle: u32, class: u32, params: *mut c_void) -> u32;
    fn kms_rm_control(
        client: u32,
        object: u32,
        command: u32,
        params: *mut c_void,
        size: u32,
    ) -> u32;
    fn kms_rm_alloc_sized(client: u32, parent: u32, handle: u32, class: u32, params: *mut c_void, size: u32) -> u32;
    fn kms_rm_free(client: u32, parent: u32, handle: u32) -> bool;
    fn nv_rs_modeset_open_gpu(gpu: u32, stack: *mut c_void) -> i32;
    fn nv_rs_modeset_close_gpu(gpu: u32, stack: *mut c_void);
    fn nv_rs_modeset_dma_alloc(gpu: u32, size: u64, out: *mut Dma) -> i32;
    fn nv_rs_modeset_dma_free(buffer: *mut Dma);
}

unsafe extern "Rust" {
    fn nv_rs_modeset_gsp_register_mem(
        gpu: u32,
        client: u32,
        device: u32,
        memory: u32,
        class: u32,
        address: u64,
        size: u64,
        kind: u32,
        flags: u32,
    ) -> u32;
    fn nv_rs_modeset_gsp_alloc_ctxdma(
        gpu: u32,
        client: u32,
        device: u32,
        subdevice: u32,
        context: u32,
        memory: u32,
        flags: u32,
        offset: u64,
        limit: u64,
    ) -> u32;
    fn nv_rs_modeset_gsp_bind_ctxdma(gpu: u32, client: u32, channel: u32, context: u32) -> u32;
}

// Preserve both error domains. A later optional failure (for example
// cursor allocation after CRC setup) must not overwrite the first cause.
#[derive(Default)]
struct Setup {
    first: Option<(&'static str, u32, i32)>,
}

impl Setup {
    fn fail(&mut self, step: &'static str, status: u32, errno: i32) {
        self.first.get_or_insert((step, status, errno));
        kernel::pr_warn!("nvidia_rs_modeset: {} failed rc={:#x} err={}\n", step, status, errno);
    }

    fn rm(&mut self, step: &'static str, status: u32) -> bool {
        if status != 0 {
            self.fail(step, status, 0);
        }
        status == 0
    }

    fn dma_channel(display: &Display, instance: u32, context: u32, pb: &Dma) -> DmaChannelParams {
        DmaChannelParams {
            channel_instance: instance,
            object_buffer: context,
            control: if display.caps.core_channel_class == 0xc57d { pb.dma_addr } else { 0 },
            ..DmaChannelParams::default()
        }
    }

    // The hardware GET may already be nonzero after channel allocation.
    // Start the software producer there on both first open and resume.
    fn window(&mut self, display: &Display, index: u32) -> Result<u32, ()> {
        let head = index as usize;
        let mut params = Self::dma_channel(display, index, WIN_PB_CTX_BASE + index, &display.win_pb[head]);
        if !self.rm("window channel alloc", display.allocate_display_channel(
            WIN_CHANNEL_BASE + index, display.caps.window_channel_class, &mut params,
        )) {
            return Err(());
        }
        if display.caps.core_channel_class == 0xc57d && !display.bar.is_null() {
            let control = display.window_control(head);
            let get = pushbuffer::read_get(control);
            if get < PUT_LIMIT && get.is_multiple_of(4) {
                return Ok(get);
            }
            if get != u32::MAX {
                // SAFETY: the new Window owns the mapped control aperture.
                unsafe { pushbuffer::nvdisp_pb_kickoff(control, 0) };
            }
        }
        Ok(0)
    }

    fn cursor(&mut self, display: &Display, index: u32) -> bool {
        let mut params = CursorChannelParams {
            channel_instance: index,
            ..CursorChannelParams::default()
        };
        self.rm("cursor channel alloc", display.alloc(
            NVDISPLAY, CURSOR_CHANNEL_BASE + index, display.caps.cursor_channel_class, &mut params,
        ))
    }

    fn report(&self, display: &Display) {
        let (step, status, errno) = self.first.unwrap_or(("none", 0, 0));
        let ready = display.win_ready.map(u8::from);
        kernel::pr_info!(
            "nvidia_rs_modeset: display session init done: h_client={:#x} notify={} core={} win={}{}{}{} failed={} rc={:#x} err={}\n",
            display.h_client, u8::from(display.notify_bound), u8::from(display.core_ready),
            ready[0], ready[1], ready[2], ready[3], step, status, errno
        );
    }
}

fn alloc_dma_context(
    gpu: u32, client: u32, memory: u32, context: u32, class: u32, bytes: u64, pb: &mut Dma,
    setup: &mut Setup, dma_step: &'static str, context_step: &'static str,
) -> bool {
    // SAFETY: The session owns the buffer through RM client teardown,
    // including a failed context allocation following registration.
    unsafe {
        let errno = nv_rs_modeset_dma_alloc(gpu, bytes, pb);
        if errno != 0 {
            setup.fail(dma_step, 0, errno);
            return false;
        }
        setup.rm(context_step, nv_rs_modeset_gsp_register_mem(
            gpu, client, DEVICE, memory, class, pb.dma_addr, pb.size, 0, 0,
        )) && setup.rm(context_step, nv_rs_modeset_gsp_alloc_ctxdma(
            gpu, client, DEVICE, SUBDEVICE, context, memory, 0, 0, pb.size.wrapping_sub(1),
        ))
    }
}

fn valid_heads(heads: u32) -> bool {
    (1..=MAX_HEADS as u32).contains(&heads)
}

impl GpuCaps {
    pub(super) fn uses_gmc_abi(&self) -> bool {
        self.rm_abi_flags & 1 != 0
    }

    fn fallback(&mut self, gpu: u32) {
        self.gpu_id = gpu;
        self.display_present = 1;
        let heads = if gpu == 0 {
            #[cfg(nv_rs_modeset_unified)]
            let configured = crate::virtual_heads();
            #[cfg(not(nv_rs_modeset_unified))]
            let configured = unsafe { nv_rs_modeset_virtual_heads() };
            configured as u8
        } else {
            2
        };
        self.max_heads = heads;
        self.max_sors = if gpu == 0 { heads } else { 4 };
        self.max_windows = if gpu == 0 { 2 * heads } else { 4 };
        self.generic_page_kind = 0x06;
        self.page_kind_generation = 2;
        self.sector_layout = 1;
    }
}

#[repr(C)]
struct HotplugCallback {
    invoke: extern "C" fn(*mut c_void, *mut c_void, u32, u32, u32),
    argument: usize,
}

// The existing hotplug IRQ path delivers the masks from the same GSP post.
// RM requires a callback registration to send the post in the first place.
extern "C" fn hotplug_post(_: *mut c_void, _: *mut c_void, _: u32, _: u32, _: u32) {}
static HOTPLUG_CALLBACK: HotplugCallback = HotplugCallback { invoke: hotplug_post, argument: 0 };

#[repr(C)]
struct EventAlloc {
    client: u32,
    source: u32,
    class: u32,
    notify: u32,
    callback: u64,
}

#[repr(C)]
struct Notification {
    event: u32,
    action: u32,
    state: u32,
    info32: u32,
    info16: u32,
}

const _: () = {
    assert!(size_of::<EventAlloc>() == 24);
    assert!(size_of::<Notification>() == 20);
};

fn register_hotplug(client: u32) -> Result<(), u32> {
    const CALLBACK_EX: u32 = 0x7e;
    const HOTPLUG: u32 = 1;
    const REPEAT: u32 = 2;
    let mut event = EventAlloc {
        client, source: 0, class: CALLBACK_EX, notify: HOTPLUG,
        callback: (&raw const HOTPLUG_CALLBACK) as u64,
    };
    // The subdevice owns the event until client teardown, including when
    // setting the action fails. The callback descriptor has static storage.
    let result = unsafe {
        kms_rm_alloc_sized(client, SUBDEVICE, HOTPLUG_EVENT, CALLBACK_EX,
            ptr::from_mut(&mut event).cast(), size_of::<EventAlloc>() as u32)
    };
    if result != 0 { return Err(result); }
    let mut params = Notification {
        event: HOTPLUG, action: REPEAT, state: 0, info32: 0, info16: 0,
    };
    let result = unsafe {
        kms_rm_control(client, SUBDEVICE, 0x2080_0301, ptr::from_mut(&mut params).cast(),
            size_of::<Notification>() as u32)
    };
    if result == 0 { Ok(()) } else { Err(result) }
}

/// One AUX transaction per output. A missing display ID uses the
/// first lane, as does a request naming the first bit of a mask.
fn aux_index(display: u32) -> usize {
    if display == 0 { 0 } else { display.trailing_zeros() as usize }
}

impl Display {
    pub(super) fn window_control(&self, index: usize) -> *mut c_void {
        self.bar.wrapping_byte_add(0x10000 + index * CHANNEL_STRIDE)
    }

    /// Keep retries, reply reads and link training within one sequence.
    /// The display is pinned in KmsDevice before the locks are initialized.
    pub(super) fn with_aux<T>(&self, id: u32, run: impl FnOnce() -> T) -> T {
        struct Unlock(*mut bindings::mutex);
        impl Drop for Unlock {
            fn drop(&mut self) {
                // SAFETY: Only constructed after locking this exact output.
                unsafe { bindings::mutex_unlock(self.0) };
            }
        }
        let lock = self.aux[aux_index(id)].get();
        // SAFETY: The display lease prevents close until the callback returns.
        unsafe { bindings::mutex_lock(lock) };
        let _guard = Unlock(lock);
        run()
    }

    /// A hotplug worker holds a live display until IRQ removal joins it.
    /// Ignore known non-DP outputs. An initial event can precede enumeration.
    pub(crate) fn refresh_hotplug(&self, mask: u32) {
        if self.h_client == 0 || !self.rm_disp_ready {
            return;
        }
        let known = self.dp_mask.load(Ordering::Acquire);
        let mut remaining = if known == 0 { mask } else { mask & known };
        while remaining != 0 {
            let id = 1u32 << remaining.trailing_zeros();
            remaining &= remaining - 1;
            let generation = self.dp.begin();
            let sink = self.with_aux(id, || pushbuffer::probe_sink(self.h_client, id));
            self.dp.publish(id, generation, sink);
        }
    }

    pub(crate) fn crc_context(&self, head: usize) -> Option<u32> {
        let context = self.crc_notifiers.get(head)?.context;
        (context != 0).then_some(context)
    }

    pub(super) fn crc_buffer(&self, head: usize) -> Option<&Dma> {
        Some(&self.crc_notifiers.get(head)?.buffer)
    }

    pub(crate) fn crc_sample(&self, head: usize) -> Option<FrameCrc> {
        self.crc_notifiers.get(head)?.sample()
    }

    pub(super) fn dma_admitted(&self) -> bool {
        !self.rm_open || (self.dma_session != 0
            && nv_rs_modeset_dma_gpu_current_session(self.gpu_id) == self.dma_session)
    }

    pub(crate) fn has_physical_connectors(&self) -> bool {
        self.has_physical_connectors.load(Ordering::Acquire)
    }

    fn alloc<T>(&self, parent: u32, handle: u32, class: u32, args: &mut T) -> u32 {
        unsafe {
            kms_rm_alloc(
                self.h_client,
                parent,
                handle,
                class,
                ptr::from_mut(args).cast(),
            )
        }
    }

    fn alloc_display_object(&self, parent: u32, handle: u32, class: u32) -> u32 {
        unsafe { kms_rm_alloc(self.h_client, parent, handle, class, ptr::null_mut()) }
    }

    fn setup_display(&mut self, setup: &mut Setup) {
        let gpu = self.gpu_id;
        let mut client = 0;
        let status = unsafe { kms_rm_alloc_root(&mut client) };
        if status != 0 || client == 0 {
            setup.fail("root client", status, 0);
            return;
        }
        self.h_client = client;

        let query = instance::query(client, gpu);
        let Ok(instance) = query else {
            setup.fail("device instance query", 0, query.err().unwrap_or(0));
            // SAFETY: No device object has been allocated on this client.
            if unsafe { kms_rm_free(client, 0, client) } {
                self.h_client = 0;
            }
            return;
        };
        self.instance_key = instance.device + 1;
        let mut device_params = [0u32; 14];
        device_params[0] = instance.device;
        let mut subdevice = instance.subdevice;
        if !setup.rm("device", self.alloc(client, DEVICE, 0x0080, &mut device_params))
            || !setup.rm("subdevice", self.alloc(DEVICE, SUBDEVICE, 0x2080, &mut subdevice))
            || !setup.rm("display common", self.alloc_display_object(DEVICE, DISP_COMMON, 0x0073))
        {
            return;
        }

        self.identity = nv_rs_modeset_client_identity(gpu, client);
        if let Err(status) = register_hotplug(client) {
            unsafe {
                bindings::_printk(
                    c"\x014nvidia_rs_modeset: display hotplug unavailable (0x%x)\n".as_ptr().cast(),
                    status,
                );
            }
        }

        for (parent, handle, class) in [
            (DEVICE, NVDISPLAY, self.caps.disp_class),
            (SUBDEVICE, SF_USER, self.caps.sf_user_class),
        ] {
            if class == 0 { continue; }
            let status = self.alloc_display_object(parent, handle, class);
            let step = if handle == NVDISPLAY { "NvDisplay class alloc" } else { "SF user class alloc" };
            if !setup.rm(step, status) {
                crate::trace::failure(crate::trace::Failure::DisplayAlloc, i64::from(status), 0);
                // SAFETY: the log site name is a static NUL-terminated string.
                if unsafe { kernel::bindings::__printk_ratelimit(c"nvidia_rs_modeset".as_ptr().cast()) } != 0 {
                    kernel::pr_warn!("Display class {:#x} allocation failed with {:#x}\n", class, status);
                }
            }
        }

        let mut reply = [0u32; 3];
        let rc = unsafe {
            kms_rm_control(
                client,
                DISP_COMMON,
                GET_NUM_HEADS,
                reply.as_mut_ptr().cast(),
                12,
            )
        };
        if setup.rm("head count query", rc) && valid_heads(reply[2]) {
            self.num_heads = reply[2];
        }
        let mut boot_displays = [0u32; 2];
        if unsafe {
            kms_rm_control(
                client,
                DISP_COMMON,
                GET_BOOT_DISPLAYS,
                boot_displays.as_mut_ptr().cast(),
                size_of::<[u32; 2]>() as u32,
            )
        } == 0
        {
            self.boot_display_mask = boot_displays[1];
        }
        let mut heads = if self.num_heads == 0 {
            u32::from(self.caps.max_heads)
        } else {
            self.num_heads
        };
        if !valid_heads(heads) {
            heads = 1;
        }
        self.num_heads = heads;
        self.rm_disp_ready = true;
    }

    fn allocate_display_channel<T>(&self, handle: u32, class: u32, params: &mut T) -> u32 {
        unsafe {
            kms_rm_alloc_sized(self.h_client, NVDISPLAY, handle, class,
                ptr::from_mut(params).cast(), size_of::<T>() as u32)
        }
    }

    // Without a Core channel software operation remains available. Once RM
    // grants Core, every exposed head must own its primary Window.
    fn setup_channels(&mut self, heads: u32, setup: &mut Setup) -> Result<(), ()> {
        let gpu = self.gpu_id;
        let client = self.h_client;
        let caps = &self.caps;
        if caps.display_present == 0
            || caps.core_channel_class == 0
            || caps.window_channel_class == 0
            || !alloc_dma_context(gpu, client, CORE_PB_MEM, CORE_PB_CTX, 0x003e, CHANNEL_DMA_BYTES,
                &mut self.core_pb, setup, "core push buffer DMA alloc", "core push buffer ctxdma")
        {
            return Ok(());
        }

        let c57d = caps.core_channel_class == 0xc57d;
        // FINISHED is written through the selected memory class. A VIDMEM
        // registration would send a system DMA address to VRAM.
        let notifier = caps.core_channel_class < 0xc97d
            && alloc_dma_context(gpu, client, NOTIFIER_MEMORY, NOTIFIER_CONTEXT,
                0x003e, CHANNEL_DMA_BYTES, &mut self.core_notifier, setup, "notifier DMA alloc", "notifier ctxdma");
        if c57d && !notifier {
            return Ok(());
        }
        let mut core = Setup::dma_channel(self, 0, CORE_PB_CTX, &self.core_pb);
        if !setup.rm("core channel alloc", self.allocate_display_channel(CORE_CHANNEL, caps.core_channel_class, &mut core)) {
            return Ok(());
        }
        self.core_ready = true;
        // SAFETY: RM now owns both the Core channel and the notifier context.
        self.notify_bound = notifier && setup.rm("core notifier bind", unsafe {
            nv_rs_modeset_gsp_bind_ctxdma(gpu, client, CORE_CHANNEL, NOTIFIER_CONTEXT)
        });
        if c57d && (!self.notify_bound || !self.initialise_c57d_core(NOTIFIER_CONTEXT)) {
            if self.notify_bound {
                setup.fail("core channel init", 0, 0);
            }
            return Err(());
        }
        for index in 0..heads {
            let context = WIN_PB_CTX_BASE.wrapping_add(index);
            let Some(pushbuffer) = self.win_pb.get_mut(index as usize) else {
                return Err(());
            };
            if !alloc_dma_context(
                gpu,
                client,
                WIN_PB_MEM_BASE.wrapping_add(index),
                context,
                0x003e,
                CHANNEL_DMA_BYTES,
                pushbuffer,
                setup,
                "window push buffer DMA alloc",
                "window push buffer ctxdma",
            ) {
                return Err(());
            }
            let head = index as usize;
            let put = setup.window(self, index)?;
            self.win_ready[head] = true;
            self.win_put.get_mut()[head] = put;
            if caps.core_channel_class < 0xc97d {
                self.crc_notifiers[head].allocate(gpu, client, index, setup);
            }
            if caps.cursor_channel_class != 0 {
                self.cursor_ready[head] = setup.cursor(self, index);
            }
        }
        self.hw_channels_ready = true;
        Ok(())
    }
}

pub(crate) fn kms_display_open(display: &mut Display, gpu: u32) -> Result<(), ()> {
    // SAFETY: The caller allocated the final KmsDevice on the heap.
    // Initialize before any failure path can call kms_display_close.
    for lock in &display.aux {
        unsafe { bindings::__mutex_init(lock.get(), c"nv_rs_dp_aux".as_ptr().cast(),
            kernel::static_lock_class!().as_ptr()) };
    }
    let mut setup = Setup::default();
    display.gpu_id = gpu;
    if gpu == 0 || nv_rs_modeset_query_gpu_caps(gpu, &mut display.caps) != 0 {
        display.caps.fallback(gpu);
    } else if unsafe { nv_rs_modeset_open_gpu(gpu, ptr::null_mut()) } == 0 {
        display.rm_open = true;
        display.dma_session = nv_rs_modeset_dma_gpu_current_session(gpu);
        if display.dma_session == 0 {
            return Err(());
        }
        // SAFETY: OPEN_LOCK excludes another open/close on this GPU. Retry
        // the old root before allocating any handles for this session.
        unsafe { nv_rs_modeset_retry_scanout(gpu) };
        display.setup_display(&mut setup);
    } else {
        // A query can race removal. Never map BARs without the RM open.
        return Err(());
    }

    if !display.rm_open && display.h_client == 0 {
        display.instance_key = crate::offline_instance(gpu).map_or(0, |id| id + 1);
    }
    if display.num_heads == 0 {
        display.num_heads = u32::from(display.caps.max_heads);
        if !valid_heads(display.num_heads) {
            display.num_heads = 1;
        }
    }

    let caps = &display.caps;
    if caps.display_present != 0
        && caps.bar0_phys != 0
        && caps.bar0_size >= CORE_MMIO_OFFSET + DISPLAY_MMIO_BYTES
    {
        if let Some(start) = caps.bar0_phys.checked_add(CORE_MMIO_OFFSET) {
            display.bar = unsafe { bindings::ioremap(start, DISPLAY_MMIO_BYTES as _) };
        }
    }
    if display.rm_disp_ready {
        if let Err(error) = display.setup_channels(display.num_heads, &mut setup) {
            setup.report(display);
            return Err(error);
        }
        #[cfg(nv_rs_modeset_unified)]
        if display.hw_channels_ready && !display.bar.is_null() && unsafe { crate::CA_SST } {
            let mut route = super::route::Route::capture(
                display.caps.core_channel_class,
                display.boot_display_mask,
                display.num_heads,
                display.caps.max_sors.into(),
                |offset| display.core_read(offset),
            );
            // Module options are read-only after initialization.
            route.multi = unsafe { crate::CA_MULTI } && route.id != 0;
            route.rgb8 = unsafe { crate::CA_RGB8 };
            display.route = route;
            display
                .boot_connected
                .store(route.id != 0, Ordering::Relaxed);
        }
    }
    if display.rm_open {
        setup.report(display);
    }
    Ok(())
}

// GSP needs the live FE to process both the detach control and the channel
// destructors. Also handle a partially opened session with only a core or a
// subset of the windows. A child failure never authorizes freeing its DMA.
fn close_channels(display: &Display, client: u32, windows: &[bool], cursors: &[bool]) -> bool {
    if client == 0 || !display.core_ready {
        return true;
    }
    // SAFETY: This module parameter is read-only after module initialization.
    if display.caps.is_gsp_rm != 0 && unsafe { crate::DETACH_PUSHBUF } {
        let detach = |class, instance| {
            // SAFETY: The caller owns the display and its open RM client. The
            // core takes its API and node locks around the GSP operation.
            unsafe { nv_rs_modeset_gsp_detach_pushbuf(display.gpu_id, client, class, instance) };
        };
        detach(display.caps.core_channel_class, 0);
        for (index, (&window, &cursor)) in windows.iter().zip(cursors).enumerate() {
            if window {
                detach(display.caps.window_channel_class, index as u32);
            }
            if cursor {
                detach(display.caps.cursor_channel_class, index as u32);
            }
        }
    }
    let free = |handle| {
        // SAFETY: These fixed handles were acquired under NVDISPLAY on this
        // client. Final close or the PM commit lock excludes new submissions.
        unsafe { kms_rm_free(client, NVDISPLAY, handle) }
    };
    let mut confirmed = true;
    for (index, (&window, &cursor)) in windows.iter().zip(cursors).enumerate() {
        if cursor {
            confirmed &= free(CURSOR_CHANNEL_BASE + index as u32);
        }
        if window {
            confirmed &= free(WIN_CHANNEL_BASE + index as u32);
        }
    }
    confirmed & free(CORE_CHANNEL)
}

// The PM caller holds OPEN_LOCK and the commit lock. Keep memory, context
// handles and coherent DMA owned by this client while its channels are down.
#[cfg(nv_rs_modeset_unified)]
pub(super) fn suspend_channels(display: &Display) -> bool {
    if display.paused.swap(true, Ordering::AcqRel) {
        return false;
    }
    let client = display.h_client;
    if display.identity == (0, 0)
        || nv_rs_modeset_client_identity(display.gpu_id, client) != display.identity
    {
        return false;
    }
    close_channels(display, client, &display.win_ready, &display.cursor_ready)
}

#[cfg(nv_rs_modeset_unified)]
fn reset_dma(buffer: &Dma) {
    if !buffer.cpu.is_null() {
        // SAFETY: this is the retained coherent allocation. The previous
        // channels are stopped and no new channel references it yet.
        unsafe { buffer.cpu.cast::<u8>().write_bytes(0, buffer.size as usize) };
    }
}

// Called after the original device, display and DMA contexts have been
// replayed. Every successful allocation belongs to the same RM client.
// On partial failure only detach the new channels that actually exist.
#[cfg(nv_rs_modeset_unified)]
pub(super) fn resume_channels(display: &Display) -> Result<(), i32> {
    const EIO: i32 = -(bindings::EIO as i32);
    if !display.paused.load(Ordering::Acquire) {
        return Ok(());
    }
    let gpu = display.gpu_id;
    let client = display.h_client;
    if display.identity == (0, 0) || nv_rs_modeset_client_identity(gpu, client) != display.identity {
        return Err(-(bindings::ENODEV as i32));
    }
    if !display.core_ready {
        display.paused.store(false, Ordering::Release);
        return Ok(());
    }

    reset_dma(&display.core_pb);
    reset_dma(&display.core_notifier);
    for (pb, crc) in display.win_pb.iter().zip(&display.crc_notifiers) {
        reset_dma(pb);
        reset_dma(&crc.buffer);
    }
    display.notify_slot.store(0, Ordering::Relaxed);
    display.crc_pending.store(0, Ordering::Relaxed);
    // SAFETY: the caller holds the commit lock and excludes the old
    // channel producers. Publish clean rings before giving them to GSP.
    unsafe {
        display.core_put.get().write(0);
        display.win_put.get().write([0; MAX_HEADS]);
        bindings::dma_wmb();
    }

    let mut setup = Setup::default();
    let mut core = Setup::dma_channel(display, 0, CORE_PB_CTX, &display.core_pb);
    if !setup.rm("resume core channel", display.allocate_display_channel(
        CORE_CHANNEL, display.caps.core_channel_class, &mut core,
    )) {
        return Err(EIO);
    }
    let mut windows = [false; MAX_HEADS];
    let mut cursors = [false; MAX_HEADS];
    let result = (|| {
        let bind = |context| {
            // SAFETY: the Core handle and the retained context belong to
            // this client. The caller excludes teardown during replay.
            unsafe { nv_rs_modeset_gsp_bind_ctxdma(gpu, client, CORE_CHANNEL, context) }
        };
        if display.notify_bound && !setup.rm("resume core notifier", bind(NOTIFIER_CONTEXT)) {
            return Err(EIO);
        }
        if display.caps.core_channel_class == 0xc57d
            && (!display.notify_bound || !display.initialise_c57d_core(NOTIFIER_CONTEXT))
        {
            return Err(EIO);
        }
        for head in 0..MAX_HEADS {
            let index = head as u32;
            if display.win_ready[head] {
                let put = setup.window(display, index).map_err(|()| EIO)?;
                windows[head] = true;
                // SAFETY: the commit lock still excludes Window producers.
                unsafe { (*display.win_put.get())[head] = put };
                if let Some(context) = display.crc_context(head) {
                    if !setup.rm("resume CRC notifier", bind(context)) {
                        return Err(EIO);
                    }
                }
            }
            if display.cursor_ready[head] {
                if !setup.cursor(display, index) {
                    return Err(EIO);
                }
                cursors[head] = true;
            }
        }
        Ok(())
    })();
    if result.is_err() {
        close_channels(display, client, &windows, &cursors);
        return result;
    }
    display.paused.store(false, Ordering::Release);
    Ok(())
}

// RM owns the FE instance pointer across sessions. Release the channel tree
// before its DMA buffers, leaving 0x610010 and 0x610014 intact for reopen.
pub(crate) fn kms_display_close(display: &mut Display) {
    // SAFETY: Failed open or last display reference after callbacks drain.
    for lock in &display.aux {
        unsafe { bindings::mutex_destroy(lock.get()) };
    }
    if !display.bar.is_null() {
        unsafe { bindings::iounmap(display.bar) };
        display.bar = ptr::null_mut();
    }
    let client = core::mem::take(&mut display.h_client);
    #[cfg(nv_rs_modeset_unified)]
    let paused = display.paused.load(Ordering::Acquire);
    #[cfg(not(nv_rs_modeset_unified))]
    let paused = false;
    let current = display.dma_admitted();
    if !paused && current {
        close_channels(display, client, &display.win_ready, &display.cursor_ready);
    }
    // SAFETY: this is the last display reference. Only a confirmed root
    // release proves the client cannot read through a failed child FREE.
    let confirmed = client == 0 || if current {
        // SAFETY: the original PCI session is still current, and this is the last reference.
        unsafe { kms_rm_free(client, 0, client) }
    } else {
        nv_rs_modeset_dma_gpu_session_stop_confirmed(display.gpu_id, display.dma_session)
    };
    if client != 0 && confirmed {
        unsafe { nv_rs_modeset_release_client(display.gpu_id, client, display.identity) };
    }
    for buffer in core::iter::once(&mut display.core_pb)
        .chain(core::iter::once(&mut display.core_notifier))
        .chain(display.win_pb.iter_mut())
        .chain(display.crc_notifiers.iter_mut().map(|notifier| {
            notifier.context = 0;
            &mut notifier.buffer
        }))
    {
        if !buffer.owner.is_null() {
            if confirmed {
                unsafe { nv_rs_modeset_dma_free(buffer) };
            } else {
                let owner = core::mem::replace(&mut buffer.owner, ptr::null_mut());
                // SAFETY: transfer the sole DMA owner to the core. It outlives
                // the modeset module and waits for a confirmed GPU stop.
                unsafe { nv_rs_modeset_park_dma(client, display.identity, owner) };
            }
        }
    }
    if display.rm_open {
        unsafe { nv_rs_modeset_close_gpu(display.gpu_id, ptr::null_mut()) };
        display.rm_open = false;
    }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn kms_display_set_physical(display: *const Display, physical: bool) {
    unsafe { &*display }
        .has_physical_connectors
        .store(physical, Ordering::Release);
}

#[no_mangle]
pub(crate) unsafe extern "C" fn kms_display_bind_ctxdma(
    display: *const Display,
    context: u32,
) -> bool {
    let display = unsafe { &*display };
    if !display.hw_channels_ready {
        return true;
    }
    let gpu = display.gpu_id;
    let client = display.h_client;
    if unsafe { nv_rs_modeset_gsp_bind_ctxdma(gpu, client, CORE_CHANNEL, context) } != 0 {
        return false;
    }
    for (index, ready) in display.win_ready.iter().enumerate() {
        if *ready {
            let channel = WIN_CHANNEL_BASE + index as u32;
            if unsafe { nv_rs_modeset_gsp_bind_ctxdma(gpu, client, channel, context) } != 0 {
                return false;
            }
        }
    }
    true
}
