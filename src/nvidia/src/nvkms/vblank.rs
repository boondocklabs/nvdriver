// SPDX-License-Identifier: MIT
//! Vblank semaphore surface layout and request policy.

/// `sizeof(struct NvKmsVblankSemControlData)`: `NV_MAX_HEADS` x 24-byte per-head records.
pub const VBLANK_SEM_CONTROL_DATA_SIZE: u64 = 96;

/// Stock `EnableVblankSemControlValidate`: the data fits in the surface and is 8-byte aligned.
pub const fn vblank_sem_offset_ok(offset: u64, surface_size: u64) -> bool {
    offset.is_multiple_of(8)
        && offset <= surface_size
        && surface_size - offset >= VBLANK_SEM_CONTROL_DATA_SIZE
}

/// What stock `VblankSemControlCallback` does with one head record at a vblank.
pub const VBLANK_SEM_UPDATE_COUNT: u32 = 0;
pub const VBLANK_SEM_SKIP: u32 = 1;
pub const VBLANK_SEM_RELEASE: u32 = 2;

/// Stock `VblankSemControlCallback` for one entry: no new request only refreshes
/// `vblankCount`; a request waits until `swapInterval` (flags bits 15:0) vblanks have
/// passed since the last release.
pub const fn vblank_sem_action(
    request_counter: u32,
    previous_request_counter: u32,
    flags: u32,
    vblank_count: u64,
    previous_vblank_count: u64,
) -> u32 {
    if request_counter == previous_request_counter {
        return VBLANK_SEM_UPDATE_COUNT;
    }
    let swap_interval = (flags & 0xffff) as u64;
    if swap_interval != 0 && vblank_count < previous_vblank_count.wrapping_add(swap_interval) {
        return VBLANK_SEM_SKIP;
    }
    VBLANK_SEM_RELEASE
}
