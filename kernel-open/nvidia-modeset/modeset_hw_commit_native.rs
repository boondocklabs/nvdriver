// SPDX-License-Identifier: MIT

//! NvDisplay modeset packet and cursor programming.

use core::ffi::c_void;
use kernel::bindings;

#[path = "modeset_audio.rs"]
mod audio;
#[path = "modeset_crc_native.rs"]
mod completion;
#[path = "modeset_dp.rs"]
mod dp;
#[path = "modeset_dp_power.rs"]
mod dp_power;
#[path = "modeset_hda.rs"]
mod hda;
#[path = "hdmi_sink.rs"]
mod hdmi_sink;
#[path = "modeset_hdmi.rs"]
mod hdmi;
#[path = "modeset_pushbuffer_native.rs"]
mod pushbuffer;
#[path = "modeset_route.rs"]
mod route;
#[path = "modeset_display_session_native.rs"]
mod session;
use pushbuffer::*;
#[path = "modeset_backend_native.rs"]
mod backend;
#[path = "modeset_memory_native.rs"]
mod memory;
use memory::Memory;
pub(crate) use session::Display;
use session::Dma;

#[cfg(nv_rs_modeset_unified)]
pub(crate) use crate::crc;
#[cfg(not(nv_rs_modeset_unified))]
#[path = "../../src/nvidia/src/nvkms/crc.rs"]
pub(crate) mod crc;

const CORE_UPDATE: u32 = 0x0200;
const CORE_SOR_SET_CTRL_BASE: u32 = 0x0300;
const CORE_WIN_SET_CTRL_BASE: u32 = 0x1000;
const CORE_WIN_FMT_BOUNDS_OFF: u32 = 0x0004;
const CORE_WIN_MAX_SCALE_OFF: u32 = 0x000c;
const CORE_WIN_ROTATED_FMT_BOUNDS_OFF: u32 = 0x0008;
const CORE_WIN_USAGE_BOUNDS_OFF: u32 = 0x0010;
const CORE_HEAD_BASE: u32 = 0x2000;
const HEAD_SET_CONTROL_OR: u32 = 0x0004;
const HEAD_SET_CONTROL: u32 = 0x0008;
const HEAD_SET_PCLK_FREQ: u32 = 0x000c;
const HEAD_SET_OUTPUT_SCALER: u32 = 0x0014;
const HEAD_SET_PCLK_CFG: u32 = 0x001c;
const HEAD_SET_DISPLAY_ID0: u32 = 0x0020;
const HEAD_SET_PCLK_MAX: u32 = 0x0028;
const HEAD_SET_MAX_OUT_SCALE: u32 = 0x002c;
const HEAD_SET_USAGE_BOUNDS: u32 = 0x0030;
const HEAD_SET_VP_POINT_IN: u32 = 0x0048;
const HEAD_SET_VP_SIZE_IN: u32 = 0x004c;
const HEAD_SET_VP_SIZE_OUT: u32 = 0x0058;
const HEAD_SET_VP_OUT_ADJUST: u32 = 0x005c;
const HEAD_SET_RASTER_SIZE: u32 = 0x0064;
const HEAD_SET_RASTER_SYNC: u32 = 0x0068;
const HEAD_SET_RASTER_BLK_END: u32 = 0x006c;
const HEAD_SET_RASTER_BLK_ST: u32 = 0x0070;
const HEAD_SET_CTX_CURSOR0: u32 = 0x0088;
const HEAD_SET_CTX_CURSOR1: u32 = 0x008c;
const HEAD_SET_OFF_CURSOR0: u32 = 0x0090;
const HEAD_SET_OFF_CURSOR1: u32 = 0x0094;
const HEAD_SET_STORAGE_CURSOR: u32 = 0x0098;
const HEAD_SET_CTRL_CURSOR: u32 = 0x009c;
const HEAD_SET_CTRL_CURSOR_COMP: u32 = 0x00a0;
const HEAD_SET_CUR_ADDR_HI: u32 = 0x0170;
const HEAD_SET_CUR_ADDR_LO: u32 = 0x0178;
const SCALE_FACTOR_1X: u32 = 0x0400_0400;
const HEAD_SET_HBLANK_DELAY: u32 = 0x0364;
const HEAD_SET_MIN_FRAME_IDLE: u32 = 0x0218;
const WIN_UPDATE: u32 = 0x0200;
const WIN_SET_SIZE: u32 = 0x0224;
const WIN_SET_STORAGE: u32 = 0x0228;
const WIN_SET_PARAMS: u32 = 0x022c;
const WIN_SET_PLANAR_STRG0: u32 = 0x0230;
const WIN_SET_CTX_DMA_ISO0: u32 = 0x0240;
const WIN_SET_OFFSET_ISO0: u32 = 0x0260;
const WIN_SET_POINT_IN0: u32 = 0x0290;
const WIN_SET_CROPPED_SIZE_IN: u32 = 0x0298;
const WIN_SET_SIZE_OUT: u32 = 0x02a4;
const WIN_SET_CONTROL: u32 = 0x0308;
const WIN_SET_SURF_HI_ISO0: u32 = 0x0658;
const WIN_SET_SURF_LO_ISO0: u32 = 0x0670;

pub(super) const CHANNEL_STRIDE: usize = 0x1000;
const HDMI: u32 = 2;
const EDP: u32 = 3;
const DP: u32 = 1;

#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Mode {
    pixel_clock_khz: u32,
    hdisplay: u32,
    hsync_start: u32,
    hsync_end: u32,
    htotal: u32,
    vdisplay: u32,
    vsync_start: u32,
    vsync_end: u32,
    vtotal: u32,
    flags: u32,
}

#[repr(C)]
struct Commit {
    head: u32,
    display: u32,
    connector_type: u32,
    sor_index: u32,
    enable: u8,
    tearing: u8,
    pad: [u8; 2],
    mode: Mode,
    primary_mem: *const Memory,
    primary_dma_addr: u64,
    fb_width: u32,
    fb_height: u32,
    fb_pitch: u32,
    fb_format: u32,
    fb_modifier: u64,
    fb_offset: u32,
    src_x: u32,
    src_y: u32,
    src_w: u32,
    src_h: u32,
    cursor_mem: *const Memory,
    cursor_x: i32,
    cursor_y: i32,
    cursor_w: u32,
    cursor_h: u32,
    audio_eld: [u8; 96],
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct CursorState {
    handle: u32,
    address: u64,
    width: u32,
}

#[derive(Clone, Copy, Default)]
struct HeadState {
    pub(crate) active: bool,
    detach_pending: bool,
    sor: Option<u32>,
    display: u32,
    mode: Mode,
    deep_color: bool,
    dp_link: bool,
    // Last submitted window update. Disabling the head alone does not alter it.
    window_off: bool,
    pending_off: Option<u32>,
    cursor: CursorState,
    lut_sequence: u32,
}

const EBUSY: i32 = -(bindings::EBUSY as i32);
const EOPNOTSUPP: i32 = -(bindings::EOPNOTSUPP as i32);
const EIO: i32 = -(bindings::EIO as i32);

struct Stream<'a> {
    control: *mut c_void,
    buffer: &'a Dma,
    put: &'a mut u32,
}

impl Stream<'_> {
    fn reserve(&mut self, bytes: u32) -> bool {
        unsafe { nvdisp_pb_make_room(self.control, self.buffer, self.put, bytes) }
    }
    fn emit(&mut self, methods: &[(u32, u32)]) {
        for &(offset, value) in methods {
            unsafe { nvdisp_pb_push1(self.buffer, self.put, offset, value) };
        }
    }
    fn kickoff(&self) {
        unsafe { nvdisp_pb_kickoff(self.control, *self.put) };
    }
}

impl Display {
    fn core_read(&self, offset: u32) -> u32 {
        // Only used with the mapped display aperture and bounded core offsets.
        unsafe { bindings::readl(self.bar.wrapping_byte_add(offset as usize)) }
    }

    // Re-read every owner just before blanking. Never detach a guessed SOR.
    fn detach_firmware(
        &self,
        commit: &Commit,
        state: &mut HeadState,
        hb: u32,
    ) -> Result<Option<[(u32, u32); 4]>, i32> {
        let route = self.route;
        if route.id == 0
            || commit.display != route.id
            || commit.head != route.head
            || commit.connector_type != DP
            || (state.display != 0 && !state.detach_pending)
        {
            return Ok(None);
        }
        let sor = CORE_SOR_SET_CTRL_BASE + route.sor * 0x20;
        let window = CORE_WIN_SET_CTRL_BASE + commit.head * 0x80;
        let saved = [
            sor,
            window,
            hb + HEAD_SET_CTRL_CURSOR,
            hb + HEAD_SET_DISPLAY_ID0,
        ]
        .map(|reg| (reg, self.core_read(reg)));
        if saved[0].1 & 255 == 0 {
            state.detach_pending = false;
            return Ok(None);
        }
        if !route::matches(saved[0].1, commit.head)
            || saved[1].1 & 15 != commit.head
            || (saved[3].1 != 0 && saved[3].1 != commit.display)
        {
            return Err(EBUSY);
        }
        let mut stream = Stream {
            control: self.bar,
            buffer: &self.core_pb,
            put: unsafe { &mut *self.core_put.get() },
        };
        if !stream.reserve(800) {
            return Err(EBUSY);
        }
        state.detach_pending = true;
        state.display = route.id;
        state.sor = Some(route.sor);
        stream.emit(&[
            (sor, 0),
            (window, 15),
            (hb + HEAD_SET_CTRL_CURSOR, 0xcf),
            (hb + HEAD_SET_DISPLAY_ID0, 0),
            (0x218, 0),
            (0x21c, 0),
            (CORE_UPDATE, 0),
        ]);
        stream.kickoff();
        if !wait_idle(self.bar, *stream.put) {
            return Err(EBUSY);
        }
        // GET reaching PUT confirms consumption, not physical link quiescence.
        unsafe { bindings::msleep(40) };
        Ok(Some(saved))
    }

    fn restore_firmware(&self, saved: [(u32, u32); 4]) {
        let mut stream = Stream {
            control: self.bar,
            buffer: &self.core_pb,
            put: unsafe { &mut *self.core_put.get() },
        };
        if stream.reserve(64) {
            stream.emit(&saved);
            stream.emit(&[(0x218, 0), (0x21c, 0), (CORE_UPDATE, 0)]);
            stream.kickoff();
            let _ = wait_idle(self.bar, *stream.put);
        }
    }

    pub(super) fn initialise_c57d_core(&self, context: u32) -> bool {
        let mut stream = Stream {
            control: self.bar,
            buffer: &self.core_pb,
            put: unsafe { &mut *self.core_put.get() },
        };
        if !stream.reserve(200) {
            return false;
        }
        stream.emit(&[(0x0208, context)]);
        for window in 0..8 {
            let base = CORE_WIN_SET_CTRL_BASE + window * 0x80;
            stream.emit(&[
                (base + CORE_WIN_FMT_BOUNDS_OFF, 0xf),
                (base + CORE_WIN_ROTATED_FMT_BOUNDS_OFF, 0),
                (base + CORE_WIN_USAGE_BOUNDS_OFF, 0x0011_7fff),
            ]);
        }
        stream.kickoff();
        wait_idle(stream.control, *stream.put)
    }
}

fn dimensions(width: u32, height: u32) -> u32 {
    ((height & 0x7fff) << 16) | (width & 0x7fff)
}

fn window_stream(display: &Display, index: usize) -> Option<Stream<'_>> {
    if !display.win_ready[index] {
        return None;
    }
    let buffer = &display.win_pb[index];
    if buffer.cpu.is_null() {
        return None;
    }
    // The caller holds the KMS mutex for every pushbuffer update.
    let put = unsafe { &mut (*display.win_put.get())[index] };
    let control = display.window_control(index);
    Some(Stream {
        control,
        buffer,
        put,
    })
}

fn source_rect(commit: &Commit) -> Result<(u32, u32), i32> {
    let (x, y) = (commit.src_x, commit.src_y);
    let w = if commit.src_w == 0 { commit.fb_width } else { commit.src_w };
    let h = if commit.src_h == 0 { commit.fb_height } else { commit.src_h };
    if commit.fb_width > 0xffff || commit.fb_height > 0xffff
        || x > 0xffff || y > 0xffff || !(1..=0x7fff).contains(&w) || !(1..=0x7fff).contains(&h)
        || x + w > commit.fb_width || y + h > commit.fb_height
    {
        return Err(-22);
    }
    Ok(((y << 16) | x, dimensions(w, h)))
}

// C9 and later encode a physical address directly. VRAM offset zero
// is valid, while a zero DMA address cannot describe a system surface.
fn window_address(class: u32, memory: Option<&Memory>, dma: u64, offset: u32) -> Result<Option<u64>, i32> {
    let vidmem = memory.filter(|mem| mem.is_vidmem != 0);
    if class >= 0xc97e && vidmem.is_some_and(|mem| !mem.vram_resolved) {
        return Err(EIO);
    }
    let address = vidmem.map_or(dma, |mem| mem.vram_offset)
        .checked_add(u64::from(offset)).ok_or(-22)?;
    Ok((class < 0xc97e || vidmem.is_some() || address != 0).then_some(address))
}

fn validate_surface(display: &Display, commit: &Commit) -> Result<(), i32> {
    let class = display.caps.window_channel_class;
    let limit = if class == 0xc37e { 0x7fff } else { 0xffff };
    let bytes = match &commit.fb_format.to_le_bytes() {
        b"RG16" => 2,
        b"AB4H" | b"XB4H" => 8,
        b"XR24" | b"AR24" | b"AB24" | b"XB24" | b"XB30" | b"AB30" => 4,
        _ => return Err(-22),
    };
    let pitch = commit.fb_pitch;
    let tiled = commit.fb_modifier != 0;
    if commit.fb_width == 0 || commit.fb_height == 0
        || commit.fb_width > limit || commit.fb_height > limit || commit.fb_offset & 1023 != 0
        || pitch < commit.fb_width * bytes || pitch > 0x7ffc0
        || pitch & (if tiled { 63 } else { 255 }) != 0
    {
        return Err(-22);
    }
    if tiled {
        let caps = &display.caps;
        let height = commit.fb_modifier & 15;
        let encoded = (3u64 << 56) | 0x10 | height
            | (u64::from(caps.generic_page_kind) << 12)
            | (u64::from(caps.page_kind_generation & 3) << 20)
            | (u64::from(caps.sector_layout & 1) << 22)
            | (u64::from(caps.sector_layout & 6) << 25);
        if height > 5 || caps.generic_page_kind == 0 || encoded != commit.fb_modifier {
            return Err(-22);
        }
    }
    // SAFETY: The framebuffer pins its backing for the duration of commit.
    if let Some(mem) = unsafe { commit.primary_mem.as_ref() } {
        let end = u64::from(commit.fb_offset) + u64::from(commit.fb_height) * u64::from(pitch);
        if end > mem.size { return Err(-22); }
    }
    Ok(())
}

fn window(display: &Display, commit: &Commit, stream: &mut Stream<'_>, crop: (u32, u32), addr: u64) {
    let primary = unsafe { commit.primary_mem.as_ref() };
    let class = display.caps.window_channel_class;
    let format = nvdisp_fourcc_to_hw_fmt(class, commit.fb_format);
    // Turing and later accept 16-bit surface dimensions, unlike the 15-bit crop.
    // validate_surface applies the narrower Volta bound before this point.
    let size = (commit.fb_height << 16) | commit.fb_width;
    let block_linear = match commit.fb_modifier {
        0 => false,
        modifier if modifier >> 56 == 3 => modifier & 0x10 != 0,
        _ => primary.is_some_and(|mem| mem.block_linear != 0),
    };
    let vidmem = primary.filter(|mem| mem.is_vidmem != 0);
    let storage = if block_linear {
        if commit.fb_modifier >> 56 == 3 {
            (commit.fb_modifier & 15) as u32
        } else {
            4
        }
    } else if class >= 0xc67e {
        0
    } else {
        0x10
    };
    stream.emit(&[
        (WIN_SET_SIZE, size),
        (WIN_SET_STORAGE, storage),
        (WIN_SET_PARAMS, format),
        (WIN_SET_PLANAR_STRG0, (commit.fb_pitch >> 6) & 0x1fff),
    ]);
    if class >= 0xc97e {
        let aperture = if vidmem.is_some() { 0x4 } else { 0xc };
        let lo = (addr as u32 & !0xf) | (u32::from(block_linear) << 1) | aperture | 1;
        stream.emit(&[
            (WIN_SET_SURF_HI_ISO0, (addr >> 32) as u32),
            (WIN_SET_SURF_LO_ISO0, lo),
        ]);
    } else if let Some(mem) = primary.filter(|mem| mem.rm_ctxdma_handle != 0) {
        stream.emit(&[
            (WIN_SET_CTX_DMA_ISO0, mem.rm_ctxdma_handle),
            (WIN_SET_OFFSET_ISO0, commit.fb_offset >> 8),
        ]);
    }
    stream.emit(&[
        (WIN_SET_POINT_IN0, crop.0),
        (WIN_SET_CROPPED_SIZE_IN, crop.1),
        (WIN_SET_SIZE_OUT, crop.1),
        (WIN_SET_CONTROL, 0),
        (WIN_UPDATE, if display.caps.core_channel_class == 0xc57d { 1 }
            else { u32::from(commit.tearing != 0) }),
    ]);
    stream.kickoff();
}

// A detach may be followed immediately by another flip on the same ring.
const WIN_COMMIT_BYTES: u32 = 128;

fn detach_sor(display: &Display, head: u32, sor: Option<u32>) -> Option<(u32, u32)> {
    let address = CORE_SOR_SET_CTRL_BASE + sor? * 0x20;
    let owner = display.core_read(address) & 255;
    (owner == 0 || owner == 1 << head).then_some((address, 0))
}

fn detach_window(display: &Display, index: usize, state: &mut HeadState) {
    let Some(mut stream) = window_stream(display, index) else { return };
    let (methods, offset) = window_off_methods(display.caps.window_channel_class);
    if !state.window_off && stream.reserve(WIN_COMMIT_BYTES) {
        stream.emit(&methods);
        stream.kickoff();
        state.window_off = true;
        state.pending_off = Some(*stream.put);
    }
    // A timed-out release stays pending. Still detach the head to stop scanout.
    if let Some(put) = state.pending_off {
        let wait = WindowWait { control: stream.control, put, armed: Some(offset) };
        if wait.complete() {
            wait.confirm(&mut state.pending_off);
        }
    }
}

fn window_off_methods(class: u32) -> ([(u32, u32); 3], u32) {
    let (first, second, armed) = if class >= 0xc97e {
        (WIN_SET_SURF_HI_ISO0, WIN_SET_SURF_LO_ISO0, WIN_SET_SURF_LO_ISO0)
    } else {
        (WIN_SET_CTX_DMA_ISO0, WIN_SET_OFFSET_ISO0, WIN_SET_CTX_DMA_ISO0)
    };
    ([(first, 0), (second, 0), (WIN_UPDATE, 1)], 0x800 + armed)
}

struct WindowWait {
    control: *mut c_void,
    put: u32,
    armed: Option<u32>,
}

impl WindowWait {
    fn confirm(&self, pending: &mut Option<u32>) {
        // The lock was released during the wait. A newer update wins.
        if self.armed.is_some() && *pending == Some(self.put) {
            *pending = None;
        }
    }

    fn complete(&self) -> bool {
        if !wait_idle(self.control, self.put) {
            return false;
        }
        // GET reaching PUT only confirms consumption. Scanout may still
        // hold the previous framebuffer until the next non-tearing update.
        let Some(offset) = self.armed else { return true };
        let armed = self.control.wrapping_byte_add(offset as usize);
        for _ in 0..500 {
            // The commit owns a device reference until this wait completes.
            if unsafe { bindings::readl(armed) } == 0 {
                return true;
            }
            unsafe { bindings::usleep_range_state(200, 500, bindings::TASK_UNINTERRUPTIBLE) };
        }
        false
    }
}

fn core_usage_bounds(class: u32, width: u32) -> (u32, u32, u32) {
    if class >= 0xc57d {
        (0x0e, 0x1011_0000 | ((width + 22) & 0x7fff), 0x1014)
    } else {
        (0x0003_ffff, 0x0012_0000, 4)
    }
}

fn cursor_control_disabled(class: u32) -> u32 {
    if class >= 0xc57d { 0xcf } else { 0 }
}

struct FirmwareHandover {
    other_heads_busy: bool,
}

fn needs_core_idle(gsp: bool, connector: u32, eld_present: bool) -> bool {
    gsp && (connector == HDMI || (connector == DP && eld_present))
}

fn core_channel(
    display: &Display,
    commit: &Commit,
    head_base: u32,
    deep_color: bool,
    tile: Option<u32>,
    handover: Option<FirmwareHandover>,
) -> Result<u32, i32> {
    let m = &commit.mode;
    let pixel_clock = m.pixel_clock_khz.checked_mul(1000).ok_or(-22)?;
    let tmds_hz = u64::from(pixel_clock) * if deep_color { 5 } else { 4 } / 4;
    let sync_w = m.hsync_end.saturating_sub(m.hsync_start).max(1);
    let sync_h = m.vsync_end.saturating_sub(m.vsync_start).max(1);
    let h_blank_end = if m.htotal > m.hsync_start {
        m.htotal.wrapping_sub(m.hsync_start)
    } else {
        sync_w
    };
    let v_blank_end = if m.vtotal > m.vsync_start {
        m.vtotal.wrapping_sub(m.vsync_start)
    } else {
        sync_h
    };
    let h_blank_start = h_blank_end.wrapping_add(m.hdisplay);
    let v_blank_start = v_blank_end.wrapping_add(m.vdisplay);
    let viewport = dimensions(m.hdisplay, m.vdisplay);

    let client = display.h_client;
    let max_sors = if display.caps.max_sors == 0 {
        4
    } else {
        u32::from(display.caps.max_sors)
    };
    let fallback = if commit.sor_index < max_sors {
        commit.sor_index
    } else {
        commit.head % max_sors
    };
    let route = display.route;
    let fallback = if route.id != 0 && route.id == commit.display && route.head == commit.head {
        route.sor
    } else {
        fallback
    };
    let assigned = kms_assign_sor_native(client, commit.display, fallback);
    let sor = if assigned < max_sors {
        assigned
    } else {
        fallback
    };
    if route.id != 0 {
        let owner = display.core_read(CORE_SOR_SET_CTRL_BASE + sor * 0x20) & 255;
        if owner != 0 && owner != 1 << commit.head {
            return Err(EBUSY);
        }
    }
    let mut deep_color = deep_color;
    let protocol = kms_query_protocol(client, commit.display, commit.connector_type, tmds_hz);
    if commit.connector_type == HDMI {
        display.with_aux(commit.display, || {
            hdmi::publish(display, commit.display, u64::from(pixel_clock), deep_color)?;
            if !kms_enable_hdmi_native(client, commit.display, true) {
                return Err(EIO);
            }
            if protocol == HDMI_FRL && !kms_train_hdmi_frl(client, commit.display, tmds_hz) {
                kms_enable_hdmi_native(client, commit.display, false);
                return Err(EIO);
            }
            Ok(())
        })?;
    } else if matches!(commit.connector_type, DP | EDP) && matches!(protocol, 8 | 9) {
        deep_color = display.with_aux(commit.display, || {
            if !dp_power::wake_before_training(display, commit.display, commit.connector_type == EDP) {
                return None;
            }
            kms_train_dp_native(
                display.dp.load(commit.display),
                client,
                commit.display,
                sor,
                commit.head,
                pixel_clock,
                deep_color,
                display.caps.uses_gmc_abi(),
                handover.map(|state| (display, state.other_heads_busy)),
            )
        }).ok_or(EIO)?;
    }
    let wb = CORE_WIN_SET_CTRL_BASE.wrapping_add(commit.head.wrapping_mul(0x80));
    let hb = |offset| head_base.wrapping_add(offset);
    let mut stream = Stream {
        control: display.bar,
        buffer: &display.core_pb,
        put: unsafe { &mut *display.core_put.get() },
    };
    let class = display.caps.core_channel_class;
    let is_c67d = class >= 0xc67d;
    let (format_bounds, window_bounds, head_bounds) = core_usage_bounds(class, m.hdisplay);
    let control = (if deep_color { 0x51 } else { 0x41 })
        | ((m.flags & (1 << 1)) << 1) | (m.flags & (1 << 3))
        | if class >= 0xc57d { 0x3f << 26 } else { 0 };
    let (idle_lead, idle_trail) = if v_blank_end < 2 {
        (2, 1)
    } else {
        (v_blank_end, m.vtotal.saturating_sub(v_blank_start))
    };
    if let Some(tile) = tile {
        stream.emit(&[
            (hb(0x60), 1 << tile),
            (wb + 0x14, 1 << tile),
            (0x6000 + tile * 0x200, m.hdisplay << 16),
        ]);
    }
    if route.id != 0 && route.rgb8 && (route.head == commit.head || route.multi) {
        let dither = route.rgb8(commit.display, commit.connector_type)
            && nvdisp_fourcc_is_10bpc(commit.fb_format);
        stream.emit(&[(hb(0x18), if dither { 0x11 } else { 0 })]);
    }
    stream.emit(&[
        (wb, commit.head & 15),
        (
            wb.wrapping_add(CORE_WIN_FMT_BOUNDS_OFF),
            format_bounds,
        ),
    ]);
    if class >= 0xc57d {
        stream.emit(&[(wb.wrapping_add(CORE_WIN_MAX_SCALE_OFF), SCALE_FACTOR_1X)]);
    }
    stream.emit(&[
        (
            wb.wrapping_add(CORE_WIN_USAGE_BOUNDS_OFF),
            window_bounds,
        ),
        (
            CORE_SOR_SET_CTRL_BASE.wrapping_add(sor.wrapping_mul(0x20)),
            ((protocol & 15) << 8) | 1u32.wrapping_shl(commit.head),
        ),
        (hb(HEAD_SET_CONTROL_OR), control),
        (hb(HEAD_SET_CONTROL), 0),
        (hb(HEAD_SET_OUTPUT_SCALER), 0x11),
        (hb(HEAD_SET_PCLK_CFG), 0),
        (hb(HEAD_SET_DISPLAY_ID0), commit.display),
        (hb(HEAD_SET_PCLK_FREQ), pixel_clock),
        (hb(HEAD_SET_PCLK_MAX), pixel_clock),
        (hb(HEAD_SET_MAX_OUT_SCALE), SCALE_FACTOR_1X),
        (hb(HEAD_SET_USAGE_BOUNDS), head_bounds),
        (hb(HEAD_SET_RASTER_SIZE), dimensions(m.htotal, m.vtotal)),
        (
            hb(HEAD_SET_RASTER_SYNC),
            dimensions(sync_w.wrapping_sub(1), sync_h.wrapping_sub(1)),
        ),
        (
            hb(HEAD_SET_RASTER_BLK_END),
            dimensions(h_blank_end.wrapping_sub(1), v_blank_end.wrapping_sub(1)),
        ),
        (
            hb(HEAD_SET_RASTER_BLK_ST),
            dimensions(h_blank_start.wrapping_sub(1), v_blank_start.wrapping_sub(1)),
        ),
        (hb(HEAD_SET_MIN_FRAME_IDLE), dimensions(idle_lead, idle_trail)),
    ]);
    if is_c67d {
        stream.emit(&[(hb(HEAD_SET_HBLANK_DELAY), 0)]);
    }
    stream.emit(&[
        (hb(HEAD_SET_VP_POINT_IN), 0),
        (hb(HEAD_SET_VP_SIZE_IN), viewport),
        (hb(HEAD_SET_VP_OUT_ADJUST), 0),
        (hb(HEAD_SET_VP_SIZE_OUT), viewport),
    ]);

    // Leave CRC capture disarmed. At 32 bytes per frame an unbounded
    // capture would exhaust a 4 KiB notifier after 128 frames.
    if class == 0xc57d {
        stream.emit(&[(hb(0x02d4), 0), (hb(0x02d8), 0)]);
    }
    core_cursor(display, commit, head_base, &mut stream);
    if route.id != 0 && (route.head == commit.head || route.multi) {
        stream.emit(&[(0x218, 0), (0x21c, 0)]);
    }
    stream.emit(&[(CORE_UPDATE, u32::from(class == 0xc57d))]);
    stream.kickoff();
    // GSP matches audio and packet controls against the armed head and SOR.
    // Keep the bounded wait best effort, as a timeout cannot undo UPDATE.
    if needs_core_idle(display.caps.is_gsp_rm != 0, commit.connector_type, commit.audio_eld[0] != 0) {
        let _ = wait_idle(stream.control, *stream.put);
    }
    Ok(sor)
}

fn core_cursor(display: &Display, commit: &Commit, head_base: u32, stream: &mut Stream<'_>) {
    let hb = |offset| head_base.wrapping_add(offset);
    if let Some(cursor) = (unsafe { commit.cursor_mem.as_ref() }).filter(|_| commit.cursor_w > 0) {
        let code = nvdisp_cursor_size_code(commit.cursor_w);
        if display.caps.core_channel_class >= 0xc97d {
            let addr = if cursor.is_vidmem != 0 {
                cursor.vram_offset
            } else {
                0
            };
            stream.emit(&[
                (hb(HEAD_SET_CUR_ADDR_HI), (addr >> 32) as u32),
                (hb(HEAD_SET_CUR_ADDR_LO), (addr as u32 & !15) | 5),
            ]);
        } else if cursor.rm_ctxdma_handle != 0 {
            stream.emit(&[
                (hb(HEAD_SET_CTX_CURSOR0), cursor.rm_ctxdma_handle),
                (hb(HEAD_SET_CTX_CURSOR1), cursor.rm_ctxdma_handle),
                (hb(HEAD_SET_OFF_CURSOR0), 0),
                (hb(HEAD_SET_OFF_CURSOR1), 0),
            ]);
        }
        stream.emit(&[
            (hb(HEAD_SET_STORAGE_CURSOR), 0),
            (hb(HEAD_SET_CTRL_CURSOR), 0x8000_00cf | ((code & 3) << 8)),
            (hb(HEAD_SET_CTRL_CURSOR_COMP), 0x72ff),
        ]);
    } else {
        disable_cursor(display.caps.core_channel_class, head_base, stream);
    }
}

fn disable_cursor(class: u32, head_base: u32, stream: &mut Stream<'_>) {
    let hb = |offset| head_base.wrapping_add(offset);
    if class < 0xc97d {
        stream.emit(&[
            (hb(HEAD_SET_CTX_CURSOR0), 0),
            (hb(HEAD_SET_CTX_CURSOR1), 0),
            (hb(HEAD_SET_OFF_CURSOR0), 0),
            (hb(HEAD_SET_OFF_CURSOR1), 0),
        ]);
    }
    stream.emit(&[(hb(HEAD_SET_CTRL_CURSOR_COMP), 0x72ff)]);
    stream.emit(&[(
        hb(HEAD_SET_CTRL_CURSOR),
        cursor_control_disabled(class),
    )]);
}

#[derive(Clone, Copy)]
pub(crate) enum HeadControl {
    CursorOff,
    Move(i16, i16),
    LutOff,
    LutNotifier,
}

// Called with the same KMS mutex used by DRM head commits.
fn submit_control(display: &Display, head: u32, state: &mut HeadState, op: HeadControl) -> Result<u8, i32> {
    let unavailable = -(bindings::ENODEV as i32);
    if display.bar.is_null() || !display.hw_channels_ready {
        return Err(unavailable);
    }
    match op {
        HeadControl::Move(x, y) => {
            move_cursor_imm(display, head as usize, x.into(), y.into())?;
            return Ok(0);
        }
        HeadControl::LutNotifier => return Ok(u8::from(display.core_read(0) == display.core_read(4))),
        HeadControl::CursorOff if !display.cursor_ready.get(head as usize).copied().unwrap_or(false) => {
            return Err(unavailable);
        }
        _ => {}
    }
    if display.core_pb.cpu.is_null() {
        return Err(unavailable);
    }
    let cursor = matches!(op, HeadControl::CursorOff);
    let mut stream = Stream {
        control: display.bar,
        buffer: &display.core_pb,
        // SAFETY: KMS_LOCK exclusively owns the core producer position.
        put: unsafe { &mut *display.core_put.get() },
    };
    if !stream.reserve(if cursor { 64 } else { 8 }) {
        return Err(EBUSY);
    }
    if cursor {
        let class = display.caps.core_channel_class;
        let stride = if class >= 0xc97d { 0x800 } else { 0x400 };
        disable_cursor(class, CORE_HEAD_BASE + head * stride, &mut stream);
    }
    stream.emit(&[(CORE_UPDATE, 1)]);
    stream.kickoff();
    if cursor {
        state.cursor = CursorState::default();
    } else {
        state.lut_sequence = state.lut_sequence.wrapping_add(1);
    }
    Ok(0)
}

fn move_cursor_imm(display: &Display, head: usize, x: i32, y: i32) -> Result<(), i32> {
    if display.bar.is_null()
        || !display.cursor_ready.get(head).copied().unwrap_or(false)
        || display.caps.cursor_channel_class == 0
    {
        return Err(EOPNOTSUPP);
    }
    let channel = display
        .bar
        .cast::<u8>()
        .wrapping_add(0x58000 + head * CHANNEL_STRIDE);
    let position = (u32::from(y as u16) << 16) | u32::from(x as u16);
    unsafe {
        if bindings::readl(channel.wrapping_add(8).cast()) < 2 {
            return Err(EBUSY);
        }
        bindings::writel(position, channel.wrapping_add(0x208).cast());
        bindings::writel(0, channel.wrapping_add(0x200).cast());
    }
    Ok(())
}

fn head_base(display: &Display, head: u32) -> u32 {
    let stride = if display.caps.core_channel_class >= 0xc97d {
        0x800
    } else {
        0x400
    };
    CORE_HEAD_BASE.wrapping_add(head.wrapping_mul(stride))
}

fn detach_head(
    display: &Display,
    index: usize,
    state: &mut HeadState,
    audio: &mut audio::Audio,
) -> Result<(), i32> {
    // Preserve the display and SOR across both ring exhaustion and notifier
    // timeout. Neither confirms that the head has stopped scanning out.
    state.detach_pending = true;
    if !display.hw_channels_ready || display.bar.is_null() || display.core_pb.cpu.is_null() {
        return Err(EBUSY);
    }
    let head = index as u32;
    let hb = head_base(display, head);
    // Firmware can restore its window owner but cannot reconstruct its surface.
    let firmware = display.route.id != 0
        && display.route.head == head
        && !state.active
        && state.mode.hdisplay == 0
        && !state.window_off;
    if !firmware {
        detach_window(display, index, state);
    }
    let mut stream = Stream {
        control: display.bar,
        buffer: &display.core_pb,
        // SAFETY: The commit lock or final device ownership excludes other producers.
        put: unsafe { &mut *display.core_put.get() },
    };
    if !stream.reserve(136) {
        return Err(EBUSY);
    }
    if let Some(method) = detach_sor(display, head, state.sor) {
        stream.emit(&[method]);
    }
    if display.route.id != 0 {
        stream.emit(&[(0x218, 0), (0x21c, 0)]);
    }
    audio.disable(display, index, 0);
    if firmware {
        stream.emit(&[(CORE_WIN_SET_CTRL_BASE + head * 0x80, 15)]);
    }
    stream.emit(&[(
        hb.wrapping_add(HEAD_SET_CTRL_CURSOR),
        cursor_control_disabled(display.caps.core_channel_class),
    )]);
    if display.crc_context(index).is_some() {
        stream.emit(&[
            (hb.wrapping_add(crc::SET_CRC_CONTROL), 0),
            (hb.wrapping_add(crc::SET_CONTEXT_DMA_CRC), 0),
        ]);
    }
    stream.emit(&[(hb.wrapping_add(HEAD_SET_DISPLAY_ID0), 0)]);
    completion::detach(display, &mut stream, head)?;
    *state = HeadState {
        window_off: state.window_off,
        pending_off: state.pending_off,
        ..HeadState::default()
    };
    Ok(())
}

// A replacement modeset can reuse either the head or its display on another
// head. Last close has no replacement and must try every outstanding detach
// while the notifier and push buffers are still available.
fn retry_pending_detaches(
    display: &Display,
    heads: &mut [HeadState; 4],
    audio: &mut audio::Audio,
    replacement: Option<&Commit>,
) -> Result<(), i32> {
    let mut result = Ok(());
    for (index, state) in heads.iter_mut().enumerate() {
        if !state.detach_pending {
            continue;
        }
        if let Some(config) = replacement {
            if index != config.head as usize && state.display != config.display {
                continue;
            }
            detach_head(display, index, state, audio)?;
        } else {
            result = result.and(detach_head(display, index, state, audio));
        }
    }
    result
}

fn kms_hw_commit_head_native(
    display: &Display,
    commit: &Commit,
    heads: &mut [HeadState; 4],
    audio: &mut audio::Audio,
) -> Result<Option<WindowWait>, i32> {
    if !display.hw_channels_ready
        || display.bar.is_null()
        || !display.has_physical_connectors()
        || display.core_pb.cpu.is_null()
        || commit.head >= 4
    {
        return Ok(None);
    }

    let index = commit.head as usize;
    if commit.enable == 0 {
        detach_head(display, index, &mut heads[index], audio)?;
        return Ok(None);
    }
    retry_pending_detaches(display, heads, audio, Some(commit))?;
    let route = display.route;
    let primary = &heads[route.head as usize];
    let running = (primary.active && !primary.detach_pending).then_some(primary.display);
    let other_heads_busy = route.id != 0
        && heads
            .iter()
            .enumerate()
            .any(|(i, head)| i != index && (head.active || head.detach_pending));
    let (before, rest) = heads.split_at_mut(index);
    let (state, after) = rest.split_first_mut().ok_or(EBUSY)?;
    let hb = head_base(display, commit.head);
    let cursor = unsafe { commit.cursor_mem.as_ref() };
    let cursor_state = CursorState {
        handle: cursor.map_or(0, |cursor| cursor.rm_ctxdma_handle),
        address: cursor
            .filter(|cursor| cursor.is_vidmem != 0 && display.caps.core_channel_class >= 0xc97d)
            .map_or(0, |cursor| cursor.vram_offset),
        width: commit.cursor_w,
    };
    let have_surface = commit.fb_width != 0 && commit.fb_height != 0
        && (!commit.primary_mem.is_null() || commit.primary_dma_addr != 0);
    let address = if have_surface {
        // SAFETY: the commit holds its primary memory reference throughout.
        window_address(display.caps.window_channel_class, unsafe { commit.primary_mem.as_ref() },
            commit.primary_dma_addr, commit.fb_offset)?
    } else {
        None
    };
    let deep_color = if have_surface {
        nvdisp_fourcc_is_10bpc(commit.fb_format) && !route.rgb8(commit.display, commit.connector_type)
    } else {
        state.deep_color
    };
    let needs_modeset = !state.active
        || state.detach_pending
        || state.display != commit.display
        || state.mode != commit.mode
        || state.deep_color != deep_color
        || state.dp_link != matches!(commit.connector_type, DP | EDP);

    if needs_modeset && route.multi {
        let connected = display
            .boot_connected
            .load(core::sync::atomic::Ordering::Acquire);
        if !route.allows(
            commit.display,
            commit.head,
            connected,
            display.num_heads,
            running,
        ) {
            return Err(-(bindings::EINVAL as i32));
        }
    }

    let crop = have_surface.then(|| source_rect(commit)).transpose()?;
    if have_surface {
        validate_surface(display, commit)?;
    }
    // A live link must no longer feed Core while RM trains its new mode.
    // Finish both detach streams before borrowing either ring for enable.
    if needs_modeset && state.active && commit.mode.hdisplay != 0 && commit.mode.vdisplay != 0 {
        detach_head(display, index, state, audio)?;
    }
    // Reserve the window ring before publishing any corresponding core update.
    let mut window_stream = if have_surface || !state.window_off {
        window_stream(display, index)
    } else {
        None
    };
    if have_surface && window_stream.is_none() {
        return Err(EIO);
    }
    if let Some(stream) = window_stream.as_mut() {
        if !stream.reserve(WIN_COMMIT_BYTES) {
            return Err(EBUSY);
        }
    }
    if needs_modeset && commit.mode.hdisplay > 0 && commit.mode.vdisplay > 0 {
        let tile = if route.multi && commit.head != route.head {
            Some(
                route::secondary_tile(commit.head, commit.head, |off| display.core_read(off))
                    .ok_or(EBUSY)?,
            )
        } else {
            None
        };
        // Do not mute live audio or detach firmware unless both rings have room.
        let mut core = Stream {
            control: display.bar,
            buffer: &display.core_pb,
            put: unsafe { &mut *display.core_put.get() },
        };
        if !core.reserve(if route.id == 0 { 320 } else { 416 }) {
            return Err(EBUSY);
        }
        let saved = display.detach_firmware(commit, state, hb)?;
        let handover = saved
            .is_some()
            .then_some(FirmwareHandover { other_heads_busy });
        let next = if commit.audio_eld[0] == 0 {
            0
        } else {
            commit.display
        };
        audio.disable(display, index, next);
        let sor = match core_channel(display, commit, hb, deep_color, tile, handover) {
            Ok(sor) => sor,
            Err(status) => {
                state.active = false;
                if let Some(saved) = saved {
                    display.restore_firmware(saved);
                }
                return Err(status);
            }
        };
        // The Core update must reach the SOR before packets or audio are sent.
        // Cursor-only updates and flips do not change the HDMI route.
        if commit.connector_type == HDMI && display.caps.is_gsp_rm != 0 {
            let (avi, gcp) = hdmi::send(
                display.h_client, display.caps.core_channel_class, commit.display, commit.head,
            );
            if avi != 0 || gcp != 0 {
                kernel::pr_warn!("nvidia_rs_modeset: head {} HDMI packets failed (avi={:#x} gcp={:#x})\n",
                    commit.head, avi, gcp);
            }
        }
        // SOR_SET_CTRL assigned this output exclusively to the new head.
        for other in before.iter_mut().chain(after) {
            if other.sor == Some(sor) {
                other.sor = None;
            }
        }
        *state = HeadState {
            active: true,
            detach_pending: false,
            sor: Some(sor),
            display: commit.display,
            mode: commit.mode,
            // Track the requested depth so an 8 bpc fallback does not retrain on every flip.
            deep_color,
            dp_link: matches!(commit.connector_type, DP | EDP),
            window_off: state.window_off,
            pending_off: state.pending_off,
            cursor: cursor_state,
            lut_sequence: state.lut_sequence,
        };
    } else if state.cursor != cursor_state {
        let mut stream = Stream {
            control: display.bar,
            buffer: &display.core_pb,
            put: unsafe { &mut *display.core_put.get() },
        };
        if !stream.reserve(64) {
            return Err(EBUSY);
        }
        core_cursor(display, commit, hb, &mut stream);
        stream.emit(&[(CORE_UPDATE, u32::from(display.caps.core_channel_class == 0xc57d))]);
        stream.kickoff();
        state.cursor = cursor_state;
    }
    if state.active && display.h_client != 0 {
        audio.update(
            display,
            index,
            commit.display,
            commit.connector_type,
            &commit.audio_eld,
        );
    }
    let mut wait = None;
    // A null DMA surface skips the window update. Preserve the previous
    // latch state and still allow an immediate cursor move below.
    if let Some(mut stream) = window_stream.filter(|_| !have_surface || address.is_some()) {
        let armed = if let Some((crop, address)) = crop.zip(address) {
            window(display, commit, &mut stream, crop, address);
            None
        } else {
            let (methods, offset) = window_off_methods(display.caps.window_channel_class);
            stream.emit(&methods);
            stream.kickoff();
            Some(offset)
        };
        state.window_off = armed.is_some();
        state.pending_off = armed.map(|_| *stream.put);
        if state.window_off || commit.tearing != 0 {
            wait = Some(WindowWait { control: stream.control, put: *stream.put, armed });
        }
    } else if let Some(put) = state.pending_off {
        // Retry the latch wait without re-emitting the window-off methods.
        let stream = self::window_stream(display, index).ok_or(EBUSY)?;
        let (_, offset) = window_off_methods(display.caps.window_channel_class);
        wait = Some(WindowWait { control: stream.control, put, armed: Some(offset) });
    }

    if !commit.cursor_mem.is_null() {
        let _ = move_cursor_imm(display, index, commit.cursor_x, commit.cursor_y);
    }
    Ok(wait)
}
