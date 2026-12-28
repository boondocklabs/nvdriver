// SPDX-License-Identifier: MIT
//! Release-dependent wire layouts and request validation shared by the core and modeset.

use super::EINVAL;

/// Exact 66-entry 580.178.04 `sizeof(struct NvKms*Params)` table dumped from
/// `target/stock-580-kmods/nvidia-modeset.ko` (`.rodata+0x25ee0`).
pub const NVKMS_PARAM_SIZES_580: [u32; 66] = [
    1512, 8, 172, 44, 20, 92, 37160, 720, 640, 171936, 52, 20, 72, 20, 36, 3112, 20, 152, 16, 16,
    12, 12, 32, 24, 40, 32, 24, 40, 20, 24, 16, 32, 48, 8, 8, 32, 24, 1196, 8, 8, 144, 140, 144,
    36, 12, 12, 40, 12, 2568, 1032, 32, 16, 12, 12, 24, 16, 12, 20, 20, 20, 328, 32, 16, 16, 12, 8,
];

/// Returns the exact stock 580.178.04 `paramsSize` for `cmd` (0 if out of range).
pub const fn param_size_580(cmd: u32) -> u32 {
    if (cmd as usize) < NVKMS_PARAM_SIZES_580.len() {
        NVKMS_PARAM_SIZES_580[cmd as usize]
    } else {
        0
    }
}

/// The 580.178.04 command number for each command of 615.71.09 whose 580 handler serves it. 620.73.04,
/// 620.85.02 and 621.73.03 have the same numbers. Taken by name from the `enum NvKmsIoctlCommand` of
/// the `nvkms-api.h` releases. The params keep the 580 layout and enum values, except where the handler
/// takes the layout from the fd's ABI: ALLOC_DEVICE, the two QUERY_DPY commands, the two VALIDATE_MODE
/// commands, SET_MODE, FLIP, the three DPY_ATTRIBUTE commands ([`dpy_attr_from_615`]), GET_NEXT_EVENT,
/// the three PERMISSIONS commands, ALLOC_SWAP_GROUP and SET_FLIPLOCK_GROUP. `NONE` marks a command with
/// no 580 equivalent (the two new VBLANK_INTR_CALLBACK commands) and the two 3DVISION commands, whose
/// structures the open headers do not have. 615 drops 580's CHECK_LUT_NOTIFIER (13),
/// EXPORT_VRR_SEMAPHORE_SURFACE (56) and VRR_SIGNAL_SEMAPHORE (64).
const NONE: u8 = u8::MAX;
const CMD_615_TO_580: [u8; 65] = [
    0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26,
    27, 28, 29, 30, 31, 32, 33, 34, NONE, NONE, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46, 47, 48, 49,
    50, 51, 52, 53, 54, 55, 57, 58, 59, 60, 61, 62, 63, 65, NONE, NONE,
];

/// The release whose `nvkms-api.h` layouts a client uses. Only the commands that differ between 615 and
/// 620 take it; the others take `since_615`.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ClientRelease {
    #[default]
    R580,
    R615,
    R620,
}

impl ClientRelease {
    pub const fn from_abi(abi: u32) -> Self {
        match abi {
            1 => Self::R615,
            2 => Self::R620,
            _ => Self::R580,
        }
    }

    /// `sizeof(struct NvKmsValidateModeParams)`: 615 inserts the 16 bytes of `dpyOutputColor` into the
    /// request, 620 adds `yuv420Mode` to the reply.
    pub const fn validate_mode_size(self) -> u32 {
        match self {
            Self::R580 => 640,
            Self::R615 => 656,
            Self::R620 => 664,
        }
    }

    /// `sizeof(struct NvKmsSetModeParams)`.
    pub const fn set_mode_size(self) -> u32 {
        match self {
            Self::R580 => 171_936,
            Self::R615 => 187_808,
            Self::R620 => 190_880,
        }
    }

    /// `sizeof(struct NvKmsFlipParams)`.
    pub const fn flip_size(self) -> u32 {
        match self {
            Self::R580 => 3_112,
            Self::R615 | Self::R620 => 3_104,
        }
    }

    /// The `paramsSize` of the commands (580's numbers) that a handler compares before it reads the request, as stock
    /// does (`nvKmsIoctl`, `nvkms.c`): SET_MODE and FLIP. 0 for another command, which no request has.
    pub const fn param_size(self, cmd: u32) -> u32 {
        match cmd {
            9 => self.set_mode_size(),
            15 => self.flip_size(),
            _ => 0,
        }
    }

    /// `sizeof(struct NvKmsFlipRequestOneHead)`: `sd`, `head` and the 8-byte aligned `flip`. 620 dropped `sd`, which
    /// leaves 4 bytes of padding behind `head`.
    pub const fn flip_head_size(self) -> u32 {
        match self {
            Self::R580 => 4_488,
            Self::R615 => 4_984,
            Self::R620 => 5_064,
        }
    }
}

/// `enum NvKmsDpyAttribute` of 615.71.09 (and 620, 621) without 580's three IMAGE_SHARPENING values
/// (11..=13), as the 580.178.04 number. COLOR_SPACE became COLOR_FORMAT with the same values. A number
/// past the end stays past the end of 580's.
pub const fn dpy_attr_from_615(attr: u32) -> u32 {
    if attr < 11 {
        attr
    } else {
        attr.saturating_add(3)
    }
}

/// Maps an NVKMS command of a 615.71.09, 620 or 621 client to the 580.178.04 command that serves it,
/// or `EINVAL`.
pub const fn cmd_from_615(cmd: u32) -> Result<u32, i32> {
    if (cmd as usize) < CMD_615_TO_580.len() && CMD_615_TO_580[cmd as usize] != NONE {
        Ok(CMD_615_TO_580[cmd as usize] as u32)
    } else {
        Err(EINVAL)
    }
}

/// Whether `cmd` with `size` bytes of params is a number of 615 or later, for a client that has not told its release
/// yet: only ALLOC_DEVICE carries the version string, but stock's DECLARE_EVENT_INTEREST and GET_NEXT_EVENT need no
/// device (`nvkms.c`: `DeclareEventInterest`, `GetNextEvent`), and 615 moved both one down. The size tells the releases
/// apart: `cmd` is 580's number when it has the params of 580's `cmd`, and 615's when it has those of the command that
/// 615 gave this number. 33 with 8 bytes stays 580's DECLARE_EVENT_INTEREST; it is also 615's CLEAR_UNICAST_EVENT,
/// which names an event file that only a device's requests set up.
pub const fn cmd_size_since_615(cmd: u32, size: u32) -> bool {
    if size == param_size_580(cmd) {
        return false;
    }
    match cmd_from_615(cmd) {
        Ok(cmd580) => size == param_size_580(cmd580),
        Err(_) => false,
    }
}

/// Validates `NVKMS_IOCTL_ALLOC_SWAP_GROUP` (`cmd = 46`, 40 bytes on 580, 12 since 615)
/// request parameters on a headless (`numDisps == 0`) device.
pub const fn validate_alloc_swap_group(
    address: u64,
    size: u32,
    since_615: bool,
    head_masks: &[u32; 8],
) -> Result<(), i32> {
    let expected = if since_615 { 12 } else { 40 };
    if address == 0 || size != expected {
        return Err(EINVAL);
    }
    let mut i = 0;
    while i < 8 {
        if head_masks[i] != 0 {
            return Err(EINVAL);
        }
        i += 1;
    }
    Ok(())
}

#[inline]
pub(super) const fn check_addr_and_size(address: u64, size: u32, expected: u32) -> Result<(), i32> {
    if address == 0 || size != expected || address > u64::MAX - (size as u64) {
        return Err(EINVAL);
    }
    Ok(())
}

/// Validates `NVKMS_IOCTL_DECLARE_DYNAMIC_DPY_INTEREST` (`cmd = 16`, 20 bytes). Stock's handler looks at none of the
/// parameters.
pub const fn validate_declare_dynamic_dpy_interest(address: u64, size: u32) -> Result<(), i32> {
    check_addr_and_size(address, size, 20)
}

/// Validates `NVKMS_IOCTL_GRANT_PERMISSIONS` (`cmd = 40`, 144 bytes on 580, 32 since 615).
/// Stock 580.178.04 `NvKmsPermissionsType`: `1 = FLIPPING`, `2 = MODESET`, `3 = SUB_OWNER`.
pub const fn validate_grant_permissions(
    address: u64,
    size: u32,
    since_615: bool,
    device_handle: u32,
    fd: i32,
    perm_type: u32,
) -> Result<(), i32> {
    let expected = if since_615 { 32 } else { 144 };
    if check_addr_and_size(address, size, expected).is_err()
        || device_handle == 0
        || fd < 0
        || perm_type == 0
        || perm_type > 3
    {
        return Err(EINVAL);
    }
    Ok(())
}

/// Validates `NVKMS_IOCTL_ACQUIRE_PERMISSIONS` (`cmd = 41`, 140 bytes on 580, 28 since 615).
pub const fn validate_acquire_permissions(
    address: u64,
    size: u32,
    since_615: bool,
    device_handle: u32,
    fd: i32,
) -> Result<(), i32> {
    let expected = if since_615 { 28 } else { 140 };
    if check_addr_and_size(address, size, expected).is_err() || device_handle == 0 || fd < 0 {
        return Err(EINVAL);
    }
    Ok(())
}

/// Validates `NVKMS_IOCTL_REVOKE_PERMISSIONS` (`cmd = 42`, 144 bytes on 580, 32 since 615).
/// Stock 580.178.04 `nvkms-api.h`: `typeMask == 0` selects explicit `NvKmsPermissions` record
/// revocation; non-zero `typeMask` valid bits are `(1<<1)|(1<<2)|(1<<3) = 0x0e`.
pub const fn validate_revoke_permissions(
    address: u64,
    size: u32,
    since_615: bool,
    device_handle: u32,
    type_mask: u32,
) -> Result<(), i32> {
    let expected = if since_615 { 32 } else { 144 };
    if check_addr_and_size(address, size, expected).is_err()
        || device_handle == 0
        || (type_mask & !0x0e) != 0
    {
        return Err(EINVAL);
    }
    Ok(())
}

/// Validates `NVKMS_IOCTL_QUERY_DPY_STATIC_DATA` (`cmd = 5`, 92 bytes).
pub const fn validate_query_dpy_static_data(
    address: u64,
    size: u32,
    since_615: bool,
    device_handle: u32,
    disp_handle: u32,
    dpy_id: u32,
) -> Result<(), i32> {
    let expected = if since_615 { 96 } else { 92 };
    if check_addr_and_size(address, size, expected).is_err()
        || device_handle == 0
        || disp_handle == 0
        || dpy_id == 0
    {
        return Err(EINVAL);
    }
    Ok(())
}

/// Validates `NVKMS_IOCTL_QUERY_DPY_DYNAMIC_DATA` (`cmd = 6`, 37,160 bytes on 580, 37,168 since 615).
pub const fn validate_query_dpy_dynamic_data(
    address: u64,
    size: u32,
    since_615: bool,
    device_handle: u32,
    disp_handle: u32,
    dpy_id: u32,
) -> Result<(), i32> {
    let expected = if since_615 { 37_168 } else { 37_160 };
    if check_addr_and_size(address, size, expected).is_err()
        || device_handle == 0
        || disp_handle == 0
        || dpy_id == 0
    {
        return Err(EINVAL);
    }
    Ok(())
}

/// Validates `NVKMS_IOCTL_VALIDATE_MODE_INDEX` (`cmd = 7`, 720 bytes on 580, 736 since 615).
pub const fn validate_mode_index(
    address: u64,
    size: u32,
    since_615: bool,
    device_handle: u32,
    disp_handle: u32,
    dpy_id: u32,
) -> Result<(), i32> {
    let expected = if since_615 { 736 } else { 720 };
    if check_addr_and_size(address, size, expected).is_err()
        || device_handle == 0
        || disp_handle == 0
        || dpy_id == 0
    {
        return Err(EINVAL);
    }
    Ok(())
}

/// Validates `NVKMS_IOCTL_VALIDATE_MODE` (`cmd = 8`, [`ClientRelease::validate_mode_size`]).
pub const fn validate_mode(
    address: u64,
    size: u32,
    release: ClientRelease,
    device_handle: u32,
    disp_handle: u32,
    dpy_id: u32,
) -> Result<(), i32> {
    if check_addr_and_size(address, size, release.validate_mode_size()).is_err()
        || device_handle == 0
        || disp_handle == 0
        || dpy_id == 0
    {
        return Err(EINVAL);
    }
    Ok(())
}

/// Validates `NVKMS_IOCTL_SET_MODE` (`cmd = 9`, [`ClientRelease::set_mode_size`]).
pub const fn validate_set_mode(
    address: u64,
    size: u32,
    release: ClientRelease,
    device_handle: u32,
    requested_disps_bitmask: u32,
) -> Result<(), i32> {
    if check_addr_and_size(address, size, release.set_mode_size()).is_err()
        || device_handle == 0
        || requested_disps_bitmask == 0
    {
        return Err(EINVAL);
    }
    Ok(())
}

/// Validates `NVKMS_IOCTL_FLIP` (`cmd = 15`, 3,112 bytes on 580, REA `_nv000399kms`; 3,104 since 615):
/// `+0x00 deviceHandle`, `+0x08 pFlipHead`, `+0x10 numFlipHeads`, `+0x14 commit`. Returns the size of one entry of
/// `pFlipHead`.
pub const fn validate_flip(
    address: u64,
    size: u32,
    release: ClientRelease,
    device_handle: u32,
    p_flip_head: u64,
    num_flip_heads: u32,
) -> Result<u32, i32> {
    if check_addr_and_size(address, size, release.flip_size()).is_err()
        || device_handle == 0
        || p_flip_head == 0
        || num_flip_heads == 0
        // FlipPrepUser (_nv000402kms) bounds the count by NV_MAX_SUBDEVICES
        // times NV_MAX_HEADS. NVKMS_MAX_HEADS_PER_DISP is a different limit.
        || num_flip_heads > 8 * 4
    {
        return Err(EINVAL);
    }
    Ok(release.flip_head_size())
}

/// Valid NVKMS event interest bitmask (`bits 0..=5`, matching `enum NvKmsEventType` of 580).
pub const NVKMS_EVENT_INTEREST_VALID_MASK: u32 = 0x3f;
/// Since 615 also bit 6, DPY_CONTENT_PROTECTION_CHANGED. Bit 7, DPY_CP_TOPOLOGY_CHANGED, is refused to
/// user space (`NVKMS_USER_SPACE_DISALLOWED_EVENTS_MASK`, 615.71.09 `nvkms.c:79`). Neither is ever sent here.
pub const NVKMS_EVENT_INTEREST_VALID_MASK_615: u32 = 0x7f;

/// Validates `NVKMS_IOCTL_DECLARE_EVENT_INTEREST` (`cmd = 33`) with the full event mask of the client's release.
pub const fn validate_event_interest_mask(
    address: u64,
    size: u32,
    since_615: bool,
    mask: u32,
) -> Result<(), i32> {
    if address == 0 || size != 8 {
        return Err(EINVAL);
    }
    let valid = if since_615 {
        NVKMS_EVENT_INTEREST_VALID_MASK_615
    } else {
        NVKMS_EVENT_INTEREST_VALID_MASK
    };
    if (mask & !valid) != 0 {
        return Err(EINVAL);
    }
    Ok(())
}
