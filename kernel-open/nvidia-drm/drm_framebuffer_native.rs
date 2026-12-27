// SPDX-License-Identifier: MIT

//! Framebuffer plane limits and GEM reference ownership.

use super::{b, err_ptr, put_object, size_of, Gem, GemRef, DMABUF, EINVAL, ENOMEM};
use crate::drm_ext as drm;

#[repr(C)]
struct Framebuffer {
    base: drm::drm_framebuffer,
    gem: *mut Gem,
    has_unscannable_import: bool,
    imported_cursor: bool,
    has_window: bool,
}

pub(crate) unsafe fn unscannable(fb: *mut drm::drm_framebuffer, cursor: bool) -> bool {
    let fb = unsafe { &*fb.cast::<Framebuffer>() };
    fb.has_unscannable_import || (cursor && fb.imported_cursor)
}

// NVDisplay reads an entire square cursor, and a 32x32 image still
// occupies 32 rows of 256 bytes. Devices without windows only limit size.
fn cursor_fits(window: bool, width: u32, height: u32, bytes: usize, w: u32, h: u32) -> bool {
    w <= 256 && h <= 256 && (!window || (matches!(width, 32 | 64 | 128 | 256)
        && width == height && width == w && width == h
        && bytes >= if width == 32 { 8192 } else { (width * width * 4) as usize }))
}

pub(crate) unsafe fn cursor_valid(fb: *mut drm::drm_framebuffer, w: u32, h: u32) -> bool {
    // SAFETY: The atomic plane state pins the framebuffer and its first GEM.
    unsafe {
        let fb = &*fb.cast::<Framebuffer>();
        cursor_fits(fb.has_window, fb.base.width, fb.base.height, (*fb.gem).base.size, w, h)
    }
}

// Before C97E a window needs a context DMA, which imports lack.
// Headless devices have no window and retain the registration-only path.
fn supports_import(kind: u32, window: Option<u32>, cursor: bool) -> bool {
    kind == super::NVKMS || window.is_none()
        || (!cursor && kind == DMABUF && window.is_some_and(|class| class >= 0xc97e))
}

struct FramebufferFuncs(drm::drm_framebuffer_funcs);

// The table is immutable after construction and only contains callbacks.
unsafe impl Sync for FramebufferFuncs {}

static FRAMEBUFFER_FUNCS: FramebufferFuncs = FramebufferFuncs(drm::drm_framebuffer_funcs {
    destroy: Some(destroy),
    create_handle: Some(create_handle),
    ..unsafe { core::mem::zeroed() }
});

unsafe extern "C" fn destroy(fb: *mut drm::drm_framebuffer) {
    unsafe {
        for object in (*fb).obj {
            if !object.is_null() {
                put_object(object);
            }
        }
        drm::drm_framebuffer_cleanup(fb);
        b::kfree(fb.cast());
    }
}

unsafe extern "C" fn create_handle(
    fb: *mut drm::drm_framebuffer,
    file: *mut b::drm_file,
    handle: *mut u32,
) -> i32 {
    unsafe {
        let gem = (*fb.cast::<Framebuffer>()).gem;
        if gem.is_null() {
            return EINVAL;
        }
        b::drm_gem_handle_create(file, gem.cast(), handle)
    }
}

unsafe fn check_plane(gem: *mut Gem, required: u64) -> Result<bool, i32> {
    unsafe {
        if required > (*gem).base.size as u64 {
            return Err(EINVAL);
        }
        if (*gem).kind == DMABUF {
            // A valid multi-segment import can be a framebuffer, but the
            // current scanout path accepts only one DMA base for each plane.
            let table = (*gem).import_sgt;
            if table.is_null() || (*table).nents == 0 {
                return Err(EINVAL);
            }
            let segment = (*table).sgl;
            if segment.is_null()
                || ((*table).nents == 1 && u64::from((*segment).dma_length) < required)
            {
                return Err(EINVAL);
            }
            return Ok((*table).nents != 1);
        }
        Ok(false)
    }
}

pub(crate) fn pitch_aligned(pitch: u32) -> bool {
    pitch >= 64 && pitch & 63 == 0
}

// SET_PLANAR_STORAGE.PITCH stores 13 bits in 64-byte units. Virtual
// scanout never emits a Window descriptor and has no such upper bound.
fn primary_pitch_fits(pitch: u32, window: bool) -> bool {
    pitch_aligned(pitch) && (!window || pitch <= (0x1fff << 6))
}

/// The atomic plane state pins this driver's framebuffer for the call.
pub(crate) unsafe fn primary_pitch_valid(fb: *mut drm::drm_framebuffer) -> bool {
    let fb = unsafe { &*fb.cast::<Framebuffer>() };
    primary_pitch_fits(fb.base.pitches[0], fb.has_window)
}

fn accepts_pitches(scannable: bool, explicit: bool, modifier: u64, pitches: &[u32]) -> bool {
    let block_linear = explicit && modifier >> 56 == 3 && modifier & 0x10 != 0;
    !scannable || !block_linear || pitches.iter().copied().all(pitch_aligned)
}

unsafe fn framebuffer(
    dev: *mut b::drm_device,
    file: *mut b::drm_file,
    info: *const b::drm_format_info,
    mode: *const b::drm_mode_fb_cmd2,
) -> Result<*mut drm::drm_framebuffer, i32> {
    unsafe {
        let info = info.cast::<drm::drm_format_info>().as_ref().ok_or(EINVAL)?;
        let mode = &*mode;
        let mut gems: [Option<GemRef>; 4] = core::array::from_fn(|_| None);
        let device = super::super::atomic::device(dev);
        let caps = &(*device).caps;
        let window = (caps.display_present != 0 && caps.window_channel_class != 0)
            .then_some(caps.window_channel_class);
        let mut has_unscannable_import = false;
        let planes = usize::from(info.num_planes);
        if planes == 0 || planes > gems.len() || mode.width == 0 || mode.height == 0 {
            return Err(EINVAL);
        }
        let has_modifier = mode.flags & drm::DRM_MODE_FB_MODIFIERS != 0;
        if has_modifier {
            let modifier = mode.modifier[0];
            let device = &*crate::atomic::device(dev);
            if !device.supports_fb_modifier(modifier) {
                return Err(EINVAL);
            }
        }
        for (plane, slot) in gems.iter_mut().take(planes).enumerate() {
            let width = if plane == 0 {
                mode.width
            } else {
                mode.width.checked_div(u32::from(info.hsub)).ok_or(EINVAL)?
            };
            let height = if plane == 0 {
                mode.height
            } else {
                mode.height
                    .checked_div(u32::from(info.vsub))
                    .ok_or(EINVAL)?
            };
            if width == 0 || height == 0 {
                return Err(EINVAL);
            }
            let min_pitch = drm::drm_format_info_min_pitch(info, plane as i32, width);
            let pitch = u64::from(mode.pitches[plane]);
            if min_pitch == 0 || pitch < min_pitch {
                return Err(EINVAL);
            }
            let gem = GemRef::lookup(file, mode.handles[plane])?;
            let minimum = u64::from(height - 1)
                .checked_mul(pitch)
                .and_then(|size| size.checked_add(min_pitch))
                .and_then(|size| size.checked_add(u64::from(mode.offsets[plane])))
                .ok_or(EINVAL)?;
            has_unscannable_import |= check_plane(gem.0, minimum)?
                || !supports_import((*gem.0).kind, window, false);
            *slot = Some(gem);
        }

        if !accepts_pitches(!has_unscannable_import, has_modifier, mode.modifier[0], &mode.pitches[..planes]) {
            return Err(EINVAL);
        }
        let wrapper = b::__kmalloc_noprof(size_of::<Framebuffer>(), b::GFP_KERNEL | b::__GFP_ZERO)
            .cast::<Framebuffer>();
        if wrapper.is_null() {
            return Err(ENOMEM);
        }
        let base = &raw mut (*wrapper).base;
        for (plane, gem) in gems.iter().flatten().enumerate() {
            (*base).obj[plane] = gem.0.cast();
        }
        (*wrapper).gem = (*base).obj[0].cast();
        (*wrapper).has_unscannable_import = has_unscannable_import;
        (*wrapper).has_window = window.is_some();
        (*wrapper).imported_cursor = !supports_import((*(*wrapper).gem).kind, window, true);
        drm::drm_helper_mode_fill_fb_struct(dev, base, info, mode);
        let ret = drm::drm_framebuffer_init(dev, base, &raw const FRAMEBUFFER_FUNCS.0);
        if ret != 0 {
            b::kfree(wrapper.cast());
            return Err(ret);
        }
        for gem in gems.into_iter().flatten() {
            core::mem::forget(gem);
        }
        Ok(base)
    }
}

pub(crate) unsafe extern "C" fn nv_rs_fb_create(
    dev: *mut b::drm_device,
    file: *mut b::drm_file,
    info: *const b::drm_format_info,
    mode: *const b::drm_mode_fb_cmd2,
) -> *mut b::drm_framebuffer {
    match unsafe { framebuffer(dev, file, info, mode) } {
        Ok(fb) => fb.cast(),
        Err(ret) => err_ptr(ret),
    }
}
