// SPDX-License-Identifier: MIT

//! Display connector discovery and EDID retrieval through NV0073.

use core::{ffi::c_void, mem::size_of, ptr};
use kernel::{
    alloc::{flags::GFP_KERNEL, KBox},
    bindings,
};

const EINVAL: i32 = -(bindings::EINVAL as i32);
const ENODATA: i32 = -(bindings::ENODATA as i32);
const ENOMEM: i32 = -(bindings::ENOMEM as i32);
const DISP_COMMON: u32 = 0x0008_0003;
const GET_SUPPORTED: u32 = 0x0073_0107;
const GET_CONNECT_STATE: u32 = 0x0073_0108;
const GET_TYPE: u32 = 0x0073_0240;
const GET_EDID: u32 = 0x0073_0245;
const GET_CONNECTOR: u32 = 0x0073_0250;
const NOT_READY: u32 = 0x55;
const EDID_BLOCK: usize = 128;
const EDID_CAPACITY: usize = 2048;

#[path = "modeset_connector_abi.rs"]
pub(crate) mod connector;
use connector::{Connector, OutputResource, DP, DVI, EDP, HDMI, VGA};

static VIRTUAL_EDID: [u8; EDID_BLOCK] = [
    0x00, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x00, 0x3a, 0xd6, 0x01, 0x00, 0x01, 0x00, 0x00, 0x00,
    0x01, 0x24, 0x01, 0x04, 0xa5, 0x35, 0x1e, 0x78, 0x02, 0xee, 0x95, 0xa3, 0x54, 0x4c, 0x99, 0x26,
    0x0f, 0x50, 0x54, 0x21, 0x08, 0x00, 0xd1, 0xc0, 0x81, 0xc0, 0x81, 0x80, 0x95, 0x00, 0xb3, 0x00,
    0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x02, 0x3a, 0x80, 0x18, 0x71, 0x38, 0x2d, 0x40, 0x58, 0x2c,
    0x45, 0x00, 0x0f, 0x28, 0x21, 0x00, 0x00, 0x1e, 0x00, 0x00, 0x00, 0xfd, 0x00, 0x30, 0x90, 0x1e,
    0xa0, 0x20, 0x00, 0x0a, 0x20, 0x20, 0x20, 0x20, 0x20, 0x20, 0x00, 0x00, 0x00, 0xfc, 0x00, 0x4e,
    0x56, 0x44, 0x52, 0x49, 0x56, 0x45, 0x52, 0x20, 0x44, 0x50, 0x0a, 0x20, 0x00, 0x00, 0x00, 0x10,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xee,
];

impl Connector {
    fn dp(id: u32, heads: u32) -> Self {
        Self {
            dpy_id: id,
            physical_index: 0,
            sor_index: 0,
            possible_heads: heads,
            connector_type: DP,
            connected: 1,
            is_dp_mst: 0,
            internal: 0,
            display_type: 2,
            physical_location: u32::MAX,
            output: OutputResource::default(),
            boot_head_mask: 0,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct ConnectorMapping {
    index: u32,
    kind: u32,
    location: u32,
}

#[repr(C)]
#[derive(Default)]
struct ConnectorData {
    subdevice: u32,
    display_id: u32,
    flags: u32,
    ddc_partners: u32,
    count: u32,
    connectors: [ConnectorMapping; 4],
    platform: u32,
}

#[repr(C)]
struct Edid {
    subdevice: u32,
    display_id: u32,
    size: u32,
    flags: u32,
    bytes: [u8; EDID_CAPACITY],
}

const _: () = {
    assert!(size_of::<ConnectorData>() == 72);
    assert!(size_of::<Edid>() == 2064);
};

unsafe extern "C" {
    fn kms_rm_control(
        client: u32,
        object: u32,
        command: u32,
        params: *mut c_void,
        size: u32,
    ) -> u32;
    fn nv_rs_modeset_virtual_display() -> bool;
}

fn control<T>(client: u32, command: u32, params: &mut T) -> u32 {
    unsafe {
        kms_rm_control(
            client,
            DISP_COMMON,
            command,
            ptr::from_mut(params).cast(),
            size_of::<T>() as u32,
        )
    }
}

fn connector_type(mapping: u32, display: u32) -> (u32, u8) {
    match mapping {
        0x47 => (EDP, 1),
        0x46 => (DP, 0),
        0x61 | 0x63 => (HDMI, 0),
        0x30 | 0x31 => (DVI, 0),
        0x00 => (VGA, 0),
        _ if display == 1 => (VGA, 0),
        _ => (DP, 0),
    }
}

fn detect_connected(client: u32, supported: u32) -> u32 {
    for _ in 0..5 {
        let mut response = [0, 0, supported, 0];
        match control(client, GET_CONNECT_STATE, &mut response) {
            0 => return response[2],
            NOT_READY => {
                let ms = if response[3] == 0 {
                    20
                } else {
                    response[3].min(100)
                };
                unsafe { bindings::msleep(ms) };
            }
            _ => break,
        }
    }
    0
}

#[no_mangle]
pub(crate) unsafe extern "C" fn kms_query_connectors_native(
    client: u32,
    gpu: u32,
    heads: u32,
    max_sors: u32,
    ready: bool,
    channels: bool,
    physical: *mut bool,
    output: *mut Connector,
    capacity: u32,
    output_count: *mut u32,
) -> i32 {
    if output.is_null() || output_count.is_null() || physical.is_null() || capacity == 0 {
        return EINVAL;
    }
    let mut supported = [0u32; 3];
    let mut mask = if ready && control(client, GET_SUPPORTED, &mut supported) == 0 {
        supported[1]
    } else {
        0
    };
    // A real output without display channels cannot latch a commit. Report
    // physical presence to suppress virtual fallback, but expose no outputs.
    if mask != 0 && !channels {
        unsafe {
            physical.write(true);
            output_count.write(0);
        }
        return 0;
    }
    let connected = if mask != 0 {
        detect_connected(client, mask)
    } else {
        0
    };
    let possible_heads = u32::MAX
        .checked_shr(32u32.saturating_sub(heads))
        .unwrap_or(0);
    let sors = if max_sors == 0 { 4 } else { max_sors };

    let mut count = 0u32;
    while mask != 0 && count < capacity {
        let id = 1u32 << mask.trailing_zeros();
        mask &= !id;
        let mut panel = [0, id, 0];
        let type_known = control(client, GET_TYPE, &mut panel) == 0;
        let mut data = ConnectorData {
            display_id: id,
            ..ConnectorData::default()
        };
        let has_mapping = control(client, GET_CONNECTOR, &mut data) == 0 && data.count != 0;
        let mapping = data.connectors[0];
        let (kind, internal) = connector_type(if has_mapping { mapping.kind } else { 0 }, panel[2]);
        let connector = Connector {
            physical_index: if has_mapping { mapping.index } else { u32::MAX },
            physical_location: if has_mapping { mapping.location } else { u32::MAX },
            output: OutputResource::query(id, |command, params| control(client, command, params)),
            sor_index: count % sors,
            connected: u8::from(connected & id != 0),
            connector_type: kind,
            internal,
            display_type: if type_known { panel[2] as u8 } else { 0 },
            ..Connector::dp(id, possible_heads)
        };
        unsafe { output.add(count as usize).write(connector) };
        count = count.wrapping_add(1);
    }

    unsafe { physical.write(count != 0) };
    if count == 0 && unsafe { nv_rs_modeset_virtual_display() } {
        let virtual_count = if gpu == 0 { heads.min(4) } else { 1 }.min(capacity);
        for index in 0..virtual_count {
            let mut connector = Connector::dp(1 << index, possible_heads);
            connector.physical_index = index;
            connector.sor_index = index;
            unsafe { output.add(index as usize).write(connector) };
        }
        count = virtual_count;
    }
    unsafe { output_count.write(count) };
    0
}

/// Consume the RM response under the connector lock without placing a
/// 2 KiB EDID on the kernel stack or copying it for validation.
pub(crate) fn with_physical_edid<T>(
    client: u32, display_id: u32, capacity: u32, consume: impl FnOnce(&[u8]) -> T,
) -> Result<T, i32> {
    let mut reply = KBox::<Edid>::new_uninit(GFP_KERNEL).map_err(|_| ENOMEM)?;
    // SAFETY: Edid has only integer fields. Initialize the entire allocation
    // in place, including the 2 KiB firmware reply.
    let mut reply = unsafe {
        reply.as_mut_ptr().write_bytes(0, 1);
        reply.assume_init()
    };
    reply.display_id = display_id;
    reply.size = capacity.min(EDID_CAPACITY as u32);
    if control(client, GET_EDID, &mut *reply) != 0 {
        return Err(ENODATA);
    }
    let count = reply.size as usize;
    if count < EDID_BLOCK || count > capacity as usize || count > reply.bytes.len() {
        return Err(ENODATA);
    }
    Ok(consume(&reply.bytes[..count]))
}

#[no_mangle]
pub(crate) unsafe extern "C" fn kms_get_edid_native(
    client: u32,
    physical: bool,
    virtual_count: u32,
    display_id: u32,
    output: *mut u8,
    capacity: u32,
    output_size: *mut u32,
) -> i32 {
    if output.is_null() || output_size.is_null() || (capacity as usize) < EDID_BLOCK {
        return EINVAL;
    }
    unsafe { output_size.write(0) };
    if physical {
        return with_physical_edid(client, display_id, capacity, |bytes| {
            // SAFETY: response length is bounded by the validated output capacity.
            unsafe {
                ptr::copy_nonoverlapping(bytes.as_ptr(), output, bytes.len());
                output_size.write(bytes.len() as u32);
            }
            0
        }).unwrap_or_else(|rc| rc);
    }

    if !display_id.is_power_of_two()
        || display_id >= (1 << virtual_count.min(4))
        || !unsafe { nv_rs_modeset_virtual_display() }
    {
        return ENODATA;
    }
    unsafe {
        ptr::copy_nonoverlapping(VIRTUAL_EDID.as_ptr(), output, EDID_BLOCK);
        output_size.write(EDID_BLOCK as u32);
    }
    0
}
