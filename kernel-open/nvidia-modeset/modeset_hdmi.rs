// SPDX-License-Identifier: MIT
//! GSP HDMI packet programming after a Core modeset.
use super::{pushbuffer, session::NVDISPLAY};
use kernel::bindings;

const CHANNEL_INFO: u32 = 0xc370_0104;
const SET_OD_PACKET: u32 = 0x0073_0288;

#[repr(C)]
#[derive(Default)]
struct ChannelInfo {
    subdevice: u32,
    class: u32,
    instance: u32,
    debug: u32,
    state: u32,
}

#[repr(C)]
struct OutputPacket {
    subdevice: u32,
    display: u32,
    transmit: u32,
    size: u32,
    head: u32,
    use_psr_head: u8,
    bytes: [u8; 39],
}

const _: () = {
    assert!(core::mem::size_of::<ChannelInfo>() == 20);
    assert!(core::mem::size_of::<OutputPacket>() == 60);
    assert!(core::mem::offset_of!(OutputPacket, bytes) == 0x15);
};

pub(super) fn publish(display: &super::Display, id: u32, hz: u64, deep: bool) -> Result<(), i32> {
    if display.caps.is_gsp_rm == 0 || !id.is_power_of_two() {
        return Ok(());
    }
    // Query a fresh snapshot under the same AUX lock held through enable.
    #[cfg(nv_rs_modeset_unified)]
    let sink = crate::modeset_connectors_native::with_physical_edid(
        display.h_client, id, 2048, super::hdmi_sink::Sink::parse,
    ).unwrap_or_default();
    #[cfg(not(nv_rs_modeset_unified))]
    let sink = super::hdmi_sink::Sink::default();
    let class = display.caps.core_channel_class;
    if !sink.allows(class, hz, deep) {
        return Err(-22);
    }
    let status = pushbuffer::control(display.h_client, 0x0073_0293, &mut [0, id, sink.caps(class)]);
    if status != 0 && hz * (if deep { 5 } else { 4 }) / 4 > 340_000_000 {
        return Err(super::EIO);
    }
    Ok(())
}

fn wait_idle(client: u32, class: u32) {
    for _ in 0..250 {
        let mut info = ChannelInfo {
            class,
            ..ChannelInfo::default()
        };
        if pushbuffer::object_control(client, NVDISPLAY, CHANNEL_INFO, &mut info) != 0
            || info.state == 1
        {
            return;
        }
        unsafe { bindings::usleep_range_state(1000, 2000, bindings::TASK_UNINTERRUPTIBLE) };
    }
    kernel::pr_warn!("nvidia_rs_modeset: Core remained busy after HDMI modeset, client {:#x}\n", client);
}

fn packet<const N: usize>(client: u32, display: u32, head: u32, bytes: &[u8; N]) -> u32 {
    const { assert!(N <= 39) };
    let mut packet = OutputPacket {
        subdevice: 0,
        display,
        transmit: 1, // every frame
        size: N as u32,
        head,
        use_psr_head: 0,
        bytes: [0; 39],
    };
    packet.bytes[..N].copy_from_slice(bytes);
    pushbuffer::control(client, SET_OD_PACKET, &mut packet)
}

pub(super) fn send(client: u32, class: u32, display: u32, head: u32) -> (u32, u32) {
    // AVI v2, RGB, default range, no VIC. GCP clears AVMUTE.
    let mut avi = [0; 17];
    avi[..4].copy_from_slice(&[0x82, 2, 13, 0x6f]);
    let mut gcp = [0; 10];
    gcp[..4].copy_from_slice(&[3, 0, 0, 0x10]);
    wait_idle(client, class);
    // Both commands are best effort even if the idle query or first packet fails.
    let status = packet(client, display, head, &avi);
    (status, packet(client, display, head, &gcp))
}
