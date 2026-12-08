// SPDX-License-Identifier: MIT

//! Standalone NVKMS connector and display metadata queries.

use super::{check, events::Display, Device, File, Request, State, Status, EINVAL, ENOMEM};
use core::{ffi::c_void, mem::MaybeUninit};
use kernel::{
    alloc::{flags::GFP_KERNEL, KBox, KVBox},
    uaccess::{UserPtr, UserSlice},
};

#[cfg(not(nv_rs_modeset_unified))]
#[path = "modeset_connector_abi.rs"]
mod connector;
#[cfg(nv_rs_modeset_unified)]
use crate::modeset_connectors_native::connector::{Connector, DP, DVI, EDP, HDMI, VGA};
#[cfg(not(nv_rs_modeset_unified))]
use connector::{Connector, DP, DVI, EDP, HDMI, VGA};

const HEADER_SIZE: usize = 12;
pub(super) const EDID_CAPACITY: usize = 2048;
const EDID_OVERRIDE: usize = 22;
const DYNAMIC_REPLY: usize = 0x818;
const DYNAMIC_SIZE: usize = 0x8910;
type Validator = unsafe extern "C" fn(u64, u32, u32, u32, u32) -> i32;

unsafe extern "C" {
    fn nv_rs_nvkms_validate_query_connector_static_data(
        address: u64,
        size: u32,
        device: u32,
        display: u32,
        connector: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_query_connector_dynamic_data(
        address: u64,
        size: u32,
        device: u32,
        display: u32,
        connector: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_query_dpy_static_data(
        address: u64,
        size: u32,
        device: u32,
        display: u32,
        dpy: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_query_dpy_dynamic_data(
        address: u64,
        size: u32,
        device: u32,
        display: u32,
        dpy: u32,
    ) -> i32;
    fn kms_standalone_connector(
        display: *const Display,
        selector: u32,
        by_dpy: bool,
        output: *mut Connector,
    ) -> u32;
    fn kms_standalone_connector_index(display: *const Display, index: u32, legacy: bool) -> u32;
    fn kms_standalone_retain_device(display: *const Display) -> *mut c_void;
    fn kms_standalone_put_device(device: *mut c_void);
    fn kms_standalone_get_edid(
        device: *mut c_void,
        dpy: u32,
        buffer: *mut u8,
        capacity: u32,
        length: *mut u32,
    ) -> i32;
    fn nv_rs_nvkms_edid_base_valid(edid: *const u8, len: u32) -> bool;
    fn nv_rs_nvkms_edid_name(edid: *const u8, len: u32, output: *mut u8, capacity: u32) -> u32;
}

pub(super) fn display_device(state: &State, handle: u32, display: u32) -> Status<Device> {
    let device = state.device(handle).ok_or(EINVAL)?;
    if display != 1 || device.display.is_null() {
        return Err(EINVAL);
    }
    Ok(device)
}

pub(super) fn display_slot(state: &State, handle: u32, display: u32) -> Status<*mut Display> {
    Ok(display_device(state, handle, display)?.display)
}

pub(super) fn display_head(state: &State, handle: u32, display: u32, head: u32) -> Status<Device> {
    let device = display_device(state, handle, display)?;
    if head >= device.heads {
        return Err(EINVAL);
    }
    Ok(device)
}

fn lookup(
    state: &State,
    [device, display, selector]: [u32; 3],
    by_dpy: bool,
) -> Status<(Device, u32, Connector)> {
    let device = display_device(state, device, display)?;
    let mut info = MaybeUninit::uninit();
    // The file lock pins the standalone display and serializes snapshot updates.
    let index =
        unsafe { kms_standalone_connector(device.display, selector, by_dpy, info.as_mut_ptr()) };
    if index == 0 {
        return Err(EINVAL);
    }
    Ok((device, index, unsafe { info.assume_init() }))
}

pub(super) fn connector_digital_signal(
    state: &State,
    device: u32,
    display: u32,
    dpy: u32,
) -> Status<(Device, i64)> {
    let (device, _, connector) = lookup(state, [device, display, dpy], true)?;
    // 580 NvKmsDpyAttributeDigitalSignalValue.
    let signal = match connector.connector_type {
        HDMI | DVI => 1, // TMDS
        VGA => 0,
        _ => 2, // DisplayPort
    };
    Ok((device, signal))
}

fn validate(
    request: &Request,
    validator: Validator,
    [device, display, selector]: [u32; 3],
) -> Status {
    check(unsafe { validator(request.address, request.size, device, display, selector) })
}

fn connector_static(file: &File, request: &Request) -> Status {
    request.exact(44)?;
    let header = request.read()?;
    validate(
        request,
        nv_rs_nvkms_validate_query_connector_static_data,
        header,
    )?;
    let (mut info, type_index, legacy_index, index) = file.with_state(|state| {
        let (device, index, info) = lookup(state, header, false)?;
        Ok::<_, i32>((
            info,
            unsafe { kms_standalone_connector_index(device.display, index - 1, false) },
            unsafe { kms_standalone_connector_index(device.display, index - 1, true) },
            index,
        ))
    })?;
    if info.physical_index == u32::MAX {
        info.physical_index = index - 1;
    }

    // 580 NvKmsConnectorType and NvKmsConnectorSignalFormat.
    let (kind, signal) = match info.connector_type {
        HDMI => (6, 2),
        DVI => (3, 2),
        VGA => (1, 0),
        DP | EDP => (0, 3),
        _ => (10, 5),
    };
    let tags = u32::from_ne_bytes([u8::from(matches!(info.connector_type, DP | EDP)), 0, 1, 0]);
    request.write(
        HEADER_SIZE,
        &[
            info.dpy_id,
            tags,
            legacy_index,
            kind,
            type_index,
            signal,
            info.physical_index,
            0,
        ],
    )
}

fn connector_dynamic(file: &File, request: &Request) -> Status {
    request.exact(20)?;
    let header = request.read()?;
    validate(
        request,
        nv_rs_nvkms_validate_query_connector_dynamic_data,
        header,
    )?;
    file.with_state(|state| lookup(state, header, false))?;
    // detectComplete, followed by the reserved reply fields.
    request.write(HEADER_SIZE, &[1_u8, 0, 0, 0, 0, 0, 0, 0])
}

fn dpy_static(file: &File, request: &Request) -> Status {
    request.exact(92)?;
    let header = request.read()?;
    validate(request, nv_rs_nvkms_validate_query_dpy_static_data, header)?;
    let (_, index, info) = file.with_state(|state| lookup(state, header, true))?;
    let mut reply = [0_u32; 20];
    reply[0] = index;
    reply[1] = u32::from(info.display_type);
    reply[18] = u32::from(info.internal) | (u32::from(info.is_dp_mst) << 8);
    reply[19] = info.possible_heads;
    request.write(HEADER_SIZE, &reply)
}

#[cfg(not(nv_rs_modeset_unified))]
pub(super) struct EdidDevice(*mut c_void);
#[cfg(nv_rs_modeset_unified)]
pub(super) struct EdidDevice(*mut crate::modeset_hw_commit_native::backend::KmsDevice);

impl EdidDevice {
    // The caller holds the file mutex and the display slot is live.
    pub(super) unsafe fn retain(display: *const Display) -> Option<Self> {
        let pin = unsafe { kms_standalone_retain_device(display) };
        (!pin.is_null()).then(|| Self(pin))
    }

    pub(super) fn read(&self, dpy: u32, buffer: &mut [u8]) -> u32 {
        let mut len = 0;
        unsafe {
            kms_standalone_get_edid(
                self.0,
                dpy,
                buffer.as_mut_ptr(),
                buffer.len() as u32,
                &mut len,
            )
        };
        len
    }
}

impl Drop for EdidDevice {
    fn drop(&mut self) {
        unsafe { kms_standalone_put_device(self.0) };
    }
}

fn dpy_dynamic(file: &File, request: &Request) -> Status {
    request.exact((DYNAMIC_REPLY + DYNAMIC_SIZE) as u32)?;
    let header = request.read::<[u8; EDID_OVERRIDE]>()?;
    let word = |offset: usize| {
        u32::from_ne_bytes([
            header[offset],
            header[offset + 1],
            header[offset + 2],
            header[offset + 3],
        ])
    };
    let selector = [word(0), word(4), word(8)];
    validate(
        request,
        nv_rs_nvkms_validate_query_dpy_dynamic_data,
        selector,
    )?;
    let force_connect = header[12] != 0;
    let force_disconnect = header[13] != 0;
    let override_edid = header[14] != 0;
    let ignore_edid = header[15] != 0;
    let override_len = u16::from_ne_bytes([header[20], header[21]]) as usize;
    if override_edid && !(128..=EDID_CAPACITY).contains(&override_len) {
        return Err(EINVAL);
    }
    let (connected, device, kind, type_index) = file.with_state(|state| {
        let (slot, index, info) = lookup(state, selector, true)?;
        let connected = !force_disconnect && (force_connect || info.connected != 0);
        let device = if connected && !ignore_edid && !override_edid {
            unsafe { EdidDevice::retain(slot.display) }
        } else {
            None
        };
        let type_index = unsafe { kms_standalone_connector_index(slot.display, index - 1, false) };
        Ok::<_, i32>((connected, device, info.connector_type, type_index))
    })?;

    let mut edid = KBox::<[u8; EDID_CAPACITY]>::zeroed(GFP_KERNEL).map_err(|_| ENOMEM)?;
    let mut reply = KVBox::<[u8; DYNAMIC_SIZE]>::zeroed(GFP_KERNEL).map_err(|_| ENOMEM)?;
    let mut len = 0;
    if connected && !ignore_edid && override_edid {
        let address = UserPtr::from_addr(request.address as usize).wrapping_byte_add(EDID_OVERRIDE);
        UserSlice::new(address, override_len)
            .reader()
            .read_slice(&mut edid[..override_len])
            .map_err(|error| error.to_errno())?;
        len = override_len as u32;
    } else if let Some(device) = device {
        len = device.read(selector[2], &mut edid[..]);
    }
    // 580 NvKmsQueryDpyDynamicDataReply, with an optional EDID at +0xd1.
    let mut name_len = 0;
    let mut monitor_name = [0u8; 14];
    if (128..=EDID_CAPACITY as u32).contains(&len)
        && unsafe { nv_rs_nvkms_edid_base_valid(edid.as_ptr(), len) }
    {
        name_len =
            unsafe { nv_rs_nvkms_edid_name(edid.as_ptr(), len, monitor_name.as_mut_ptr(), 14) };
        reply[0x86] = edid[22];
        reply[0x87] = edid[21];
        reply[0xce..0xd0].copy_from_slice(&(len as u16).to_ne_bytes());
        reply[0xd0] = 1;
        reply[0xd1..0xd1 + len as usize].copy_from_slice(&edid[..len as usize]);
    }
    let class = match kind {
        DP | EDP => b"DP".as_slice(),
        HDMI => b"HDMI",
        DVI => b"DVI-D",
        VGA => b"VGA",
        _ => b"Unknown",
    };
    let mut name = (name_len as usize).min(13);
    reply[..name].copy_from_slice(&monitor_name[..name]);
    if name != 0 {
        reply[name] = b' ';
        name += 1;
        reply[name] = b'(';
        name += 1;
    }
    reply[name..name + class.len()].copy_from_slice(class);
    name += class.len();
    reply[name] = b'-';
    name += 1;
    let mut digits = [0u8; 10];
    let mut value = type_index;
    let mut count = 0;
    loop {
        digits[count] = b'0' + (value % 10) as u8;
        count += 1;
        value /= 10;
        if value == 0 {
            break;
        }
    }
    while count != 0 {
        count -= 1;
        reply[name] = digits[count];
        name += 1;
    }
    if name_len != 0 {
        reply[name] = b')';
    }
    reply[0x80..0x84].copy_from_slice(&1_620_000_u32.to_ne_bytes());
    reply[0x84] = u8::from(connected);
    if reply[0x86] == 0 || reply[0x87] == 0 {
        reply[0x86..0x88].fill(0);
    }
    request
        .writer(DYNAMIC_REPLY, DYNAMIC_SIZE)
        .write_slice(&reply[..])
        .map_err(|error| error.to_errno())
}

pub(super) fn ioctl(file: &File, request: &Request) -> Status {
    match request.command {
        3 => connector_static(file, request),
        4 => connector_dynamic(file, request),
        5 => dpy_static(file, request),
        6 => dpy_dynamic(file, request),
        _ => Err(EINVAL),
    }
}
