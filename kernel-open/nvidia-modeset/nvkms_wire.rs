// SPDX-License-Identifier: MIT
//! Per-open NVKMS command translation and reply layouts. Zero is the initial file state.

use super::EINVAL;

/// The 580.178.04 command number for each 620.73.04 command that keeps the 580 params
/// layout and enum values, so the 580 handler serves it unchanged. Taken by name from the
/// `enum NvKmsIoctlCommand` of both `nvkms-api.h` releases. `NONE` marks a command with no
/// 580 equivalent, or one whose layout or enums changed and that is not ported yet:
/// VALIDATE_MODE, SET_MODE, FLIP, QUERY_DPY_STATIC_DATA, the three
/// DPY_ATTRIBUTE commands (dpy attribute enum renumbered), GET_NEXT_EVENT, the three
/// PERMISSIONS commands, ALLOC_SWAP_GROUP, SET_FLIPLOCK_GROUP and the two new
/// VBLANK_INTR_CALLBACK commands. Also refused: DECLARE_DYNAMIC_DPY_INTEREST and
/// DECLARE_EVENT_INTEREST, the only commands that make a hotplug queue an event (it could not be
/// drained while GET_NEXT_EVENT is refused, so poll() would stay readable; stock divergence SD-33),
/// and, until checked, the two 3DVISION commands (620 sizes not derived). 620 drops 580's
/// EXPORT_VRR_SEMAPHORE_SURFACE (56) and VRR_SIGNAL_SEMAPHORE (64), so 620 numbers 55..57 are
/// 580's 57..59. ALLOC_DEVICE, QUERY_DPY_DYNAMIC_DATA and VALIDATE_MODE_INDEX changed layout too;
/// their handlers take the 620 layout from the fd's ABI.
const NONE: u8 = u8::MAX;
const CMD_620_TO_580: [u8; 65] = [
    0, 1, 2, 3, 4, NONE, 6, 7, NONE, NONE, 10, 11, 12, 14, NONE, NONE, 17, 18, 19, 20, 21, NONE,
    NONE, NONE, 25, 26, 27, 28, 29, 30, 31, NONE, NONE, 34, NONE, NONE, 37, 38, 39, NONE, NONE,
    NONE, 43, 44, 45, NONE, 47, 48, 49, 50, 51, 52, 53, 54, 55, 57, 58, 59, NONE, 61, 62, 63, 65,
    NONE, NONE,
];

/// Maps a 620.73.04 NVKMS command to the 580.178.04 command that serves it, or `EINVAL`.
pub const fn cmd_from_620(cmd: u32) -> Result<u32, i32> {
    if (cmd as usize) < CMD_620_TO_580.len() && CMD_620_TO_580[cmd as usize] != NONE {
        Ok(CMD_620_TO_580[cmd as usize] as u32)
    } else {
        Err(EINVAL)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Abi {
    R580,
    R620,
}

impl Abi {
    pub fn from_version(first: u32) -> Self {
        if first == u32::from_ne_bytes(*b"620.") {
            Self::R620
        } else {
            Self::R580
        }
    }

    pub fn translate(self, command: u32) -> Result<u32, i32> {
        match self {
            Self::R620 => cmd_from_620(command),
            Self::R580 => Ok(command),
        }
    }

    pub fn mode_request(self) -> usize {
        match self {
            Self::R580 => 0xd0,
            Self::R620 => 0xe0,
        }
    }

    pub fn dynamic_layout(self) -> (usize, usize, usize) {
        match self {
            Self::R580 => (0x8910, 0xce, 0xd1),
            Self::R620 => (0x8918, 0xd6, 0xda),
        }
    }

    pub fn device_header(self, handle: u32, heads: u32) -> [u32; 13] {
        let mut header = [0; 13];
        header[1] = handle;
        // R620 removed subDeviceMask.
        let first = if self == Self::R580 {
            header[2] = 1;
            3
        } else {
            2
        };
        header[first] = heads;
        header[first + 1] = u32::from(heads != 0);
        header[first + 2] = header[first + 1];
        header
    }
}

#[derive(Default)]
pub struct FileAbi {
    is_620: bool,
    committed: bool,
    pending: u32,
}

impl FileAbi {
    pub fn current(&self) -> Abi {
        if self.is_620 {
            Abi::R620
        } else {
            Abi::R580
        }
    }

    // Called under the file lock after a slot has been found. Only the copy
    // to userspace runs outside the lock, and no competing version may race it.
    pub fn begin(&mut self, abi: Abi) -> Result<(), i32> {
        if (self.committed || self.pending != 0) && self.current() != abi {
            return Err(EINVAL);
        }
        self.pending = self.pending.checked_add(1).ok_or(EINVAL)?;
        self.is_620 = abi == Abi::R620;
        Ok(())
    }

    pub fn finish(&mut self, success: bool) {
        self.committed |= success;
        self.pending -= 1;
        if self.pending == 0 && !self.committed {
            self.is_620 = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_allocations_release_the_abi_only_after_the_last_reply() {
        let mut f = FileAbi::default();
        f.begin(Abi::R620).unwrap();
        f.begin(Abi::R620).unwrap();
        f.finish(false);
        assert_eq!(f.begin(Abi::R580), Err(EINVAL));
        f.finish(false);
        assert_eq!(f.current(), Abi::R580);
        f.begin(Abi::R580).unwrap();
        f.finish(true);
        assert_eq!(f.begin(Abi::R620), Err(EINVAL));
    }

    #[test]
    fn mixed_completion_order_preserves_a_successful_620_reply() {
        let mut f = FileAbi::default();
        let abi = Abi::from_version(u32::from_ne_bytes(*b"620."));
        f.begin(abi).unwrap();
        f.begin(abi).unwrap();
        f.finish(true);
        f.finish(false);
        assert_eq!(f.begin(Abi::R580), Err(EINVAL));
        assert_eq!(f.current().translate(57), Ok(59));
        assert_eq!(f.current().translate(62), Ok(65));
        for cmd in [9, 15, 31, 32, 58, 63, 65, u32::MAX] {
            assert_eq!(abi.translate(cmd), Err(EINVAL));
        }
        assert_eq!(Abi::R580.translate(57), Ok(57));
    }

    #[test]
    fn wire_offsets_and_sizes_match_both_releases() {
        for (abi, mode, dynamic, length, buffer, prefix) in [
            (Abi::R580, 720, 37160, 0xce, 0xd1, [0, 7, 1, 4, 1, 1]),
            (Abi::R620, 736, 37168, 0xd6, 0xda, [0, 7, 4, 1, 1, 0]),
        ] {
            assert_eq!(abi.mode_request() + 512, mode);
            assert_eq!(abi.dynamic_layout(), (dynamic - 0x818, length, buffer));
            assert_eq!(abi.device_header(7, 4)[..6], prefix);
        }
    }
}
