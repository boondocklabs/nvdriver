// SPDX-License-Identifier: MIT

//! Connector records shared by connector discovery and the modeset adapters.

pub(super) const DP: u32 = 1;
pub(super) const HDMI: u32 = 2;
pub(super) const EDP: u32 = 3;
pub(super) const DVI: u32 = 4;
pub(super) const VGA: u32 = 5;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(super) struct Connector {
    pub(super) dpy_id: u32,
    pub(super) physical_index: u32,
    pub(super) sor_index: u32,
    pub(super) possible_heads: u32,
    pub(super) connector_type: u32,
    pub(super) connected: u8,
    pub(super) is_dp_mst: u8,
    pub(super) internal: u8,
    pub(super) pad: u8,
}

const _: () = assert!(core::mem::size_of::<Connector>() == 24);
