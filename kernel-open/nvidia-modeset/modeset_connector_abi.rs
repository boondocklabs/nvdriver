// SPDX-License-Identifier: MIT

//! Connector records shared by connector discovery and the modeset adapters.

pub(crate) const DP: u32 = 1;
pub(crate) const HDMI: u32 = 2;
pub(crate) const EDP: u32 = 3;
pub(crate) const DVI: u32 = 4;
pub(crate) const VGA: u32 = 5;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct Connector {
    pub(crate) dpy_id: u32,
    pub(crate) physical_index: u32,
    pub(crate) sor_index: u32,
    pub(crate) possible_heads: u32,
    pub(crate) connector_type: u32,
    pub(crate) connected: u8,
    pub(crate) is_dp_mst: u8,
    pub(crate) internal: u8,
    pub(crate) display_type: u8,
    pub(crate) boot_head_mask: u32,
}

const _: () = assert!(core::mem::size_of::<Connector>() == 28);
