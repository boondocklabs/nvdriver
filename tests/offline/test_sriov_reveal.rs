// SPDX-License-Identifier: MIT
//! Host PCI configuration fixture. The Rust driver has no ftrace backend.
//! Only the device, its discovery state and configuration reads are simulated.
#![allow(dead_code)]
#[path = "../../src/nvidia/src/hypervisor.rs"]
mod hypervisor;
#[path = "../../src/nvidia/src/le.rs"]
mod le;

use hypervisor::*;
use nv_rs_abi::NvStatus;

const BDF: &str = "0000:01:00.0";
const HIDDEN: u32 = 1 << 29;
const REBAR: u16 = 0x15;
const ARI: u16 = 0x0e;

#[derive(Debug, PartialEq, Eq)]
enum ConfigError {
    Io,
}

#[derive(Clone, Copy)]
struct Function {
    vendor: u16,
    device: u16,
    class: u8,
    vf: bool,
    rebar_header: u16,
    sriov_header: u16,
    ari_header: u16,
    initial_vfs: Option<u16>,
    misc: u32,
    connected: bool,
}

const GA106: Function = Function {
    vendor: 0x10de,
    device: 0x2504,
    class: 3,
    vf: false,
    rebar_header: REBAR,
    sriov_header: 0x10,
    ari_header: ARI,
    initial_vfs: Some(16),
    misc: HIDDEN | 0x55,
    connected: true,
};

impl Function {
    fn matches(&self, selection: &str) -> bool {
        self.vendor == 0x10de
            && self.class == 3
            && !self.vf
            && matches!(self.device, 0x2200..=0x22ff | 0x2400..=0x25ff)
            && selection
                .split(',')
                .any(|token| matches!(token, "auto" | "*" | BDF))
    }
    fn discover(
        &self,
        selection: &str,
        ari: bool,
        requested: u16,
    ) -> Result<Option<SriovCapConfig>, ConfigError> {
        if !self.matches(selection) {
            return Ok(None);
        }
        if !self.connected {
            return Err(ConfigError::Io);
        }
        if self.rebar_header != REBAR || self.sriov_header != NV_XVE_SRIOV_CAP_ID {
            return Ok(None);
        }
        if matches!(self.initial_vfs, None | Some(u16::MAX)) {
            return Err(ConfigError::Io);
        }
        Ok(Some(SriovCapConfig::ga10x_hidden(
            ari,
            requested,
            0x1000_0000,
            0x20_0000,
        )))
    }
    fn capability(&self, id: u16, standard: Option<u16>) -> Option<u16> {
        if standard.is_some() {
            return standard;
        }
        let config = self.discover(BDF, false, 4).ok()??;
        match id {
            NV_XVE_SRIOV_CAP_ID => Some(config.cap_offset),
            ARI if self.ari_header == ARI => Some(GA10X_HIDDEN_ARI_CAP_OFFSET),
            _ => None,
        }
    }
    fn unhide_msix(&mut self, enable: bool) {
        if enable && matches!(self.discover(BDF, false, 4), Ok(Some(_))) && self.misc != u32::MAX {
            self.misc = SriovCapConfig::unhide_msix_priv_misc_1(self.misc);
        }
    }
}

#[test]
fn matching_and_capability_layout() {
    for id in [0x2204, 0x2484, 0x2504] {
        let pf = Function {
            device: id,
            ..GA106
        };
        for token in [
            BDF,
            "0000:b3:00.0,0000:01:00.0,0000:02:00.0",
            "auto",
            "*",
            "0000:ff:00.0,auto",
        ] {
            let cap = pf.discover(token, true, 16).unwrap().unwrap();
            assert_eq!(cap.cap_offset, 0xbcc);
            assert_eq!((cap.first_vf_offset, cap.vf_stride), (4, 1));
        }
    }
    for id in [0x1d81, 0x1e04, 0x2330, 0x2684, 0x2b85] {
        assert_eq!(
            Function {
                device: id,
                ..GA106
            }
            .discover("*", true, 16),
            Ok(None)
        );
    }
    for token in ["", "0000:b3:00.0,0000:01:00.00", "0000:01:00"] {
        assert_eq!(GA106.discover(token, true, 16), Ok(None));
    }
    assert_eq!(
        (GA10X_REBAR_CAP_OFFSET, GA10X_HIDDEN_ARI_CAP_OFFSET),
        (0xbb0, 0xc14)
    );
    assert_eq!(GA106.capability(ARI, None), Some(0xc14));
    assert_eq!(
        Function {
            ari_header: 0xbeef,
            ..GA106
        }
        .capability(ARI, None),
        None
    );
    assert_eq!(GA106.capability(NV_XVE_SRIOV_CAP_ID, None), Some(0xbcc));
    assert_eq!(
        GA106.capability(NV_XVE_SRIOV_CAP_ID, Some(0x200)),
        Some(0x200)
    );
    assert_eq!(NV_XVE_PRIV_MISC_1_OFFSET, 0x41c);
    for mut invalid in [
        Function { vf: true, ..GA106 },
        Function {
            vendor: 0x8086,
            ..GA106
        },
        Function { class: 4, ..GA106 },
        Function {
            sriov_header: 0,
            ..GA106
        },
        Function {
            rebar_header: 0,
            ..GA106
        },
    ] {
        assert_eq!(invalid.discover(BDF, true, 16), Ok(None));
        invalid.unhide_msix(true);
        assert_eq!(invalid.misc, GA106.misc);
    }
}

#[test]
fn config_read_errors_leave_msix_untouched() {
    for mut inaccessible in [
        Function {
            connected: false,
            ..GA106
        },
        Function {
            initial_vfs: None,
            ..GA106
        },
        Function {
            initial_vfs: Some(u16::MAX),
            ..GA106
        },
    ] {
        assert_eq!(inaccessible.discover(BDF, true, 8), Err(ConfigError::Io));
        inaccessible.unhide_msix(true);
        assert_eq!(inaccessible.misc, GA106.misc);
    }
    let mut pf = GA106;
    pf.unhide_msix(false);
    assert_eq!(pf.misc, HIDDEN | 0x55);
    pf.unhide_msix(true);
    assert_eq!(pf.misc, 0x55);
    assert!(!SriovCapConfig::is_msix_hidden_priv_misc_1(pf.misc));
    for bit in 0..32 {
        let before = 1 << bit;
        assert_eq!(
            SriovCapConfig::unhide_msix_priv_misc_1(before),
            before & !HIDDEN
        );
    }
}

#[test]
fn initial_total_and_num_vfs_follow_ari_forwarding() {
    for (ari, requested, expected) in [
        (false, 16, 4),
        (true, 16, 16),
        (true, 99, 16),
        (true, 0, 1),
        (true, 8, 8),
    ] {
        let mut cap = GA106.discover(BDF, ari, requested).unwrap().unwrap();
        assert_eq!(cap.total_vfs, expected);
        let initial = GA106.initial_vfs.unwrap().min(cap.total_vfs);
        assert_eq!(initial, expected);
        assert_eq!(cap.enable_vfs(12u16.min(initial), ari), NvStatus::OK);
        assert_eq!(cap.num_vfs, 12u16.min(expected));
        assert_eq!(cap.ctrl_reg & NV_XVE_SRIOV_CTRL_ARI != 0, ari);
        let before = cap;
        assert_eq!(
            cap.enable_vfs(expected + 1, ari),
            NvStatus::INVALID_ARGUMENT
        );
        assert_eq!(cap, before);
        assert_eq!(cap.enable_vfs(0, ari), NvStatus::INVALID_ARGUMENT);
        assert_eq!(cap, before);
        cap.disable_vfs();
        assert_eq!(cap.num_vfs, 0);
        assert_eq!(
            cap.ctrl_reg & (NV_XVE_SRIOV_CTRL_VFE | NV_XVE_SRIOV_CTRL_MSE),
            0
        );
    }
}
