// SPDX-License-Identifier: MIT

//! DRM plane and CRTC state checks, head commits, and vblank events.

use core::ffi::c_void;
use core::ptr;
use kernel::bindings as b;

use crate::{drm_ext as d, gem, ops};

#[repr(C)]
struct Crtc {
    base: d::drm_crtc,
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
    link: b::list_head,
    pub(super) dev: *mut b::drm_device,
    pci: *mut b::pci_dev,
    platform: *mut b::platform_device,
    pub(super) kms: *mut c_void,
    caps: d::nv_rs_kms_gpu_caps,
    gpu_id: u32,
    heads: u32,
    connectors: u32,
    mode_config_inited: bool,
    modifiers: [u64; 8],
    crtcs: [Crtc; 4],
    primary_planes: [d::drm_plane; 4],
    cursor_planes: [d::drm_plane; 4],
    links: [Connector; 16],
}

unsafe fn device(dev: *mut b::drm_device) -> *mut Device {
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
    const LINEAR: u64 = 0;
    const INVALID: u64 = (1 << 56) - 1;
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
        let kms = (*device((*crtc).dev)).kms;
        if kms.is_null() {
            return 0;
        }
        (ops().enable_vblank)(kms, (*crtc.cast::<Crtc>()).head)
    }
}

unsafe extern "C" fn disable_vblank(crtc: *mut d::drm_crtc) {
    unsafe {
        let kms = (*device((*crtc).dev)).kms;
        if !kms.is_null() {
            (ops().disable_vblank)(kms, (*crtc.cast::<Crtc>()).head);
        }
    }
}

unsafe extern "C" fn atomic_enable(crtc: *mut d::drm_crtc, _: *mut d::drm_atomic_commit) {
    unsafe { d::drm_crtc_vblank_on(crtc) };
}

unsafe extern "C" fn atomic_disable(crtc: *mut d::drm_crtc, _: *mut d::drm_atomic_commit) {
    unsafe {
        d::drm_crtc_vblank_off(crtc);
        let kms = (*device((*crtc).dev)).kms;
        if !kms.is_null() {
            let mut commit: d::nv_rs_kms_head_commit = core::mem::zeroed();
            commit.head = (*crtc.cast::<Crtc>()).head;
            (ops().commit_head)(kms, &raw const commit);
        }
    }
}

unsafe fn fill_plane(commit: &mut d::nv_rs_kms_head_commit, crtc: *mut d::drm_crtc) {
    unsafe {
        if let Some(primary) = (*crtc).primary.as_ref() {
            if let Some(state) = primary.state.as_ref() {
                if let Some(fb) = state.fb.as_ref() {
                    commit.fb_width = fb.width;
                    commit.fb_height = fb.height;
                    commit.fb_pitch = fb.pitches[0];
                    commit.fb_format = fb.format.as_ref().map_or(0, |format| format.format);
                    commit.fb_modifier = fb.modifier;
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
        let kms = (*dev).kms;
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
            (ops().commit_head)(kms, &raw const commit);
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
