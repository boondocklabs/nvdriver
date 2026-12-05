// SPDX-License-Identifier: MIT

//! NvDisplay modeset packet and cursor programming.

use core::ffi::c_void;
use kernel::bindings;

#[path = "modeset_pushbuffer_native.rs"]
mod pushbuffer;
#[path = "modeset_display_session_native.rs"]
mod session;
use pushbuffer::*;
use session::{Display, Dma};

const CORE_UPDATE: u32 = 0x0200;
const CORE_SOR_SET_CTRL_BASE: u32 = 0x0300;
const CORE_WIN_SET_CTRL_BASE: u32 = 0x1000;
const CORE_WIN_FMT_BOUNDS_OFF: u32 = 0x0004;
const CORE_WIN_USAGE_BOUNDS_OFF: u32 = 0x0010;
const CORE_HEAD_BASE: u32 = 0x2000;
const HEAD_SET_CONTROL_OR: u32 = 0x0004;
const HEAD_SET_PCLK_FREQ: u32 = 0x000c;
const HEAD_SET_OUTPUT_SCALER: u32 = 0x0014;
const HEAD_SET_DISPLAY_ID0: u32 = 0x0020;
const HEAD_SET_PCLK_MAX: u32 = 0x0028;
const HEAD_SET_VP_POINT_IN: u32 = 0x0048;
const HEAD_SET_VP_SIZE_IN: u32 = 0x004c;
const HEAD_SET_VP_SIZE_OUT: u32 = 0x0058;
const HEAD_SET_RASTER_SIZE: u32 = 0x0064;
const HEAD_SET_RASTER_SYNC: u32 = 0x0068;
const HEAD_SET_RASTER_BLK_END: u32 = 0x006c;
const HEAD_SET_RASTER_BLK_ST: u32 = 0x0070;
const HEAD_SET_CTX_CURSOR0: u32 = 0x0088;
const HEAD_SET_OFF_CURSOR0: u32 = 0x0090;
const HEAD_SET_CTRL_CURSOR: u32 = 0x009c;
const HEAD_SET_CUR_ADDR_HI: u32 = 0x0170;
const HEAD_SET_CUR_ADDR_LO: u32 = 0x0178;
const WIN_UPDATE: u32 = 0x0200;
const WIN_SET_SIZE: u32 = 0x0224;
const WIN_SET_STORAGE: u32 = 0x0228;
const WIN_SET_PARAMS: u32 = 0x022c;
const WIN_SET_PLANAR_STRG0: u32 = 0x0230;
const WIN_SET_CTX_DMA_ISO0: u32 = 0x0240;
const WIN_SET_OFFSET_ISO0: u32 = 0x0260;
const WIN_SET_CROPPED_SIZE_IN: u32 = 0x0298;
const WIN_SET_SIZE_OUT: u32 = 0x02a4;
const WIN_SET_CONTROL: u32 = 0x0308;
const WIN_SET_SURF_HI_ISO0: u32 = 0x0658;
const WIN_SET_SURF_LO_ISO0: u32 = 0x0670;

const CHANNEL_STRIDE: usize = 0x1000;
const HDMI: u32 = 2;
const EDP: u32 = 3;
const DP: u32 = 1;

#[repr(C)]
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
struct Memory {
    handle_id: u64,
    size: u64,
    page_count: u32,
    block_linear: u8,
    compressible: u8,
    is_vidmem: u8,
    no_scanout: u8,
    vram_offset: u64,
    vram_token: u64,
    bar1_phys: u64,
    rm_mem_handle: u32,
    rm_ctxdma_handle: u32,
    pages: *mut *mut bindings::page,
    kmap_addr: *mut c_void,
    refcount: u32,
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
    cursor_mem: *const Memory,
    cursor_x: i32,
    cursor_y: i32,
    cursor_w: u32,
    cursor_h: u32,
}

struct Stream<'a> {
    control: *mut c_void,
    buffer: &'a Dma,
    put: &'a mut u32,
}

impl Stream<'_> {
    fn reserve(&mut self, bytes: u32) {
        unsafe { nvdisp_pb_make_room(self.control, self.buffer, self.put, bytes) };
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

fn dimensions(width: u32, height: u32) -> u32 {
    ((height & 0x7fff) << 16) | (width & 0x7fff)
}

fn window(display: &Display, commit: &Commit, index: usize) {
    if !display.win_ready.get(index).copied().unwrap_or(false)
        || commit.fb_width == 0
        || commit.fb_height == 0
    {
        return;
    }
    let Some(buffer) = display.win_pb.get(index) else {
        return;
    };
    // The caller holds the KMS mutex for every pushbuffer update.
    let Some(put) = (unsafe { &mut *display.win_put.get() }).get_mut(index) else {
        return;
    };
    let primary = unsafe { commit.primary_mem.as_ref() };
    if buffer.cpu.is_null() || (primary.is_none() && commit.primary_dma_addr == 0) {
        return;
    }
    let class = display.caps.window_channel_class;
    let format = nvdisp_fourcc_to_hw_fmt(class, commit.fb_format);
    let size = dimensions(commit.fb_width, commit.fb_height);
    let block_linear = primary.is_some_and(|mem| mem.block_linear != 0);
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
    let control = display
        .bar
        .cast::<u8>()
        .wrapping_add(0x10000 + index * CHANNEL_STRIDE)
        .cast();
    let mut stream = Stream {
        control,
        buffer,
        put,
    };
    stream.reserve(128);
    stream.emit(&[
        (WIN_SET_SIZE, size),
        (WIN_SET_STORAGE, storage),
        (WIN_SET_PARAMS, format),
        (WIN_SET_PLANAR_STRG0, (commit.fb_pitch >> 6) & 0x3fff),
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
        (WIN_SET_CROPPED_SIZE_IN, size),
        (WIN_SET_SIZE_OUT, size),
        (WIN_SET_CONTROL, 0),
        (WIN_UPDATE, u32::from(commit.tearing != 0)),
    ]);
    stream.kickoff();
}

fn core_channel(display: &Display, commit: &Commit, head_base: u32) {
    let m = &commit.mode;
    if m.hdisplay == 0 || m.vdisplay == 0 {
        return;
    }
    let pixel_clock = m.pixel_clock_khz.wrapping_mul(1000);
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
    let protocol = kms_sor_protocol_for_conn(commit.connector_type);
    if commit.connector_type == HDMI {
        kms_enable_hdmi_native(client, commit.display, true);
    } else if matches!(commit.connector_type, DP | EDP) {
        kms_train_dp_native(client, commit.display, pixel_clock);
    }
    kms_set_monitor_power_native(client, commit.display, true);
    let wb = CORE_WIN_SET_CTRL_BASE.wrapping_add(commit.head.wrapping_mul(0x80));
    let hb = |offset| head_base.wrapping_add(offset);
    let mut stream = Stream {
        control: display.bar,
        buffer: &display.core_pb,
        put: unsafe { &mut *display.core_put.get() },
    };
    stream.reserve(256);
    stream.emit(&[
        (wb, commit.head & 15),
        (wb.wrapping_add(CORE_WIN_FMT_BOUNDS_OFF), 0x0003ffff),
        (wb.wrapping_add(CORE_WIN_USAGE_BOUNDS_OFF), 0x00120000),
        (
            CORE_SOR_SET_CTRL_BASE.wrapping_add(sor.wrapping_mul(0x20)),
            ((protocol & 15) << 8) | 1u32.wrapping_shl(commit.head),
        ),
        (hb(HEAD_SET_CONTROL_OR), 0x41),
        (hb(HEAD_SET_OUTPUT_SCALER), 0x11),
        (hb(HEAD_SET_DISPLAY_ID0), commit.display),
        (hb(HEAD_SET_PCLK_FREQ), pixel_clock),
        (hb(HEAD_SET_PCLK_MAX), pixel_clock),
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
        (hb(HEAD_SET_VP_POINT_IN), 0),
        (hb(HEAD_SET_VP_SIZE_IN), viewport),
        (hb(HEAD_SET_VP_SIZE_OUT), viewport),
    ]);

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
                (hb(HEAD_SET_OFF_CURSOR0), 0),
            ]);
        }
        stream.emit(&[(hb(HEAD_SET_CTRL_CURSOR), 0x8000_00cf | ((code & 3) << 8))]);
    } else {
        stream.emit(&[(hb(HEAD_SET_CTRL_CURSOR), 0)]);
    }
    stream.emit(&[(CORE_UPDATE, 0)]);
    stream.kickoff();
}

#[no_mangle]
unsafe extern "C" fn kms_hw_commit_head_native(display: *mut Display, commit: *const Commit) {
    let (Some(display), Some(commit)) = (unsafe { display.as_ref() }, unsafe { commit.as_ref() })
    else {
        return;
    };
    if !display.hw_channels_ready
        || display.bar.is_null()
        || !display.has_physical_connectors()
        || display.core_pb.cpu.is_null()
        || commit.head >= 4
    {
        return;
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
        stream.reserve(48);
        stream.emit(&[
            (
                CORE_WIN_SET_CTRL_BASE.wrapping_add(commit.head.wrapping_mul(0x80)),
                0x0f,
            ),
            (hb.wrapping_add(HEAD_SET_CTRL_CURSOR), 0),
            (hb.wrapping_add(HEAD_SET_DISPLAY_ID0), 0),
            (CORE_UPDATE, 0),
        ]);
        stream.kickoff();
        return;
    }
    window(display, commit, index);
    core_channel(display, commit, hb);

    if !commit.cursor_mem.is_null()
        && display.cursor_ready.get(index).copied().unwrap_or(false)
        && display.caps.cursor_channel_class != 0
    {
        let cursor = display
            .bar
            .cast::<u8>()
            .wrapping_add(0x58000 + index * CHANNEL_STRIDE);
        let position =
            (((commit.cursor_y as u32) & 0xffff) << 16) | ((commit.cursor_x as u32) & 0xffff);
        unsafe {
            if bindings::readl(cursor.wrapping_add(8).cast()) >= 2 {
                bindings::writel(position, cursor.wrapping_add(0x208).cast());
                bindings::writel(0, cursor.wrapping_add(0x200).cast());
            }
        }
    }
}
