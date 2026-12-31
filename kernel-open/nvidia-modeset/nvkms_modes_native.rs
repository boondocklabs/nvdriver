// SPDX-License-Identifier: MIT

//! Standalone NVKMS mode queries and explicit validation for 580, 615, 620 and 621.

use super::{
    permissions, queries,
    wire::{protocol, Abi},
    File, Request, Status, EINVAL, ENOMEM, EPERM,
};
use core::{
    fmt::{self, Write},
    mem::{offset_of, size_of},
};
use kernel::{
    alloc::{flags::GFP_KERNEL, KBox, KVVec},
    transmute::{AsBytes, FromBytes},
    uaccess::{UserPtr, UserSlice},
};

#[path = "../../src/nvidia/src/nvkms/mode_timing.rs"]
mod timing;
use timing::{
    NvkmsModeTiming, MAX_DISPLAY_HEIGHT, MAX_DISPLAY_WIDTH, MAX_PIXEL_CLOCK_KHZ,
    MODE_FLAG_INTERLACE, MODE_FLAG_NHSYNC, MODE_FLAG_NVSYNC, MODE_FLAG_PHSYNC, MODE_FLAG_PVSYNC,
};

unsafe extern "Rust" {
    safe fn nv_rs_nvkms_edid_sync_limits(edid: &[u8]) -> Option<[u32; 4]>;
    safe fn nv_rs_nvkms_mode_from_edid(edid: &[u8], index: u32) -> Option<NvkmsModeTiming>;
    safe fn nv_rs_nvkms_mode_validate(
        timing: &NvkmsModeTiming,
        width: u32,
        height: u32,
        clock: u32,
    ) -> Result<(), i32>;
}

#[repr(C)]
struct SyncRanges {
    _flags: u32,
    count: u32,
    bounds: [[u32; 2]; 8],
}

// SAFETY: The 72-byte wire image consists entirely of 32-bit integers.
unsafe impl AsBytes for SyncRanges {}

impl SyncRanges {
    fn resolve(&mut self, ignore: bool, min: u32, max: u32, fallback: [u32; 2]) {
        if matches!(self._flags, 1 | 3) {
            if self.count >= 8
                || self.bounds[..self.count as usize]
                    .iter()
                    .any(|&[hi, lo]| hi == 0 || hi < lo)
            {
                self._flags = 0;
                self.bounds = [[0; 2]; 8];
            } else if self._flags == 1 {
                return;
            }
        }
        if !ignore && min != 0 && max != 0 {
            self._flags = 2;
            self.bounds[0] = [max, min];
        } else if self._flags == 3 {
            return;
        } else {
            self._flags = 4;
            self.bounds[0] = fallback;
        }
        self.count = 1;
    }

    fn allows(&self, frequency: u64) -> bool {
        if !matches!(self._flags, 1 | 3) {
            return true;
        }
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
    max_depth: [u8; 8],
}

impl Validation {
    fn resolve(&mut self, edid: &[u8], out: &mut [u8]) {
        let [h0, h1, v0, v1] = nv_rs_nvkms_edid_sync_limits(edid).unwrap_or_default();
        let ignore = self._ignore_edid & 255 != 0;
        self.horizontal.resolve(ignore, h0, h1, [55_000, 28_000]);
        self.vertical.resolve(ignore, v0, v1, [72_000, 43_000]);
        out[..4].copy_from_slice(&self._ignore_edid.to_ne_bytes());
        out[4..76].copy_from_slice(self.horizontal.as_bytes());
        out[76..148].copy_from_slice(self.vertical.as_bytes());
    }

    fn usage(&self, class: u32, out: &mut [u8]) {
        const DEPTH: [u8; 36] = [
            8, 16, 15, 16, 32, 24, 32, 30, 32, 24, 64, 64, 128, 16, 16, 24, 24, 16, 16, 12, 12, 30,
            30, 20, 20, 15, 15, 36, 36, 24, 24, 18, 18, 24, 12, 64,
        ];
        let evo = class != 0 && class < 0xc37d;
        for (layer, row) in out.chunks_exact_mut(24).enumerate() {
            let mut formats: u64 = match (evo, layer) {
                (true, 1) => 0x8_0000_0cf6,
                (true, 2..) => 0,
                _ if class >= 0xc57d => 0x9_ffff_efff,
                _ => 0x8_0000_0fff,
            };
            if self.max_depth[layer] != 0 {
                for (bit, &depth) in DEPTH.iter().enumerate() {
                    if depth > self.max_depth[layer] {
                        formats &= !(1 << bit);
                    }
                }
            }
            if formats == 0 {
                continue;
            }
            row[0] = 1;
            row[4..6].copy_from_slice(&1024u16.to_ne_bytes());
            row[6..8].copy_from_slice(&1024u16.to_ne_bytes());
            row[8] = u8::from(!evo);
            row[16..].copy_from_slice(&formats.to_ne_bytes());
        }
    }

    fn accepts(&self, mode: &NvkmsModeTiming, wire: &StockTiming) -> bool {
        if (wire.properties[6] != 0 && wire.properties[0] != 0)
            || self.stereo != 0
            || self.dsc > 2
            || (self.dsc_bpp_x16 != 0 && !(128..=512).contains(&self.dsc_bpp_x16))
            || nv_rs_nvkms_mode_validate(
                mode,
                MAX_DISPLAY_WIDTH,
                MAX_DISPLAY_HEIGHT,
                MAX_PIXEL_CLOCK_KHZ,
            ).is_err()
        {
            return false;
        }
        // Timing validation above established ordered, nonzero totals.
        let clock_hz = wire.clock_hz;
        let htotal = u64::from(mode.htotal);
        let Some(horizontal_hz) = clock_hz
            .checked_add(htotal / 2)
            .unwrap_or(clock_hz)
            .checked_div(htotal)
        else {
            return false;
        };
        (self._reserved & (1 << 2) != 0 || self.horizontal.allows(horizontal_hz))
            && (self._reserved & (1 << 3) != 0 || self.vertical.allows(u64::from(wire.refresh_mhz)))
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
        if wire.clock_hz == 25_180_000
            && mode.flags & 0x1f == 0xa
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
    tail: [u8; 16],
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
    tail: [u8; 16],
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
        let count = text.len().min(self.0.len().saturating_sub(1));
        let (dst, rest) = core::mem::take(&mut self.0).split_at_mut(count);
        dst.copy_from_slice(&text.as_bytes()[..count]);
        self.0 = rest;
        Ok(())
    }
}

fn describe(mode: &NvkmsModeTiming, reply: &mut [u8]) {
    let _ = write!(
        CText(&mut reply[56..88]),
        "{}x{}",
        mode.hdisplay,
        mode.vdisplay
    );
    if mode.cta_vic > 1 {
        let _ = write!(
            CText(&mut reply[237..301]),
            "CTA-861G:#{:3}:{:5}x{:4}x{:3}.{:03}Hz/{}",
            mode.cta_vic,
            mode.hdisplay,
            mode.vdisplay,
            mode.refresh_mhz / 1000,
            mode.refresh_mhz % 1000,
            if mode.flags & MODE_FLAG_INTERLACE != 0 {
                'I'
            } else {
                'P'
            }
        );
    }
}

struct InfoRequest {
    capacity: usize,
    address: u64,
}

impl InfoRequest {
    fn parse(tail: [u8; 16]) -> Status<Self> {
        let capacity = u32::from_ne_bytes([tail[0], tail[1], tail[2], tail[3]]) as usize;
        let address = u64::from_ne_bytes([
            tail[8], tail[9], tail[10], tail[11], tail[12], tail[13], tail[14], tail[15],
        ]);
        if capacity > 2048 || address.checked_add(capacity as u64).is_none() {
            return Err(-(kernel::bindings::EPERM as i32));
        }
        Ok(Self { capacity, address })
    }

    #[inline(never)]
    fn write(&self, wire: &StockTiming, indexed: bool, valid: bool, color_ok: bool) -> Status<u32> {
        if self.capacity == 0 || (!indexed && self.capacity == 1) {
            return Ok(0);
        }
        let mut text = KBox::<[u8; 2048]>::zeroed(GFP_KERNEL).map_err(|_| ENOMEM)?;
        let mut output = CText(&mut text[..self.capacity]);
        let [x, xs, xe, xt, _] = wire.horizontal;
        let [y, ys, ye, yt] = wire.vertical;
        let flags = &wire.properties;
        let mut khz = wire.clock_hz.checked_add(500).unwrap_or(wire.clock_hz) / 1000;
        let suffix = if flags[6] == 0 {
            ""
        } else {
            khz >>= 1;
            " (HDMI 3D)"
        };
        let adjusted = khz + 4;
        let _ = writeln!(
            output,
            "{x} x {y} @ {} Hz{suffix}",
            (u64::from(wire.refresh_mhz) + 500) / 1000
        );
        let _ = writeln!(
            output,
            "  Pixel Clock      : {}.{:02} MHz{suffix}",
            adjusted / 1000,
            adjusted % 1000 / 10
        );
        let _ = writeln!(output, "  HRes, HSyncStart : {x:4}, {xs:4}");
        let _ = writeln!(output, "  HSyncEnd, HTotal : {xe:4}, {xt:4}");
        let _ = writeln!(output, "  VRes, VSyncStart : {y:4}, {ys:4}");
        let _ = writeln!(output, "  VSyncEnd, VTotal : {ye:4}, {yt:4}");
        let _ = output.write_str("  Sync Polarity    : ");
        for (value, name) in flags[2..6].iter().zip(["+H ", "-H ", "+V ", "-V "]) {
            if *value != 0 {
                let _ = output.write_str(name);
            }
        }
        let _ = output.write_str("\n");
        if flags[0] != 0 || flags[1] != 0 {
            let extra = if flags[1] == 0 {
                "Interlace"
            } else if flags[0] == 0 {
                "DoubleScan"
            } else {
                "Interlace DoubleScan"
            };
            let _ = writeln!(output, "  Extra            : {extra}");
        }
        if !valid {
            let reason = if color_ok {
                "Mode validation constraints failed"
            } else {
                "Requested output color is unsupported"
            };
            let _ = writeln!(output, "Mode is rejected: {reason}.");
        }
        let count = self.capacity - output.0.len() + 1;
        Request {
            address: self.address,
            size: count as u32,
            command: 0,
        }
        .writer(0, count)
        .write_slice(&text[..count])
        .map_err(|err| err.to_errno())?;
        Ok(count as u32)
    }
}

fn index(file: &File, request: &Request, abi: super::wire::Abi) -> Status {
    const REPLY_SIZE: usize = 512;
    let req_len = abi.mode_request();
    request.exact((req_len + REPLY_SIZE) as u32)?;
    if request
        .address
        .checked_add(u64::from(request.size))
        .is_none()
    {
        return Err(EINVAL);
    }
    // Both requests begin with the same selectors and validation prefix.
    // The index is 20 bytes before the reply in both releases.
    let (ids, mut validation, color, mode_index, tail) = if abi.since_615() {
        let data = request.read::<IndexRequest<16>>()?;
        (data.ids, data.validation, data.color, data.index, data.tail)
    } else {
        let data = request.read::<IndexRequest>()?;
        (data.ids, data.validation, [0; 16], data.index, data.tail)
    };
    let detail = InfoRequest::parse(tail)?;
    protocol::validate_mode_index(
        request.address,
        request.size,
        abi.since_615(),
        ids[0],
        abi.display(ids[1]),
        ids[2],
    )?;
    let (pin, info, _) = file.with_state(|state| queries::query_dpy(state, abi, ids))?;

    let mut edid = KBox::<[u8; queries::EDID_CAPACITY]>::zeroed(GFP_KERNEL).map_err(|_| ENOMEM)?;
    let mut reply = KBox::<[u8; REPLY_SIZE]>::zeroed(GFP_KERNEL).map_err(|_| ENOMEM)?;
    let len = pin.read(info.dpy_id, &mut edid[..]);
    let edid = edid.get(..len as usize).ok_or(EINVAL)?;
    if let Some(mode) = nv_rs_nvkms_mode_from_edid(edid, mode_index) {
        reply[236] = u8::from(mode.preferred != 0);
        reply[304..308].copy_from_slice(&u32::from(mode.source).to_ne_bytes());
        let wire = StockTiming::encode(&mode);
        validation.resolve(edid, &mut reply[88..236]);
        let color_ok =
            !abi.since_615() || pin.output_valid(&info, edid, &color, mode.pixel_clock_khz);
        let valid = color_ok && validation.accepts(&mode, &wire);
        reply[1] = u8::from(valid);
        reply[8..56].copy_from_slice(wire.as_bytes());
        describe(&mode, &mut reply[..]);
        if valid {
            validation.usage(pin.core_class(), &mut reply[312..504]);
        }
        drop(pin);
        reply[308..312].copy_from_slice(&detail.write(&wire, true, valid, color_ok)?.to_ne_bytes());
    } else {
        drop(pin);
        reply[0] = 1; // End of the list.
    }
    request.write(req_len, &*reply)
}

fn explicit(file: &File, request: &Request, abi: Abi) -> Status {
    request.exact(abi.validate_mode_size())?;
    let (ids, mut validation, color, wire, tail, offset) = if abi.since_615() {
        let data = request.read::<TimingRequest<16>>()?;
        (
            data.ids,
            data.validation,
            data.color,
            data.timing,
            data.tail,
            size_of::<TimingRequest<16>>(),
        )
    } else {
        let data = request.read::<TimingRequest>()?;
        (
            data.ids,
            data.validation,
            [0; 16],
            data.timing,
            data.tail,
            size_of::<TimingRequest>(),
        )
    };
    let [device, display, dpy] = ids;
    let display = abi.display(display);
    protocol::validate_mode(request.address, request.size, abi, device, display, dpy)?;
    let mode = wire.decode();
    let detail = InfoRequest::parse(tail)?;
    let mut edid = KBox::<[u8; queries::EDID_CAPACITY]>::zeroed(GFP_KERNEL).map_err(|_| ENOMEM)?;
    let (pin, info, _) = file.with_state(|state| queries::query_dpy(state, abi, ids))?;
    let len = pin.read(info.dpy_id, &mut edid[..]);
    let edid = &edid[..len as usize];
    let mut reply = KBox::<[u8; 360]>::zeroed(GFP_KERNEL).map_err(|_| ENOMEM)?;
    validation.resolve(edid, &mut reply[4..152]);
    let timing_ok = validation.accepts(&mode, &wire);
    let color_ok = !timing_ok || !abi.since_615() || (color[4] == 0 && color[12] == 0)
        || pin.output_valid(&info, edid, &color, mode.pixel_clock_khz);
    let valid = timing_ok && color_ok;
    if valid {
        validation.usage(pin.core_class(), &mut reply[160..352]);
    }
    drop(pin);
    reply[152..156].copy_from_slice(&detail.write(&wire, false, valid, color_ok)?.to_ne_bytes());
    reply[0] = u8::from(valid);
    let length = request.size as usize - offset;
    request
        .writer(offset, length)
        .write_slice(&reply[..length])
        .map_err(|error| error.to_errno())
}

// R580 exposes one subdevice. Read the full request outside the ownership
// locks and keep just the five masks for the one selectable subdevice.
fn set_mode_status(
    displays: u32,
    targets: [u32; 5],
    heads: u32,
    mut authorized: impl FnMut(u32, u32) -> bool,
    mut connected: impl FnMut(u32) -> bool,
    reply: &mut [u8],
) -> Status {
    let mut rc = Ok(());
    if displays & !1 != 0 {
        reply[0] = 1; // INVALID_REQUESTED_DISPS_BITMASK
        rc = Err(EPERM);
    }
    if displays & 1 == 0 {
        return rc;
    }
    if targets[0] & !15 != 0 {
        reply[8] = 1;
        rc = Err(EPERM);
    }
    for head in 0..4 {
        if targets[0] & (1 << head) == 0 {
            continue;
        }
        if head >= heads {
            reply[8] = 1; // INVALID_REQUESTED_HEADS_BITMASK
            rc = Err(EPERM);
            continue;
        }
        let field = 16 + head as usize * 0x1f0;
        let mut remaining = targets[1 + head as usize];
        let mut permitted = true;
        let mut known = true;
        loop {
            let bit = if remaining == 0 {
                u32::MAX
            } else {
                remaining & remaining.wrapping_neg()
            };
            permitted &= authorized(head, bit);
            if remaining != 0 {
                known &= connected(bit);
            }
            remaining &= !bit;
            if remaining == 0 {
                break;
            }
        }
        if !permitted || !known {
            reply[field] = if !permitted { 7 } else { 2 };
            rc = Err(EPERM);
        }
    }
    rc
}

fn set_mode(file: &File, request: &Request, abi: Abi) -> Status {
    const REQUEST: usize = 155_992;
    const REPLY: usize = 15_944;
    const STRIDE: usize = 0x4c28;
    let missing = -(kernel::bindings::ENODEV as i32);
    request.exact(abi.set_mode_size())?;
    let [handle, commit, displays] = request.read::<[u32; 3]>()?;
    protocol::validate_set_mode(request.address, request.size, abi, handle, displays)?;
    permissions::require_modeset(file, handle)?;
    let mut targets = [0u32; 5];
    let mut scratch = KVVec::new();
    if abi == Abi::R580 {
        let mut reader = UserSlice::new(
            UserPtr::from_addr(request.address as usize).wrapping_byte_add(12),
            REQUEST - 12,
        )
        .reader();
        scratch
            .resize(STRIDE + 4, 0u8, GFP_KERNEL)
            .map_err(|_| ENOMEM)?;
        let mut offset = 12;
        for sd in 0..8 {
            let end = if sd == 7 {
                REQUEST
            } else {
                16 + (sd + 1) * STRIDE
            };
            reader
                .read_slice(&mut scratch[..end - offset])
                .map_err(|_| EPERM)?;
            if sd == 0 {
                let word = |i: usize| {
                    u32::from_ne_bytes([scratch[i], scratch[i + 1], scratch[i + 2], scratch[i + 3]])
                };
                targets[0] = word(4);
                for (head, mask) in targets[1..].iter_mut().enumerate() {
                    *mask = word(12 + head * 0x1308);
                }
            }
            offset = end;
        }
        scratch[..REPLY].fill(0);
    }
    let applied = {
        let _owner = super::owner_lock();
        file.with_state(|state| {
            let dev = state.device(handle).ok_or(EINVAL)?;
            if state.abi.current() != abi || dev.display.is_null() {
                return Err(EINVAL);
            }
            permissions::check_display_permission(file, dev, false)?;
            // SAFETY: the file lock keeps the slot and its connector snapshot alive.
            let display = unsafe { &*dev.display };
            if abi == Abi::R580 {
                let limited = commit as u8 != 0
                    && permissions::require_sub_owner(state, file, handle).is_err();
                set_mode_status(
                    displays,
                    targets,
                    dev.heads,
                    |head, bit| !limited || permissions::head_allowed(file, dev, 1, head, bit, 0),
                    |bit| display.connector_by_mask(bit).is_some(),
                    &mut scratch[..REPLY],
                )?;
            } else if displays & !1 != 0 {
                return Err(EINVAL);
            }
            // Actual commits still go through DRM atomic. Do not report
            // successful hardware changes for a validation-only chardev.
            if commit as u8 != 0 || !display.flip_ready() {
                return Err(missing);
            }
            Ok(())
        })
    };
    if abi == Abi::R580 && (applied.is_ok() || applied == Err(EPERM)) {
        request
            .writer(REQUEST, REPLY)
            .write_slice(&scratch[..REPLY])
            .map_err(|_| EPERM)?;
    }
    applied
}

pub(super) fn ioctl(file: &File, request: &Request, abi: super::wire::Abi) -> Status {
    match request.command {
        7 => index(file, request, abi),
        8 => explicit(file, request, abi),
        9 => set_mode(file, request, abi),
        _ => Err(EINVAL),
    }
}
