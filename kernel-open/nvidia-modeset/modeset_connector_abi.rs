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
    pub(crate) physical_location: u32,
    pub(crate) output: OutputResource,
    pub(crate) boot_head_mask: u32,
}

const _: () = {
    assert!(core::mem::size_of::<Connector>() == 44);
    assert!(core::mem::offset_of!(Connector, output) == 28);
    assert!(core::mem::offset_of!(Connector, boot_head_mask) == 40);
};

/// NV0073 OR_GET_INFO for this display ID. The DP and TMDS IDs of a
/// dual-mode port share a physical index but have different OR protocols.
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct OutputResource {
    pub(crate) kind: u32,
    pub(crate) protocol: u32,
    pub(crate) location: u32,
}

impl Default for OutputResource {
    fn default() -> Self {
        Self {
            kind: 0,
            protocol: u32::MAX,
            location: 0,
        }
    }
}

impl OutputResource {
    pub(crate) fn query(display: u32, send: impl FnOnce(u32, &mut [u32; 14]) -> u32) -> Self {
        let mut params = [0u32; 14];
        params[1] = display;
        if send(0x0073_028b, &mut params) != 0 {
            return Self::default();
        }
        Self {
            kind: params[3],
            protocol: params[4],
            location: params[7],
        }
    }
}

#[repr(u32)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Signal {
    Vga = 0,
    Lvds = 1,
    Tmds = 2,
    Dp = 3,
    Dsi = 4,
    Unknown = 5,
}

impl Connector {
    fn class(&self) -> (u32, Signal) {
        match self.connector_type {
            DP | EDP => (0, Signal::Dp),
            VGA => (1, Signal::Vga),
            DVI => (3, Signal::Tmds),
            HDMI => (6, Signal::Tmds),
            _ => (10, Signal::Unknown),
        }
    }

    pub(crate) fn signal(&self) -> Signal {
        match (self.output.kind, self.output.protocol) {
            (1, _) => Signal::Vga,
            (2, 0) => Signal::Lvds,
            (2, 8 | 9) => Signal::Dp,
            (2 | 3, _) => Signal::Tmds,
            (5, _) => Signal::Dsi,
            _ => self.class().1,
        }
    }

    pub(crate) fn ordinal(&self, prior: &[Self], legacy: bool) -> u32 {
        // NVKMS numbers every display ID. Legacy names only distinguish CRT from DFP.
        let group = |c: &Self| {
            let kind = c.class().0;
            if legacy {
                u32::from(kind == 1)
            } else {
                kind
            }
        };
        let target = group(self);
        prior.iter().filter(|c| group(c) == target).count() as u32
    }

    pub(crate) fn static_reply(&self, index: u32, typed: u32, legacy: u32) -> [u32; 8] {
        let signal = self.signal();
        let tags = u32::from_ne_bytes([
            u8::from(signal == Signal::Dp && matches!(self.connector_type, DP | EDP)),
            u8::from(signal == Signal::Lvds),
            u8::from(self.output.location == 0),
            0,
        ]);
        [
            self.dpy_id,
            tags,
            legacy,
            self.class().0,
            typed,
            signal as u32,
            if self.physical_index == u32::MAX {
                index
            } else {
                self.physical_index
            },
            if self.physical_location == u32::MAX {
                0
            } else {
                self.physical_location
            },
        ]
    }
}
