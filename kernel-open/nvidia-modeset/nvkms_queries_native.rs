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
use crate::modeset_connectors_native::connector::{Connector, Signal, DP, DVI, EDP, HDMI, VGA};
#[cfg(not(nv_rs_modeset_unified))]
use connector::{Connector, Signal, DP, DVI, EDP, HDMI, VGA};

const HEADER_SIZE: usize = 12;
pub(super) const EDID_CAPACITY: usize = 2048;
const EDID_OVERRIDE: usize = 22;
const DYNAMIC_REPLY: usize = 0x818;
const MAX_DYNAMIC_SIZE: usize = 0x8918;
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
    let signal = match connector.signal() {
        Signal::Tmds => 1,
        Signal::Vga => 0,
        _ => 2,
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

fn connector_static(file: &File, request: &Request, abi: super::wire::Abi) -> Status {
    request.exact(44)?;
    let mut header = request.read::<[u32; 3]>()?;
    header[1] = abi.display(header[1]);
    validate(
        request,
        nv_rs_nvkms_validate_query_connector_static_data,
        header,
    )?;
    let (info, type_index, legacy_index, index) = file.with_state(|state| {
        let (device, index, info) = lookup(state, header, false)?;
        Ok::<_, i32>((
            info,
            unsafe { kms_standalone_connector_index(device.display, index - 1, false) },
            unsafe { kms_standalone_connector_index(device.display, index - 1, true) },
            index,
        ))
    })?;
    request.write(HEADER_SIZE, &info.static_reply(index - 1, type_index, legacy_index))
}

fn connector_dynamic(file: &File, request: &Request, abi: super::wire::Abi) -> Status {
    request.exact(20)?;
    let mut header = request.read::<[u32; 3]>()?;
    header[1] = abi.display(header[1]);
    validate(
        request,
        nv_rs_nvkms_validate_query_connector_dynamic_data,
        header,
    )?;
    file.with_state(|state| lookup(state, header, false))?;
    // detectComplete, followed by the reserved reply fields.
    request.write(HEADER_SIZE, &[1_u8, 0, 0, 0, 0, 0, 0, 0])
}

fn dpy_static(file: &File, request: &Request, abi: super::wire::Abi) -> Status {
    request.exact(if abi.since_615() { 96 } else { 92 })?;
    let [handle, display, mask] = request.read::<[u32; 3]>()?;
    let display = abi.display(display);
    super::wire::protocol::validate_query_dpy_static_data(
        request.address, request.size, abi.since_615(), handle, display, mask,
    )?;
    let (index, info) = file.with_state(|state| {
        let slot = display_device(state, handle, display)?;
        // SAFETY: the file lock pins the checked display slot.
        unsafe { &*slot.display }.connector_by_mask(mask).ok_or(EINVAL)
    })?;
    let mut reply = [0_u32; 21];
    reply[0] = index;
    reply[1] = u32::from(info.display_type);
    reply[18] = u32::from(info.internal) | (u32::from(info.is_dp_mst) << 8);
    reply[19] = info.possible_heads;
    if abi.since_615() {
        request.write(HEADER_SIZE, &reply)
    } else {
        request.write(HEADER_SIZE, reply.first_chunk::<20>().ok_or(EINVAL)?)
    }
}

#[cfg(not(nv_rs_modeset_unified))]
pub(super) struct RetainedDevice(*mut c_void);
#[cfg(nv_rs_modeset_unified)]
pub(super) struct RetainedDevice(*mut crate::modeset_hw_commit_native::backend::KmsDevice);

unsafe extern "Rust" {
    safe fn nv_rs_nvkms_edid_base_valid(edid: &[u8]) -> bool;
    safe fn nv_rs_nvkms_edid_name(edid: &[u8], output: &mut [u8; 14]) -> usize;
    safe fn nv_rs_nvkms_output_bpc(edid: &[u8], dp: bool, color: &[u8; 16]) -> Result<Option<u32>, i32>;
}

impl RetainedDevice {
    pub(super) fn core_class(&self) -> u32 {
        // SAFETY: the retained device owns its display until Drop.
        unsafe { &*self.0 }.core_class()
    }

    pub(super) fn output_valid(&self, info: &Connector, edid: &[u8], color: &[u8; 16], khz: u32) -> bool {
        match nv_rs_nvkms_output_bpc(edid, info.signal() == Signal::Dp, color) {
            Err(_) => false,
            Ok(None) => true,
            // SAFETY: retain pins the display device until Drop.
            Ok(Some(depth)) => unsafe { &*self.0 }.output_fits(info, edid, khz, depth == 10),
        }
    }

    // The caller holds the file mutex and the display slot is live.
    pub(super) unsafe fn retain(display: *const Display) -> Option<Self> {
        let pin = unsafe { kms_standalone_retain_device(display) };
        (!pin.is_null()).then(|| Self(pin))
    }

    #[cfg(nv_rs_modeset_unified)]
    pub(super) fn frame_crc(&self, head: u32) -> Result<crate::crc::FrameCrc, i32> {
        // SAFETY: The retained device cannot close until this reference drops.
        unsafe { &*self.0 }.frame_crc(head)
    }

    #[cfg(nv_rs_modeset_unified)]
    pub(super) fn busy_base_channels(&self, selected: [u32; 4]) -> [u32; 4] {
        // SAFETY: retain obtained a non-null device reference held until Drop.
        unsafe { &*self.0 }.busy_base_channels(selected)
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

impl Drop for RetainedDevice {
    fn drop(&mut self) {
        unsafe { kms_standalone_put_device(self.0) };
    }
}

fn display_name(reply: &mut [u8], kind: u32, type_index: u32, monitor_name: &[u8]) {
    let class = match kind {
        DP | EDP => b"DP".as_slice(),
        HDMI => b"HDMI",
        DVI => b"DVI-D",
        VGA => b"VGA",
        _ => b"Unknown",
    };
    let mut name = monitor_name.len().min(13);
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
    if !monitor_name.is_empty() {
        reply[name] = b')';
    }
}

/// R620 kept the dispHandle word but these two queries address the device
/// directly. Resolve the connector and acquire its KMS reference while the
/// same slot is pinned by the file lock. Static queries still use lookup.
pub(super) fn query_dpy(
    state: &State,
    abi: super::wire::Abi,
    [handle, display, mask]: [u32; 3],
) -> Status<(RetainedDevice, Connector, u32)> {
    let display = abi.display(display);
    let slot = display_device(state, handle, display)?;
    if slot.heads == 0 || mask == 0 {
        return Err(EINVAL);
    }
    // SAFETY: display_device checked the pointer. The file lock excludes
    // connector changes and slot removal until retain has succeeded.
    let (info, ordinal) = unsafe { &*slot.display }.dpy_by_mask(mask).ok_or(EINVAL)?;
    // SAFETY: the same live slot owns this display until the lock drops.
    let device = unsafe { RetainedDevice::retain(slot.display) }.ok_or(EINVAL)?;
    Ok((device, info, ordinal))
}

fn dpy_dynamic(file: &File, request: &Request, abi: super::wire::Abi) -> Status {
    let (size, length, buffer) = abi.dynamic_layout();
    request.exact((DYNAMIC_REPLY + size) as u32)?;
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
    if request.address.checked_add(u64::from(request.size)).is_none() {
        return Err(EINVAL);
    }
    super::wire::protocol::validate_query_dpy_dynamic_data(
        request.address, request.size, abi.since_615(), selector[0], abi.display(selector[1]), selector[2],
    )?;
    let force_connect = header[12] != 0;
    let force_disconnect = header[13] != 0;
    let override_edid = header[14] != 0;
    let ignore_edid = header[15] != 0;
    let override_len = u16::from_ne_bytes([header[20], header[21]]) as usize;
    if override_edid && !(128..=EDID_CAPACITY).contains(&override_len) {
        return Err(EINVAL);
    }
    let (device, info, type_index) = file.with_state(|state| query_dpy(state, abi, selector))?;
    let connected = !force_disconnect && (force_connect || info.connected != 0);
    let mut edid = KBox::<[u8; EDID_CAPACITY]>::zeroed(GFP_KERNEL).map_err(|_| ENOMEM)?;
    let mut len = if connected && !ignore_edid && !override_edid {
        device.read(info.dpy_id, &mut edid[..])
    } else {
        0
    };
    // User memory can fault. Finish the hardware access before any user
    // copy, including an override that still required a live display.
    drop(device);
    let mut reply = KVBox::<[u8; MAX_DYNAMIC_SIZE]>::zeroed(GFP_KERNEL).map_err(|_| ENOMEM)?;
    if connected && !ignore_edid && override_edid {
        let address = UserPtr::from_addr(request.address as usize).wrapping_byte_add(EDID_OVERRIDE);
        UserSlice::new(address, override_len)
            .reader()
            .read_slice(&mut edid[..override_len])
            .map_err(|error| error.to_errno())?;
        len = override_len as u32;
    }
    let mut name_len = 0;
    let mut monitor_name = [0u8; 14];
    if (128..=EDID_CAPACITY as u32).contains(&len)
        && nv_rs_nvkms_edid_base_valid(&edid[..len as usize])
    {
        name_len = nv_rs_nvkms_edid_name(&edid[..len as usize], &mut monitor_name);
        reply[0x86] = edid[22];
        reply[0x87] = edid[21];
        reply[length..length + 2].copy_from_slice(&(len as u16).to_ne_bytes());
        reply[length + 2] = 1;
        reply[buffer..buffer + len as usize].copy_from_slice(&edid[..len as usize]);
    }
    let used = name_len.min(monitor_name.len());
    display_name(&mut reply[..0x80], info.connector_type, type_index, &monitor_name[..used]);
    reply[0x80..0x84].copy_from_slice(&1_620_000_u32.to_ne_bytes());
    reply[0x84] = u8::from(connected);
    if reply[0x86] == 0 || reply[0x87] == 0 {
        reply[0x86..0x88].fill(0);
    }
    request
        .writer(DYNAMIC_REPLY, size)
        .write_slice(&reply[..size])
        .map_err(|error| error.to_errno())
}

pub(super) fn ioctl(file: &File, request: &Request, abi: super::wire::Abi) -> Status {
    match request.command {
        3 => connector_static(file, request, abi),
        4 => connector_dynamic(file, request, abi),
        5 => dpy_static(file, request, abi),
        6 => dpy_dynamic(file, request, abi),
        _ => Err(EINVAL),
    }
}
