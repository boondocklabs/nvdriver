// SPDX-License-Identifier: MIT

//! NvDisplay modeset packet and cursor programming.

use core::ffi::c_void;
use kernel::bindings;

#[path = "modeset_pushbuffer_native.rs"]
mod pushbuffer;
#[path = "modeset_display_session_native.rs"]
mod session;
use pushbuffer::*;
#[path = "modeset_backend_native.rs"]
mod backend;
#[path = "modeset_memory_native.rs"]
mod memory;
use memory::Memory;
use session::{Display, Dma};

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
    display: u32,
    mode: Mode,
    deep_color: bool,
    cursor: CursorState,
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

fn window_stream<'a>(display: &'a Display, commit: &Commit, index: usize) -> Option<Stream<'a>> {
    if !display.win_ready[index]
        || commit.fb_width == 0
        || commit.fb_height == 0
        || (commit.primary_mem.is_null() && commit.primary_dma_addr == 0)
    {
        return None;
    }
    let buffer = &display.win_pb[index];
    if buffer.cpu.is_null() {
        return None;
    }
    // The caller holds the KMS mutex for every pushbuffer update.
    let put = unsafe { &mut (*display.win_put.get())[index] };
    let control = display
        .bar
        .cast::<u8>()
        .wrapping_add(0x10000 + index * CHANNEL_STRIDE)
        .cast();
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
    if x > 0xffff || y > 0xffff || !(1..=0x7fff).contains(&w) || !(1..=0x7fff).contains(&h)
        || x + w > commit.fb_width || y + h > commit.fb_height
    {
        return Err(-22);
    }
    Ok(((y << 16) | x, dimensions(w, h)))
}

fn window(display: &Display, commit: &Commit, stream: &mut Stream<'_>, crop: (u32, u32)) {
    let primary = unsafe { commit.primary_mem.as_ref() };
    let class = display.caps.window_channel_class;
    let format = nvdisp_fourcc_to_hw_fmt(class, commit.fb_format);
    let size = dimensions(commit.fb_width, commit.fb_height);
    let block_linear = match commit.fb_modifier {
        0 => false,
        modifier if modifier >> 56 == 3 => modifier & 0x10 != 0,
        _ => primary.is_some_and(|mem| mem.block_linear != 0),
    };
    let vidmem = primary.filter(|mem| mem.is_vidmem != 0);
    let addr = vidmem
        .map_or(commit.primary_dma_addr, |mem| mem.vram_offset)
        .wrapping_add(u64::from(commit.fb_offset));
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

fn core_channel(
    display: &Display,
    commit: &Commit,
    head_base: u32,
    deep_color: bool,
) -> Result<(), i32> {
    let m = &commit.mode;
    let pixel_clock = m.pixel_clock_khz.wrapping_mul(1000);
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
    let assigned = kms_assign_sor_native(client, commit.display, fallback);
    let sor = if assigned < max_sors {
        assigned
    } else {
        fallback
    };
    let protocol = kms_query_protocol(client, commit.display, commit.connector_type, tmds_hz);
    if commit.connector_type == HDMI {
        kms_enable_hdmi_native(client, commit.display, true);
        if protocol == HDMI_FRL && !kms_train_hdmi_frl(client, commit.display, tmds_hz) {
            return Err(EIO);
        }
    } else if matches!(commit.connector_type, DP | EDP)
        && matches!(protocol, 8 | 9)
        && !kms_train_dp_native(
            client,
            commit.display,
            sor,
            commit.head,
            pixel_clock,
            deep_color,
            display.caps.uses_gmc_abi(),
        )
    {
        return Err(EIO);
    }
    kms_set_monitor_power_native(client, commit.display, true);
    let wb = CORE_WIN_SET_CTRL_BASE.wrapping_add(commit.head.wrapping_mul(0x80));
    let hb = |offset| head_base.wrapping_add(offset);
    let mut stream = Stream {
        control: display.bar,
        buffer: &display.core_pb,
        put: unsafe { &mut *display.core_put.get() },
    };
    if !stream.reserve(320) {
        return Err(EBUSY);
    }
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

    if let Some(context) = display.crc_context(commit.head as usize) {
        stream.emit(&[
            (hb(crc::SET_CONTEXT_DMA_CRC), context),
            (hb(crc::SET_CRC_CONTROL), crc::control(protocol, sor, commit.head)),
        ]);
    }

    if class == 0xc57d {
        stream.emit(&[(hb(0x02d4), 0), (hb(0x02d8), 0)]);
    }
    core_cursor(display, commit, head_base, &mut stream);
    stream.emit(&[(CORE_UPDATE, u32::from(class == 0xc57d))]);
    stream.kickoff();
    Ok(())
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
        if display.caps.core_channel_class < 0xc97d {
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
            cursor_control_disabled(display.caps.core_channel_class),
        )]);
    }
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

fn kms_hw_commit_head_native(
    display: &Display,
    commit: &Commit,
    state: &mut HeadState,
) -> Result<(), i32> {
    if !display.hw_channels_ready
        || display.bar.is_null()
        || !display.has_physical_connectors()
        || display.core_pb.cpu.is_null()
        || commit.head >= 4
    {
        return Ok(());
    }

    let index = commit.head as usize;
    let stride = if display.caps.core_channel_class >= 0xc97d {
        0x800
    } else {
        0x400
    };
    let hb = CORE_HEAD_BASE.wrapping_add(commit.head.wrapping_mul(stride));
    if commit.enable == 0 {
        let mut stream = Stream {
            control: display.bar,
            buffer: &display.core_pb,
            put: unsafe { &mut *display.core_put.get() },
        };
        if !stream.reserve(48) {
            return Err(EBUSY);
        }
        stream.emit(&[
            (
                CORE_WIN_SET_CTRL_BASE.wrapping_add(commit.head.wrapping_mul(0x80)),
                0x0f,
            ),
            (
                hb.wrapping_add(HEAD_SET_CTRL_CURSOR),
                cursor_control_disabled(display.caps.core_channel_class),
            ),
        ]);
        if display.crc_context(index).is_some() {
            stream.emit(&[
                (hb.wrapping_add(crc::SET_CRC_CONTROL), 0),
                (hb.wrapping_add(crc::SET_CONTEXT_DMA_CRC), 0),
            ]);
        }
        stream.emit(&[
            (hb.wrapping_add(HEAD_SET_DISPLAY_ID0), 0),
            (CORE_UPDATE, 0),
        ]);
        stream.kickoff();
        if state.display != 0 {
            kms_set_monitor_power_native(display.h_client, state.display, false);
        }
        *state = HeadState::default();
        return Ok(());
    }

    let cursor = unsafe { commit.cursor_mem.as_ref() };
    let cursor_state = CursorState {
        handle: cursor.map_or(0, |cursor| cursor.rm_ctxdma_handle),
        address: cursor
            .filter(|cursor| cursor.is_vidmem != 0 && display.caps.core_channel_class >= 0xc97d)
            .map_or(0, |cursor| cursor.vram_offset),
        width: commit.cursor_w,
    };
    let deep_color = nvdisp_fourcc_is_10bpc(commit.fb_format);
    let needs_modeset = !state.active
        || state.display != commit.display
        || state.mode != commit.mode
        || state.deep_color != deep_color;

    // Reserve the window ring before publishing any corresponding core update.
    let mut window_stream = window_stream(display, commit, index);
    let crop = window_stream.as_ref().map(|_| source_rect(commit)).transpose()?;
    if let Some(stream) = window_stream.as_mut() {
        if !stream.reserve(128) {
            return Err(EBUSY);
        }
    }
    if needs_modeset && commit.mode.hdisplay > 0 && commit.mode.vdisplay > 0 {
        if let Err(status) = core_channel(display, commit, hb, deep_color) {
            state.active = false;
            return Err(status);
        }
        *state = HeadState {
            active: true,
            display: commit.display,
            mode: commit.mode,
            deep_color,
            cursor: cursor_state,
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
    if let (Some(mut stream), Some(crop)) = (window_stream, crop) {
        window(display, commit, &mut stream, crop);
    }

    if !commit.cursor_mem.is_null() {
        let _ = move_cursor_imm(display, index, commit.cursor_x, commit.cursor_y);
    }
    Ok(())
}
