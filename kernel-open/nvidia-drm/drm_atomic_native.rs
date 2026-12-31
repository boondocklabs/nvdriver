// SPDX-License-Identifier: MIT

//! DRM plane and CRTC state checks, head commits, and vblank events.

use core::ffi::c_void;
use core::ptr;
use core::sync::atomic::{AtomicU32, Ordering};
use kernel::bindings as b;

use crate::{drm_ext as d, gem, ops, trace::{self, Flip}};

#[repr(C)]
pub(super) struct Crtc {
    pub(super) base: d::drm_crtc,
    head: u32,
}

#[repr(C)]
struct Connector {
    base: d::drm_connector,
    encoder: d::drm_encoder,
    info: d::nv_rs_kms_connector_info,
}

#[repr(C)]
pub(super) struct Device {
    pub(super) link: b::list_head,
    pub(super) dev: *mut b::drm_device,
    pub(super) pci: *mut b::pci_dev,
    pub(super) platform: *mut b::platform_device,
    pub(super) kms: *mut c_void,
    pub(super) gems: *mut gem::Gem,
    kms_users: AtomicU32,
    pub(super) caps: d::nv_rs_kms_gpu_caps,
    pub(super) gpu_id: u32,
    pub(super) master: crate::master::Master,
    pub(super) heads: u32,
    pub(super) connectors: u32,
    pub(super) modifiers: [u64; 8],
    pub(super) crtcs: [Crtc; 4],
    primary_planes: [d::drm_plane; 4],
    cursor_planes: [d::drm_plane; 4],
    links: [Connector; 16],
}

// DRM unplug drains ioctl users before atomic shutdown. Vblank, however,
// can enter in IRQ context and still needs KMS during shutdown. Close this
// second gate only after shutdown and wait in the removal task, never in IRQ.
const CLOSED: u32 = 1 << 31;
pub(super) struct KmsAccess(*mut Device);

impl KmsAccess {
    pub(super) unsafe fn enter(device: *mut Device) -> Option<Self> {
        let users = unsafe { &(*device).kms_users };
        users.try_update(Ordering::Acquire, Ordering::Relaxed, |n| {
            (n < CLOSED - 1).then(|| n + 1)
        }).ok()?;
        Some(Self(device))
    }

    fn get(&self) -> *mut c_void {
        unsafe { (*self.0).kms }
    }

    pub(super) unsafe fn drain(device: *mut Device) {
        let users = unsafe { &(*device).kms_users };
        users.fetch_or(CLOSED, Ordering::AcqRel);
        while users.load(Ordering::Acquire) != CLOSED {
            unsafe { b::msleep(1) };
        }
    }
}

impl Drop for KmsAccess {
    fn drop(&mut self) {
        unsafe { (*self.0).kms_users.fetch_sub(1, Ordering::Release) };
    }
}

impl Device {
    pub(super) fn supports_fb_modifier(&self, modifier: u64) -> bool {
        // Bits 25:23 select compression on NVIDIA block-linear modifiers.
        if modifier >> 56 == 3 && (modifier >> 23) & 7 != 0 {
            return false;
        }
        self.modifiers
            .iter()
            .copied()
            .take_while(|&value| value != INVALID)
            .any(|value| value == modifier)
    }
}

pub(super) unsafe fn device(dev: *mut b::drm_device) -> *mut Device {
    unsafe { (*dev).dev_private.cast() }
}

unsafe fn new_crtc_state(
    commit: *mut d::drm_atomic_commit,
    crtc: *mut d::drm_crtc,
) -> *mut d::drm_crtc_state {
    unsafe { (*(*commit).crtcs.add((*crtc).index as usize)).new_state }
}

unsafe extern "C" fn plane_check(
    plane: *mut d::drm_plane,
    commit: *mut d::drm_atomic_commit,
) -> i32 {
    unsafe {
        let state = (*(*commit).planes.add((*plane).index as usize)).new_state;
        if state.is_null() || (*state).crtc.is_null() || (*state).fb.is_null() {
            return 0;
        }
        if (*plane).type_ == d::drm_plane_type_DRM_PLANE_TYPE_PRIMARY {
            let s = &*state;
            if !gem::framebuffer::primary_pitch_valid(s.fb)
                || (s.src_x | s.src_y | s.src_w | s.src_h) & 0xffff != 0
                || s.src_w >> 16 > 0x7fff || s.src_h >> 16 > 0x7fff
            {
                return -(b::EINVAL as i32);
            }
        }
        if gem::framebuffer::unscannable((*state).fb, (*plane).type_ == d::drm_plane_type_DRM_PLANE_TYPE_CURSOR) {
            return -(b::EINVAL as i32);
        }
        if (*plane).type_ == d::drm_plane_type_DRM_PLANE_TYPE_CURSOR
            && !gem::framebuffer::cursor_valid((*state).fb, (*state).crtc_w, (*state).crtc_h)
        {
            return -(b::EINVAL as i32);
        }
        let crtc_state = new_crtc_state(commit, (*state).crtc);
        if crtc_state.is_null() {
            return 0;
        }
        // Pixel-perfect scanout. Overlay coordinates may be positioned.
        const NO_SCALING: i32 = 1 << 16;
        d::drm_atomic_helper_check_plane_state(
            state,
            crtc_state,
            NO_SCALING,
            NO_SCALING,
            (*plane).type_ != d::drm_plane_type_DRM_PLANE_TYPE_PRIMARY,
            true,
        )
    }
}

unsafe extern "C" fn plane_update(_: *mut d::drm_plane, _: *mut d::drm_atomic_commit) {}

unsafe extern "C" fn format_mod_supported(
    plane: *mut d::drm_plane,
    _format: u32,
    modifier: u64,
) -> bool {
    if modifier == LINEAR {
        return true;
    }
    let dev = unsafe { device((*plane).dev) };
    let modifiers = unsafe { &*(&raw const (*dev).modifiers) };
    modifiers
        .iter()
        .take_while(|&&item| item != INVALID)
        .any(|&item| item == modifier)
}

macro_rules! ops_table {
    ($wrapper:ident, $symbol:ident, $ty:ident, $($callback:ident = $function:path),+ $(,)?) => {
        #[repr(transparent)]
        struct $wrapper(d::$ty);

        // The static is immutable and the callbacks synchronize their state.
        unsafe impl Sync for $wrapper {}

        #[no_mangle]
        static $symbol: $wrapper = $wrapper(d::$ty {
            $($callback: Some($function),)+
            ..unsafe { core::mem::zeroed() }
        });
    };
}

ops_table!(
    PlaneHelper,
    nv_rs_plane_helper_funcs,
    drm_plane_helper_funcs,
    prepare_fb = d::drm_gem_plane_helper_prepare_fb,
    atomic_check = plane_check,
    atomic_update = plane_update,
);

ops_table!(
    Plane,
    nv_rs_plane_funcs,
    drm_plane_funcs,
    update_plane = d::drm_atomic_helper_update_plane,
    disable_plane = d::drm_atomic_helper_disable_plane,
    destroy = d::drm_plane_cleanup,
    reset = d::drm_atomic_helper_plane_reset,
    atomic_duplicate_state = d::drm_atomic_helper_plane_duplicate_state,
    atomic_destroy_state = d::drm_atomic_helper_plane_destroy_state,
    format_mod_supported = format_mod_supported,
);

unsafe extern "C" fn enable_vblank(crtc: *mut d::drm_crtc) -> i32 {
    unsafe {
        let access = KmsAccess::enter(device((*crtc).dev));
        let kms = access.as_ref().map_or(ptr::null_mut(), KmsAccess::get);
        if kms.is_null() {
            return 0;
        }
        (ops().enable_vblank)(kms, (*crtc.cast::<Crtc>()).head)
    }
}

unsafe extern "C" fn disable_vblank(crtc: *mut d::drm_crtc) {
    unsafe {
        let access = KmsAccess::enter(device((*crtc).dev));
        let kms = access.as_ref().map_or(ptr::null_mut(), KmsAccess::get);
        if !kms.is_null() {
            (ops().disable_vblank)(kms, (*crtc.cast::<Crtc>()).head);
        }
    }
}

unsafe extern "C" fn atomic_enable(crtc: *mut d::drm_crtc, _: *mut d::drm_atomic_commit) {
    unsafe { d::drm_crtc_vblank_on(crtc) };
}

fn submit_head(kms: *mut c_void, commit: &d::nv_rs_kms_head_commit) {
    let mut status = 0;
    for _ in 0..3 {
        status = unsafe { (ops().commit_head)(kms, commit) };
        if status != -(b::EBUSY as i32) {
            break;
        }
        unsafe { b::usleep_range_state(1000, 2000, b::TASK_UNINTERRUPTIBLE) };
    }
    if commit.enable != 0 {
        let handle = if commit.primary_mem.is_null() {
            0 // A foreign DMA-BUF has no KMS handle.
        } else {
            // SAFETY: the atomic flush pins the scanout backing through submission.
            // Read only the immutable handle while the mapping can change.
            unsafe { (*commit.primary_mem).handle_id }
        };
        trace::flip(
            if status == 0 { Flip::Commit } else { Flip::Fail },
            commit.head, handle, u64::from(commit.tearing), status,
        );
    }
    let operation = if commit.enable == 0 {
        c"nv_rs_drm_disable"
    } else {
        c"nv_rs_drm_flip"
    };
    if status != 0 && unsafe { b::__printk_ratelimit(operation.as_ptr().cast()) } != 0 {
        kernel::pr_warn!(
            "nvidia_rs_drm: head {} enable={} commit failed ({})\n",
            commit.head,
            commit.enable,
            status
        );
    }
}

unsafe extern "C" fn atomic_disable(crtc: *mut d::drm_crtc, _: *mut d::drm_atomic_commit) {
    unsafe {
        let access = KmsAccess::enter(device((*crtc).dev));
        let kms = access.as_ref().map_or(ptr::null_mut(), KmsAccess::get);
        if !kms.is_null() {
            let mut commit: d::nv_rs_kms_head_commit = core::mem::zeroed();
            commit.head = (*crtc.cast::<Crtc>()).head;
            submit_head(kms, &commit);
        }
        d::drm_crtc_vblank_off(crtc);
    }
}

unsafe fn fill_plane(commit: &mut d::nv_rs_kms_head_commit, crtc: *mut d::drm_crtc) {
    unsafe {
        if let Some(primary) = (*crtc).primary.as_ref() {
            if let Some(state) = primary.state.as_ref() {
                if let Some(fb) = state.fb.as_ref() {
                    commit.src_x = state.src_x >> 16;
                    commit.src_y = state.src_y >> 16;
                    commit.src_w = state.src_w >> 16;
                    commit.src_h = state.src_h >> 16;
                    commit.fb_width = fb.width;
                    commit.fb_height = fb.height;
                    let layout = gem::framebuffer::layout(fb);
                    commit.fb_pitch = layout.pitch;
                    commit.fb_format = fb.format.as_ref().map_or(0, |format| format.format);
                    commit.fb_modifier = layout.modifier;
                    commit.fb_offset = fb.offsets[0];
                    (commit.primary_mem, commit.primary_dma_addr) = gem::scanout_backing(fb.obj[0]);
                }
            }
        }
        if let Some(cursor) = (*crtc).cursor.as_ref() {
            if let Some(state) = cursor.state.as_ref() {
                if !state.fb.is_null() && state.visible {
                    commit.cursor_x = state.crtc_x;
                    commit.cursor_y = state.crtc_y;
                    commit.cursor_w = state.crtc_w;
                    commit.cursor_h = state.crtc_h;
                    commit.cursor_mem = gem::scanout_backing((*state.fb).obj[0]).0;
                }
            }
        }
    }
}

unsafe fn send_event(crtc: *mut d::drm_crtc) {
    unsafe {
        let state = (*crtc).state;
        if state.is_null() || (*state).event.is_null() {
            return;
        }
        // This is the DRM device's spinlock_t and raw_spinlock_t at offset zero.
        // Linux requires IRQ-save event_lock when sending or arming an event.
        let lock = (&raw mut (*(*crtc).dev).event_lock).cast::<b::raw_spinlock_t>();
        let flags = b::_raw_spin_lock_irqsave(lock);
        if d::drm_crtc_vblank_get(crtc) == 0 {
            d::drm_crtc_arm_vblank_event(crtc, (*state).event);
        } else {
            d::drm_crtc_send_vblank_event(crtc, (*state).event);
        }
        (*state).event = ptr::null_mut();
        b::_raw_spin_unlock_irqrestore(lock, flags);
    }
}

unsafe extern "C" fn atomic_flush(crtc: *mut d::drm_crtc, state: *mut d::drm_atomic_commit) {
    unsafe {
        let dev = device((*crtc).dev);
        let access = KmsAccess::enter(dev);
        let kms = access.as_ref().map_or(ptr::null_mut(), KmsAccess::get);
        let crtc_state = new_crtc_state(state, crtc);
        if !kms.is_null() && !crtc_state.is_null() && (*crtc_state).active {
            let mut commit: d::nv_rs_kms_head_commit = core::mem::zeroed();
            commit.head = (*crtc.cast::<Crtc>()).head;
            commit.enable = 1;
            commit.tearing = u8::from((*crtc_state).async_flip);

            let links = &*(&raw const (*dev).links);
            for connector in links.iter().take((*dev).connectors as usize) {
                if !connector.base.state.is_null() && (*connector.base.state).crtc == crtc {
                    commit.dpy_id = connector.info.dpy_id;
                    commit.connector_type = connector.info.type_;
                    commit.sor_index = connector.info.sor_index;
                    if matches!(
                        commit.connector_type,
                        d::nv_rs_kms_connector_type_NV_RS_KMS_CONN_DP
                            | d::nv_rs_kms_connector_type_NV_RS_KMS_CONN_HDMI
                    ) && connector.base.display_info.has_audio
                    {
                        // DRM rewrites the ELD on hotplug. Snapshot it before any RM call.
                        let lock = (&raw const connector.base.eld_mutex).cast_mut().cast();
                        b::mutex_lock(lock);
                        commit.audio_eld.copy_from_slice(&connector.base.eld[..96]);
                        b::mutex_unlock(lock);
                    }
                    break;
                }
            }

            let mode = &(*crtc_state).adjusted_mode;
            commit.mode.pixel_clock_khz = mode.clock as u32;
            commit.mode.hdisplay = u32::from(mode.hdisplay);
            commit.mode.hsync_start = u32::from(mode.hsync_start);
            commit.mode.hsync_end = u32::from(mode.hsync_end);
            commit.mode.htotal = u32::from(mode.htotal);
            commit.mode.vdisplay = u32::from(mode.vdisplay);
            commit.mode.vsync_start = u32::from(mode.vsync_start);
            commit.mode.vsync_end = u32::from(mode.vsync_end);
            commit.mode.vtotal = u32::from(mode.vtotal);
            commit.mode.flags = mode.flags;
            fill_plane(&mut commit, crtc);
            submit_head(kms, &commit);
        }
        send_event(crtc);
    }
}

ops_table!(
    CrtcHelper,
    nv_rs_crtc_helper_funcs,
    drm_crtc_helper_funcs,
    atomic_enable = atomic_enable,
    atomic_disable = atomic_disable,
    atomic_flush = atomic_flush,
);

ops_table!(
    CrtcOps,
    nv_rs_crtc_funcs,
    drm_crtc_funcs,
    set_config = d::drm_atomic_helper_set_config,
    page_flip = d::drm_atomic_helper_page_flip,
    destroy = d::drm_crtc_cleanup,
    reset = d::drm_atomic_helper_crtc_reset,
    atomic_duplicate_state = d::drm_atomic_helper_crtc_duplicate_state,
    atomic_destroy_state = d::drm_atomic_helper_crtc_destroy_state,
    enable_vblank = enable_vblank,
    disable_vblank = disable_vblank,
);

const MAX_EDID_BYTES: usize = 2048;
const MAX_CONNECTORS: usize = 16;
const LINEAR: u64 = 0;
pub(super) const INVALID: u64 = (1 << 56) - 1;

fn connection_status(connected: u8) -> d::drm_connector_status {
    if connected != 0 {
        d::drm_connector_status_connector_status_connected
    } else {
        d::drm_connector_status_connector_status_disconnected
    }
}

struct Edid {
    bytes: *const u8,
    len: usize,
}

unsafe extern "C" fn read_edid(
    context: *mut c_void,
    output: *mut u8,
    block: u32,
    len: usize,
) -> i32 {
    const ENODATA: i32 = -(b::ENODATA as i32);
    unsafe {
        let source = &*context.cast::<Edid>();
        let offset = block as usize * 128;
        if offset > source.len || len > source.len - offset {
            return ENODATA;
        }
        ptr::copy_nonoverlapping(source.bytes.add(offset), output, len);
        0
    }
}

unsafe extern "C" fn connector_modes(connector: *mut d::drm_connector) -> i32 {
    unsafe {
        let dev = device((*connector).dev);
        let access = KmsAccess::enter(dev);
        let kms = access.as_ref().map_or(ptr::null_mut(), KmsAccess::get);
        let mut edid = ptr::null();
        if !kms.is_null() {
            let bytes =
                b::__kmalloc_noprof(MAX_EDID_BYTES, b::GFP_KERNEL | b::__GFP_ZERO).cast::<u8>();
            if !bytes.is_null() {
                let mut len = 0;
                let id = (*connector.cast::<Connector>()).info.dpy_id;
                let ret = (ops().get_edid)(kms, id, bytes, MAX_EDID_BYTES as u32, &mut len);
                if ret == 0 && (128..=MAX_EDID_BYTES).contains(&(len as usize)) {
                    let mut source = Edid {
                        bytes,
                        len: len as usize,
                    };
                    edid = d::drm_edid_read_custom(
                        connector,
                        Some(read_edid),
                        (&raw mut source).cast(),
                    );
                }
                b::kfree(bytes.cast());
            }
        }
        // Discard the previous probe's blob and audio capabilities even when
        // allocation failed or unplug closed the KMS access gate.
        d::drm_edid_connector_update(connector, edid);
        let mut count = 0;
        if !edid.is_null() {
            count = d::drm_edid_connector_add_modes(connector);
            d::drm_edid_free(edid);
        }
        if count == 0 {
            count = d::drm_add_modes_noedid(connector, 1920, 1080);
            d::drm_set_preferred_mode(connector, 1920, 1080);
        }
        count
    }
}

unsafe fn query_connectors(
    kms: *mut c_void,
    snapshot: &mut [d::nv_rs_kms_connector_info; MAX_CONNECTORS],
) -> (i32, usize) {
    if kms.is_null() {
        return (0, 0);
    }
    let mut count = 0;
    let status = unsafe {
        (ops().query_connectors)(
            kms,
            snapshot.as_mut_ptr(),
            snapshot.len() as u32,
            &mut count,
        )
    };
    (status, (count as usize).min(snapshot.len()))
}

unsafe extern "C" fn connector_detect(
    connector: *mut d::drm_connector,
    force: bool,
) -> d::drm_connector_status {
    unsafe {
        let private = connector.cast::<Connector>();
        let access = KmsAccess::enter(device((*connector).dev));
        let kms = access.as_ref().map_or(ptr::null_mut(), KmsAccess::get);
        if force && !kms.is_null() {
            // Query to a private buffer and publish the new status of this connector.
            let mut snapshot = [const { core::mem::zeroed() }; MAX_CONNECTORS];
            let (status, count) = query_connectors(kms, &mut snapshot);
            if status == 0 {
                let id = (*private).info.dpy_id;
                if let Some(actual) = snapshot[..count].iter().find(|item| item.dpy_id == id) {
                    (*private).info.connected = actual.connected;
                    (*private).info.possible_heads = actual.possible_heads;
                    (*private).encoder.possible_crtcs =
                        crtc_mask(device((*connector).dev), actual.possible_heads);
                    (*private).info.sor_index = actual.sor_index;
                    (*private).info.type_ = actual.type_;
                } else if count < MAX_CONNECTORS {
                    (*private).info.connected = 0;
                }
            }
        }
        connection_status((*private).info.connected)
    }
}

ops_table!(
    ConnectorHelper,
    nv_rs_conn_helper_funcs,
    drm_connector_helper_funcs,
    get_modes = connector_modes,
);

ops_table!(
    ConnectorOps,
    nv_rs_conn_funcs,
    drm_connector_funcs,
    detect = connector_detect,
    fill_modes = d::drm_helper_probe_single_connector_modes,
    destroy = d::drm_connector_cleanup,
    reset = d::drm_atomic_helper_connector_reset,
    atomic_duplicate_state = d::drm_atomic_helper_connector_duplicate_state,
    atomic_destroy_state = d::drm_atomic_helper_connector_destroy_state,
);

ops_table!(
    EncoderOps,
    nv_rs_encoder_funcs,
    drm_encoder_funcs,
    destroy = d::drm_encoder_cleanup,
);

fn connector_type(kms_type: u32) -> i32 {
    match kms_type {
        d::nv_rs_kms_connector_type_NV_RS_KMS_CONN_HDMI => b::DRM_MODE_CONNECTOR_HDMIA as i32,
        d::nv_rs_kms_connector_type_NV_RS_KMS_CONN_EDP => b::DRM_MODE_CONNECTOR_eDP as i32,
        d::nv_rs_kms_connector_type_NV_RS_KMS_CONN_DVI => b::DRM_MODE_CONNECTOR_DVID as i32,
        d::nv_rs_kms_connector_type_NV_RS_KMS_CONN_VGA => b::DRM_MODE_CONNECTOR_VGA as i32,
        _ => b::DRM_MODE_CONNECTOR_DisplayPort as i32,
    }
}

fn fill_modifiers(device: &mut Device) {
    let generation = u64::from(device.caps.page_kind_generation);
    let kind = u64::from(device.caps.generic_page_kind);
    let sector = u64::from(device.caps.sector_layout);
    let nvidia = u64::from(d::DRM_FORMAT_MOD_VENDOR_NVIDIA) << 56;
    if kind == 0 {
        device.modifiers[0] = LINEAR;
        device.modifiers[1] = INVALID;
        return;
    }
    for (height, modifier) in device.modifiers[..6].iter_mut().enumerate() {
        // DRM_FORMAT_MOD_NVIDIA_BLOCK_LINEAR_2D, without compression.
        *modifier = nvidia
            | 0x10
            | height as u64
            | ((kind & 0xff) << 12)
            | ((generation & 0x3) << 20)
            | ((sector & 0x1) << 22)
            | ((sector & 0x6) << 25);
    }
    device.modifiers[6] = LINEAR;
    device.modifiers[7] = INVALID;
}

const PRIMARY_FORMATS: [u32; 9] = [
    u32::from_le_bytes(*b"XR24"),
    u32::from_le_bytes(*b"AR24"),
    u32::from_le_bytes(*b"XB24"),
    u32::from_le_bytes(*b"AB24"),
    u32::from_le_bytes(*b"AB30"),
    u32::from_le_bytes(*b"XB30"),
    u32::from_le_bytes(*b"AB4H"),
    u32::from_le_bytes(*b"RG16"),
    u32::from_le_bytes(*b"XB4H"),
];
const CURSOR_FORMATS: [u32; 1] = [u32::from_le_bytes(*b"AR24")];

unsafe fn init_head(device: *mut Device, index: usize, order: usize) -> Result<(), i32> {
    unsafe {
        let dev = (*device).dev;
        let crtc = &raw mut (*device).crtcs[index];
        let primary = &raw mut (*device).primary_planes[index];
        let cursor = &raw mut (*device).cursor_planes[index];
        let mask = 1 << order;
        let ret = d::drm_universal_plane_init(
            dev,
            primary,
            mask,
            &raw const nv_rs_plane_funcs.0,
            PRIMARY_FORMATS.as_ptr(),
            PRIMARY_FORMATS.len() as u32,
            (*device).modifiers.as_ptr(),
            d::drm_plane_type_DRM_PLANE_TYPE_PRIMARY,
            ptr::null(),
        );
        if ret != 0 {
            return Err(ret);
        }
        (*primary).helper_private = &raw const nv_rs_plane_helper_funcs.0;
        d::drm_plane_create_blend_mode_property(primary, 1 << d::DRM_MODE_BLEND_PREMULTI);
        let ret = d::drm_universal_plane_init(
            dev,
            cursor,
            mask,
            &raw const nv_rs_plane_funcs.0,
            CURSOR_FORMATS.as_ptr(),
            CURSOR_FORMATS.len() as u32,
            ptr::null(),
            d::drm_plane_type_DRM_PLANE_TYPE_CURSOR,
            ptr::null(),
        );
        if ret != 0 {
            return Err(ret);
        }
        (*cursor).helper_private = &raw const nv_rs_plane_helper_funcs.0;
        d::drm_plane_create_blend_mode_property(cursor, 1 << d::DRM_MODE_BLEND_PREMULTI);
        (*crtc).head = index as u32;
        let ret = d::drm_crtc_init_with_planes(
            dev,
            &raw mut (*crtc).base,
            primary,
            cursor,
            &raw const nv_rs_crtc_funcs.0,
            ptr::null(),
        );
        if ret != 0 {
            return Err(ret);
        }
        (*crtc).base.helper_private = &raw const nv_rs_crtc_helper_funcs.0;
        Ok(())
    }
}

unsafe fn crtc_mask(device: *mut Device, heads: u32) -> u32 {
    let mut mask = 0;
    unsafe {
        for head in 0..(*device).heads {
            if heads == 0 || heads & (1 << head) != 0 {
                mask |= 1 << (*device).crtcs[head as usize].base.index;
            }
        }
    }
    mask
}

unsafe fn init_connector(
    device: *mut Device,
    index: usize,
    info: d::nv_rs_kms_connector_info,
) -> Result<(), i32> {
    unsafe {
        let dev = (*device).dev;
        let connector = &raw mut (*device).links[index];
        let encoder_type = if info.type_ == d::nv_rs_kms_connector_type_NV_RS_KMS_CONN_VGA {
            b::DRM_MODE_ENCODER_DAC
        } else {
            b::DRM_MODE_ENCODER_TMDS
        };
        (*connector).encoder.possible_crtcs = crtc_mask(device, info.possible_heads);
        let ret = d::drm_encoder_init(
            dev,
            &raw mut (*connector).encoder,
            &raw const nv_rs_encoder_funcs.0,
            encoder_type as i32,
            ptr::null(),
        );
        if ret != 0 {
            return Err(ret);
        }
        let ret = d::drm_connector_init(
            dev,
            &raw mut (*connector).base,
            &raw const nv_rs_conn_funcs.0,
            connector_type(info.type_),
        );
        if ret != 0 {
            return Err(ret);
        }
        (*connector).base.helper_private = &raw const nv_rs_conn_helper_funcs.0;
        (*connector).base.polled = d::DRM_CONNECTOR_POLL_HPD as u8;
        (*connector).base.status = connection_status(info.connected);
        (*connector).info = info;
        let ret = d::drm_connector_attach_encoder(
            &raw mut (*connector).base,
            &raw mut (*connector).encoder,
        );
        if ret != 0 {
            return Err(ret);
        }
        Ok(())
    }
}

#[allow(improper_ctypes)]
unsafe extern "C" {
    fn drm_atomic_helper_check(dev: *mut b::drm_device, state: *mut b::drm_atomic_commit) -> i32;
    fn drm_atomic_helper_commit(
        dev: *mut b::drm_device,
        state: *mut b::drm_atomic_commit,
        nonblock: bool,
    ) -> i32;
}

fn boot_topology_valid(active: u32, boot: u32, sides: u32, assigned: u32) -> bool {
    active == 0 || (assigned == boot && active & boot != 0 && active & !(boot | sides) == 0)
}

unsafe extern "C" fn check_topology(
    dev: *mut b::drm_device,
    raw: *mut b::drm_atomic_commit,
) -> i32 {
    unsafe {
        let rc = drm_atomic_helper_check(dev, raw);
        if rc != 0 {
            return rc;
        }
        let private = device(dev);
        let state = raw.cast::<d::drm_atomic_commit>();
        let heads = (*private).heads as usize;
        let links = &*(&raw const (*private).links);
        let Some(boot) = links
            .iter()
            .take((*private).connectors as usize)
            .find(|c| c.info.boot_head_mask != 0)
        else {
            return 0;
        };
        if !(0..heads).any(|i| {
            let crtc = &raw mut (*private).crtcs[i].base;
            new_crtc_state(state, crtc)
                .as_ref()
                .is_some_and(|s| s.mode_changed() || s.active_changed() || s.connectors_changed())
        }) {
            return 0;
        }
        let ctx = (*state).acquire_ctx;
        let rc = d::drm_modeset_lock((&raw mut (*dev).mode_config.connection_mutex).cast(), ctx);
        if rc != 0 {
            return rc;
        }
        if boot.info.connected == 0 {
            return 0;
        }
        let mut active = 0;
        for i in 0..heads {
            let crtc = &raw mut (*private).crtcs[i].base;
            let mut cs = new_crtc_state(state, crtc);
            if cs.is_null() {
                let rc = d::drm_modeset_lock(&raw mut (*crtc).mutex, ctx);
                if rc != 0 {
                    return rc;
                }
                cs = (*crtc).state;
            }
            if !cs.is_null() && (*cs).active {
                active |= 1 << i;
            }
        }
        let mut cs = boot.base.state;
        for i in 0..(*state).num_connector.max(0) as usize {
            let entry = &*(*state).connectors.add(i);
            if ptr::eq(entry.ptr, &boot.base) && !entry.new_state.is_null() {
                cs = entry.new_state;
                break;
            }
        }
        let assigned = if cs.is_null() || (*cs).crtc.is_null() {
            0
        } else {
            1 << (*(*cs).crtc.cast::<Crtc>()).head
        };
        let boot_mask = boot.info.boot_head_mask;
        let others = ((1u32 << heads) - 1) & !boot_mask;
        let rest = others & others.wrapping_sub(1);
        let sides = others ^ (rest & rest.wrapping_sub(1));
        if boot_topology_valid(active, boot_mask, sides, assigned) {
            0
        } else {
            -(b::EINVAL as i32)
        }
    }
}

// A nonblocking boot modeset can publish its new CRTC state before hardware
// programming completes. Wait outside the KMS lock without adding another flip.
unsafe extern "C" fn commit_topology(
    dev: *mut b::drm_device,
    raw: *mut b::drm_atomic_commit,
    nonblock: bool,
) -> i32 {
    unsafe {
        let private = device(dev);
        let state = raw.cast::<d::drm_atomic_commit>();
        let links = &*(&raw const (*private).links);
        let boot = links
            .iter()
            .take((*private).connectors as usize)
            .find(|c| c.info.boot_head_mask != 0 && c.info.connected != 0)
            .map_or(32, |c| c.info.boot_head_mask.trailing_zeros());
        if boot < (*private).heads {
            let crtc = &raw mut (*private).crtcs[boot as usize].base;
            if new_crtc_state(state, crtc).is_null()
                && (0..(*private).heads).any(|i| {
                    let side = &raw mut (*private).crtcs[i as usize].base;
                    new_crtc_state(state, side).as_ref().is_some_and(|s| {
                        s.active
                            && (s.mode_changed() || s.active_changed() || s.connectors_changed())
                    })
                })
            {
                let rc = d::drm_modeset_lock(&raw mut (*crtc).mutex, (*state).acquire_ctx);
                if rc != 0 {
                    return rc;
                }
                let cs = (*crtc).state;
                if !cs.is_null() && !(*cs).commit.is_null() {
                    let done = (&raw mut (*(*cs).commit).hw_done).cast();
                    if nonblock {
                        if !b::completion_done(done) {
                            return -(b::EBUSY as i32);
                        }
                    } else {
                        let rc =
                            b::wait_for_completion_interruptible_timeout(done, (10 * b::HZ) as _);
                        if rc == 0 {
                            return -(b::ETIMEDOUT as i32);
                        }
                        if rc < 0 {
                            return rc as i32;
                        }
                    }
                }
            }
        }
        (*private).master.record_commit();
        // Full cursor commits must wait for flip completion before retiring buffers.
        if !(*state).async_update() {
            (*state).set_legacy_cursor_update(false);
        }
        drm_atomic_helper_commit(dev, raw, nonblock)
    }
}

struct ModeConfigFuncs(b::drm_mode_config_funcs);

// Linux only reads the mode configuration callback table.
unsafe impl Sync for ModeConfigFuncs {}

static MODE_CONFIG_FUNCS: ModeConfigFuncs = ModeConfigFuncs(b::drm_mode_config_funcs {
    fb_create: Some(gem::framebuffer::nv_rs_fb_create),
    atomic_check: Some(check_topology),
    atomic_commit: Some(commit_topology),
    ..unsafe { core::mem::zeroed() }
});

unsafe fn init_objects(device: *mut Device) -> Result<(), i32> {
    unsafe {
        let dev = (*device).dev;
        let config = &raw mut (*dev).mode_config;
        (*config).min_width = 1;
        (*config).min_height = 1;
        (*config).max_width = 16384;
        (*config).max_height = 16384;
        (*config).cursor_width = 256;
        (*config).cursor_height = 256;
        (*config).preferred_depth = 24;
        (*config).funcs = &raw const MODE_CONFIG_FUNCS.0;
        fill_modifiers(&mut *device);
        let heads = u32::from((*device).caps.max_heads);
        let heads = if (1..=4).contains(&heads) { heads } else { 1 };
        (*device).heads = heads;
        let mut snapshot = [const { core::mem::zeroed() }; MAX_CONNECTORS];
        let (_, count) = query_connectors((*device).kms, &mut snapshot);
        let boot = snapshot[..count]
            .iter()
            .find_map(|info| {
                let head = info.boot_head_mask.trailing_zeros();
                (head < heads).then_some(head)
            })
            .unwrap_or(0);
        // Atomic helpers flush in registration order. Keep all arrays indexed by hardware head.
        for order in 0..heads {
            let head = if order == 0 {
                boot
            } else if order <= boot {
                order - 1
            } else {
                order
            };
            init_head(device, head as usize, order as usize)?;
        }
        let ret = d::drm_vblank_init(dev, heads);
        if ret != 0 {
            return Err(ret);
        }
        for (index, info) in snapshot.into_iter().take(count).enumerate() {
            init_connector(device, index, info)?;
        }
        (*device).connectors = count as u32;

        b::drm_mode_config_reset(dev);
        let lock = &raw mut (*config).mutex;
        b::mutex_lock(lock);
        for index in 0..count {
            d::drm_helper_probe_single_connector_modes(
                &raw mut (*device).links[index].base,
                (*config).max_width,
                (*config).max_height,
            );
        }
        b::mutex_unlock(lock);
        Ok(())
    }
}

unsafe extern "C" fn finish_polling(dev: *mut b::drm_device, _: *mut c_void) {
    unsafe { d::drm_kms_helper_poll_fini(dev) };
}

pub(super) unsafe fn setup_kms_objects(device: *mut Device) -> i32 {
    unsafe {
        let ret = b::drmm_mode_config_init((*device).dev);
        if ret != 0 {
            return ret;
        }
        if let Err(error) = init_objects(device) {
            return error;
        }
        let dev = (*device).dev;
        d::drm_kms_helper_poll_init(dev);
        d::__drmm_add_action_or_reset(
            dev,
            Some(finish_polling),
            ptr::null_mut(),
            c"nv_rs_drm_poll".as_ptr().cast(),
        )
    }
}

const ENOENT: i32 = -(b::ENOENT as i32);
const EIO: i32 = -(b::EIO as i32);
const EINVAL: i32 = -(b::EINVAL as i32);
const EOPNOTSUPP: i32 = -(b::EOPNOTSUPP as i32);

#[repr(C)]
struct LegacyCrc {
    crtc_id: u32,
    crc: u32,
}

#[repr(C)]
struct CrcEntry {
    value: u32,
    supported: u8,
    pad0: u8,
    pad1: u16,
}

#[repr(C)]
struct Crc {
    crtc_id: u32,
    crc: [CrcEntry; 3],
}

#[repr(C)]
struct DisplayForConnector {
    connector: u32,
    display: u32,
}

#[repr(C)]
struct ConnectorForDisplay {
    display: u32,
    connector: u32,
}

#[repr(C)]
struct Grant {
    fd: i32,
    display: u32,
    kind: u32,
}

#[repr(C)]
struct Revoke {
    display: u32,
    kind: u32,
}

pub(super) unsafe fn kms_for_ioctls(dev: *mut b::drm_device) -> Result<*mut c_void, i32> {
    unsafe {
        let kms = (*device(dev)).kms;
        if !crate::nv_rs_drm_modeset_enabled() || kms.is_null() {
            Err(EOPNOTSUPP)
        } else {
            Ok(kms)
        }
    }
}

unsafe fn crtc_crc(
    dev: *mut b::drm_device,
    file: *mut b::drm_file,
    crtc_id: u32,
) -> Result<[u32; 3], i32> {
    use gem::DeviceAccess;
    unsafe {
        let _access = DeviceAccess::enter(dev)?;
        let kms = kms_for_ioctls(dev)?;
        let object = d::drm_mode_object_find(dev, file, crtc_id, b::DRM_MODE_OBJECT_CRTC);
        if object.is_null() {
            return Err(ENOENT);
        }
        let crtc = object
            .byte_sub(core::mem::offset_of!(d::drm_crtc, base))
            .cast::<Crtc>();
        let (mut comp, mut raster, mut output) = (0, 0, 0);
        let ret = (ops().get_crc32)(kms, (*crtc).head, &mut comp, &mut raster, &mut output);
        d::drm_mode_object_put(object);
        if ret == 0 {
            Ok([comp, raster, output])
        } else {
            Err(EIO)
        }
    }
}

pub(super) unsafe extern "C" fn nv_rs_ioctl_get_crtc_crc32(
    dev: *mut b::drm_device,
    data: *mut c_void,
    file: *mut b::drm_file,
) -> i32 {
    unsafe {
        let out = &mut *data.cast::<LegacyCrc>();
        match crtc_crc(dev, file, out.crtc_id) {
            Ok(crc) => {
                out.crc = crc[0];
                0
            }
            Err(ret) => ret,
        }
    }
}

pub(super) unsafe extern "C" fn nv_rs_ioctl_get_crtc_crc32_v2(
    dev: *mut b::drm_device,
    data: *mut c_void,
    file: *mut b::drm_file,
) -> i32 {
    unsafe {
        let out = &mut *data.cast::<Crc>();
        match crtc_crc(dev, file, out.crtc_id) {
            Ok(crc) => {
                out.crc = crc.map(|value| CrcEntry {
                    value,
                    supported: 1,
                    pad0: 0,
                    pad1: 0,
                });
                0
            }
            Err(ret) => ret,
        }
    }
}

pub(super) unsafe extern "C" fn nv_rs_ioctl_get_dpy_for_conn(
    dev: *mut b::drm_device,
    data: *mut c_void,
    file: *mut b::drm_file,
) -> i32 {
    unsafe {
        let _access = match gem::DeviceAccess::enter(dev) {
            Ok(access) => access,
            Err(ret) => return ret,
        };
        if kms_for_ioctls(dev).is_err() {
            return EOPNOTSUPP;
        }
        let request = &mut *data.cast::<DisplayForConnector>();
        let object =
            d::drm_mode_object_find(dev, file, request.connector, b::DRM_MODE_OBJECT_CONNECTOR);
        if object.is_null() {
            return EINVAL;
        }
        let connector = object
            .byte_sub(core::mem::offset_of!(d::drm_connector, base))
            .cast::<Connector>();
        request.display = (*connector).info.dpy_id;
        d::drm_mode_object_put(object);
        0
    }
}

pub(super) unsafe extern "C" fn nv_rs_ioctl_get_conn_for_dpy(
    dev: *mut b::drm_device,
    data: *mut c_void,
    _file: *mut b::drm_file,
) -> i32 {
    unsafe {
        let _access = match gem::DeviceAccess::enter(dev) {
            Ok(access) => access,
            Err(ret) => return ret,
        };
        if kms_for_ioctls(dev).is_err() {
            return EOPNOTSUPP;
        }
        let request = &mut *data.cast::<ConnectorForDisplay>();
        let mut iter = core::mem::MaybeUninit::uninit();
        d::drm_connector_list_iter_begin(dev, iter.as_mut_ptr());
        let ret = loop {
            let connector = d::drm_connector_list_iter_next(iter.as_mut_ptr());
            if connector.is_null() {
                break EINVAL;
            }
            if (*connector.cast::<Connector>()).info.dpy_id == request.display {
                request.connector = (*connector).base.id;
                break 0;
            }
        };
        d::drm_connector_list_iter_end(iter.as_mut_ptr());
        ret
    }
}

pub(super) unsafe extern "C" fn nv_rs_ioctl_grant_permissions(
    dev: *mut b::drm_device,
    data: *mut c_void,
    file: *mut b::drm_file,
) -> i32 {
    unsafe {
        let _access = match gem::DeviceAccess::enter(dev) {
            Ok(access) => access,
            Err(ret) => return ret,
        };
        let kms = match kms_for_ioctls(dev) {
            Ok(kms) => kms,
            Err(ret) => return ret,
        };
        let request = &*data.cast::<Grant>();
        (ops().grant_permissions)(
            kms,
            (*file).driver_priv as u64,
            request.fd,
            request.display,
            request.kind,
        )
    }
}

pub(super) unsafe extern "C" fn nv_rs_ioctl_revoke_permissions(
    dev: *mut b::drm_device,
    data: *mut c_void,
    file: *mut b::drm_file,
) -> i32 {
    unsafe {
        let _access = match gem::DeviceAccess::enter(dev) {
            Ok(access) => access,
            Err(ret) => return ret,
        };
        let kms = match kms_for_ioctls(dev) {
            Ok(kms) => kms,
            Err(ret) => return ret,
        };
        let request = &*data.cast::<Revoke>();
        (ops().revoke_permissions)(
            kms,
            (*file).driver_priv as u64,
            request.display,
            request.kind,
        )
    }
}
