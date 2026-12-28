// SPDX-License-Identifier: MIT

//! Standalone NVKMS mode queries and explicit validation for 580, 615, 620 and 621.

use super::{permissions, queries, wire::{protocol, Abi}, File, Request, Status, EINVAL, ENOMEM, EOPNOTSUPP};
use core::{
    fmt::{self, Write},
    mem::{offset_of, size_of},
};
use kernel::{
    alloc::{flags::GFP_KERNEL, KBox},
    transmute::{AsBytes, FromBytes},
};

#[path = "../../src/nvidia/src/nvkms/mode_timing.rs"]
mod timing;
use timing::{
    NvkmsModeTiming, MAX_DISPLAY_HEIGHT, MAX_DISPLAY_WIDTH, MAX_PIXEL_CLOCK_KHZ,
    MODE_FLAG_INTERLACE, MODE_FLAG_NHSYNC, MODE_FLAG_NVSYNC, MODE_FLAG_PHSYNC, MODE_FLAG_PVSYNC,
};

unsafe extern "C" {
    fn nv_rs_nvkms_mode_from_edid(
        edid: *const u8,
        len: u32,
        index: u32,
        timing: *mut NvkmsModeTiming,
    ) -> i32;
    fn nv_rs_nvkms_mode_validate(
        timing: *const NvkmsModeTiming,
        width: u32,
        height: u32,
        clock: u32,
    ) -> i32;
}

#[repr(C)]
struct SyncRanges {
    _flags: u32,
    count: u32,
    bounds: [[u32; 2]; 8],
}

impl SyncRanges {
    fn allows(&self, frequency: u64) -> bool {
        let Some(bounds) = self.bounds.get(..self.count as usize) else {
            return false;
        };
        bounds.is_empty()
            || bounds.iter().any(|&[high, low]| {
                frequency > (u64::from(low) * 99 + 50) / 100
                    && frequency < (u64::from(high) * 101 + 50) / 100
            })
    }
}

#[repr(C)]
struct Validation {
    _flags: u32,
    stereo: u32,
    _reserved: u32,
    _ignore_edid: u32,
    horizontal: SyncRanges,
    vertical: SyncRanges,
    dsc: u32,
    dsc_bpp_x16: u32,
    _tail: [u32; 2],
}

impl Validation {
    fn accepts(&self, mode: &NvkmsModeTiming) -> bool {
        if self.stereo != 0
            || self.dsc > 2
            || (self.dsc_bpp_x16 != 0 && !(128..=512).contains(&self.dsc_bpp_x16))
            || unsafe {
                nv_rs_nvkms_mode_validate(
                    mode,
                    MAX_DISPLAY_WIDTH,
                    MAX_DISPLAY_HEIGHT,
                    MAX_PIXEL_CLOCK_KHZ,
                )
            } != 0
        {
            return false;
        }
        // Timing validation above established ordered, nonzero totals.
        let clock_hz = u64::from(mode.pixel_clock_khz) * 1000;
        let htotal = u64::from(mode.htotal);
        let Some(horizontal_hz) = (clock_hz + htotal / 2).checked_div(htotal) else {
            return false;
        };
        (self._reserved & (1 << 2) != 0 || self.horizontal.allows(horizontal_hz))
            && (self._reserved & (1 << 3) != 0 || self.vertical.allows(u64::from(mode.refresh_mhz)))
    }
}

// NvModeTimings stores native-endian pixel Hz and 16-bit raster fields.
// NvModeTimings puts the timing's image dimensions at bytes 30..34.
#[repr(C)]
#[derive(Default)]
struct StockTiming {
    clock_hz: u64,
    refresh_mhz: u32,
    horizontal: [u16; 5],
    vertical: [u16; 4],
    image_size_mm: [u16; 2],
    properties: [u8; 14],
}

// SAFETY: All bytes are covered by integer scalars or arrays.
unsafe impl AsBytes for StockTiming {}

const FLAGS: [(usize, u32); 5] = [
    (0, MODE_FLAG_INTERLACE),
    (2, MODE_FLAG_PHSYNC),
    (3, MODE_FLAG_NHSYNC),
    (4, MODE_FLAG_PVSYNC),
    (5, MODE_FLAG_NVSYNC),
];

impl StockTiming {
    fn encode(mode: &NvkmsModeTiming) -> Self {
        let mut wire = Self {
            clock_hz: (u64::from(mode.pixel_clock_khz) + 5) / 10 * 10_000,
            refresh_mhz: mode.refresh_mhz,
            horizontal: [
                mode.hdisplay as u16,
                mode.hsync_start as u16,
                mode.hsync_end as u16,
                mode.htotal as u16,
                0,
            ],
            vertical: [
                mode.vdisplay as u16,
                mode.vsync_start as u16,
                mode.vsync_end as u16,
                mode.vtotal as u16,
            ],
            image_size_mm: mode.image_size_mm,
            ..Self::default()
        };
        // NVT stores whole lines per field after calculating the precise
        // refresh rate. It also restores the VGA clock hidden by EDID rounding.
        if mode.flags & 0x10 != 0 {
            wire.vertical[3] &= !1;
        }
        if wire.clock_hz == 25_180_000 && mode.flags & 0x1f == 0xa
            && wire.horizontal == [640, 656, 752, 800, 0]
            && wire.vertical == [480, 490, 492, 525]
            && matches!(mode.refresh_mhz, 60_000 | 59_940)
        {
            wire.clock_hz = 25_175_000;
            wire.refresh_mhz = 59_940;
        }
        for (index, flag) in FLAGS {
            wire.properties[index] = u8::from(mode.flags & flag != 0);
        }
        wire
    }

    fn decode(&self) -> NvkmsModeTiming {
        let clock = self.clock_hz / 1000;
        let pixel_clock_khz = if clock <= u64::from(MAX_PIXEL_CLOCK_KHZ) {
            clock as u32
        } else {
            0
        };
        let [hdisplay, hsync_start, hsync_end, htotal, _] = self.horizontal.map(u32::from);
        let [vdisplay, vsync_start, vsync_end, vtotal] = self.vertical.map(u32::from);
        let flags = FLAGS.iter().fold(0, |flags, &(index, bit)| {
            if self.properties[index] != 0 {
                flags | bit
            } else {
                flags
            }
        });
        NvkmsModeTiming {
            pixel_clock_khz,
            hdisplay,
            hsync_start,
            hsync_end,
            htotal,
            vdisplay,
            vsync_start,
            vsync_end,
            vtotal,
            flags,
            image_size_mm: self.image_size_mm,
            refresh_mhz: self.refresh_mhz,
            ..NvkmsModeTiming::default()
        }
    }
}

#[repr(C)]
struct IndexRequest<const N: usize = 0> {
    ids: [u32; 3],
    validation: Validation,
    color: [u8; N],
    index: u32,
    _tail: [u32; 4],
}

// SAFETY: Every field consists of integers with no invalid bit patterns.
unsafe impl FromBytes for IndexRequest {}
unsafe impl FromBytes for IndexRequest<16> {}

#[repr(C)]
struct TimingRequest<const N: usize = 0> {
    ids: [u32; 3],
    validation: Validation,
    color: [u8; N],
    _padding: u32,
    timing: StockTiming,
    _name: [u8; 32],
    _tail: [u8; 16],
}

// SAFETY: Every field consists of integers with no invalid bit patterns.
unsafe impl FromBytes for TimingRequest {}
unsafe impl FromBytes for TimingRequest<16> {}

const _: () = {
    assert!(size_of::<SyncRanges>() == 72);
    assert!(size_of::<Validation>() == 176);
    assert!(offset_of!(Validation, horizontal) == 16);
    assert!(offset_of!(Validation, vertical) == 88);
    assert!(offset_of!(Validation, dsc) == 160);
    assert!(size_of::<StockTiming>() == 48);
    assert!(offset_of!(StockTiming, vertical) == 22);
    assert!(offset_of!(StockTiming, image_size_mm) == 30);
    assert!(offset_of!(StockTiming, properties) == 34);
    assert!(size_of::<IndexRequest>() == 208);
    assert!(size_of::<IndexRequest<16>>() == 224);
    assert!(offset_of!(IndexRequest<16>, index) == 204);
    assert!(size_of::<TimingRequest<16>>() == 304);
    assert!(offset_of!(TimingRequest<16>, timing) == 208);
    assert!(offset_of!(IndexRequest, index) == 188);
    assert!(size_of::<TimingRequest>() == 288);
    assert!(offset_of!(TimingRequest, timing) == 192);
};

struct CText<'a>(&'a mut [u8]);

impl Write for CText<'_> {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        // The reply is zeroed. Reserve the last byte for the C terminator.
        if text.len() >= self.0.len() {
            return Err(fmt::Error);
        }
        let (dst, rest) = core::mem::take(&mut self.0).split_at_mut(text.len());
        dst.copy_from_slice(text.as_bytes());
        self.0 = rest;
        Ok(())
    }
}

fn index(file: &File, request: &Request, abi: super::wire::Abi) -> Status {
    const REPLY_SIZE: usize = 512;
    let req_len = abi.mode_request();
    request.exact((req_len + REPLY_SIZE) as u32)?;
    if request.address.checked_add(u64::from(request.size)).is_none() {
        return Err(EINVAL);
    }
    // Both requests begin with the same selectors and validation prefix.
    // The index is 20 bytes before the reply in both releases.
    let (ids, validation, color, mode_index) = if abi.since_615() {
        let data = request.read::<IndexRequest<16>>()?;
        (data.ids, data.validation, data.color, data.index)
    } else {
        let data = request.read::<IndexRequest>()?;
        (data.ids, data.validation, [0; 16], data.index)
    };
    protocol::validate_mode_index(request.address, request.size, abi.since_615(), ids[0], abi.display(ids[1]), ids[2])?;
    let (pin, info, _) = file.with_state(|state| queries::query_dpy(state, abi, ids))?;

    let mut edid = KBox::<[u8; queries::EDID_CAPACITY]>::zeroed(GFP_KERNEL).map_err(|_| ENOMEM)?;
    let mut reply = KBox::<[u8; REPLY_SIZE]>::zeroed(GFP_KERNEL).map_err(|_| ENOMEM)?;
    let len = pin.read(info.dpy_id, &mut edid[..]);
    let mut mode = NvkmsModeTiming::default();
    if unsafe { nv_rs_nvkms_mode_from_edid(edid.as_ptr(), len, mode_index, &mut mode) } != 0 {
        reply[0] = 1; // End of the list.
    } else {
        reply[236] = u8::from(mode.preferred != 0);
        reply[304..308].copy_from_slice(&u32::from(mode.source).to_ne_bytes());
        if validation.accepts(&mode) && (!abi.since_615() ||
            pin.output_valid(&info, &edid[..len as usize], &color, mode.pixel_clock_khz)) {
            reply[1] = 1;
            reply[8..56].copy_from_slice(StockTiming::encode(&mode).as_bytes());
            let _ = write!(
                CText(&mut reply[56..88]),
                "{}x{}",
                mode.hdisplay,
                mode.vdisplay
            );
            let _ = write!(
                CText(&mut reply[237..301]),
                "{}x{}@{}.{:03}Hz",
                mode.hdisplay,
                mode.vdisplay,
                mode.refresh_mhz / 1000,
                mode.refresh_mhz % 1000,
            );
        }
    }
    drop(pin);
    request.write(req_len, &*reply)
}

fn explicit(file: &File, request: &Request, abi: Abi) -> Status {
    request.exact(abi.validate_mode_size())?;
    let (ids, validation, color, mode, offset) = if abi.since_615() {
        let data = request.read::<TimingRequest<16>>()?;
        (data.ids, data.validation, data.color, data.timing.decode(), size_of::<TimingRequest<16>>())
    } else {
        let data = request.read::<TimingRequest>()?;
        (data.ids, data.validation, [0; 16], data.timing.decode(), size_of::<TimingRequest>())
    };
    let [device, display, dpy] = ids;
    let display = abi.display(display);
    protocol::validate_mode(request.address, request.size, abi, device, display, dpy)?;
    file.with_state(|state| queries::display_slot(state, device, display))?;
    let mut valid = validation.accepts(&mode);
    if valid && (color[4] != 0 || color[12] != 0) {
        let mut edid = KBox::<[u8; queries::EDID_CAPACITY]>::zeroed(GFP_KERNEL).map_err(|_| ENOMEM)?;
        let (pin, info, _) = file.with_state(|state| queries::query_dpy(state, abi, ids))?;
        let len = pin.read(info.dpy_id, &mut edid[..]);
        valid = pin.output_valid(&info, &edid[..len as usize], &color, mode.pixel_clock_khz);
    }
    let mut reply = KBox::<[u8; 360]>::zeroed(GFP_KERNEL).map_err(|_| ENOMEM)?;
    reply[0] = u8::from(valid);
    let length = request.size as usize - offset;
    request.writer(offset, length).write_slice(&reply[..length]).map_err(|error| error.to_errno())
}

fn set_mode(file: &File, request: &Request, abi: Abi) -> Status {
    request.exact(abi.set_mode_size())?;
    let [device, _commit, displays] = request.read::<[u32; 3]>()?;
    protocol::validate_set_mode(request.address, request.size, abi, device, displays)?;
    permissions::require_modeset(file, device)?;
    // The per-display mode request ABI still needs a commit implementation.
    Err(EOPNOTSUPP)
}

pub(super) fn ioctl(file: &File, request: &Request, abi: super::wire::Abi) -> Status {
    match request.command {
        7 => index(file, request, abi),
        8 => explicit(file, request, abi),
        9 => set_mode(file, request, abi),
        _ => Err(EINVAL),
    }
}
