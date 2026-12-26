// SPDX-License-Identifier: MIT
//! Retain result shared by the independently built driver and UVM bridge.
//! Changing this layout requires a new version of the exported symbol.

#[repr(C)]
#[derive(Default, Debug)]
pub struct RetainedChannelInstance {
    pub retained: u64,
    pub base: u64,
    pub context: u64,
    pub context_size: u64,
    pub bar0: u64,
    /// Stable token storage in the retained-channel slot. The consumer
    /// must finish using it before releasing the retained handle.
    pub work_token: *mut u32,
    pub uuid: [u8; 16],
    pub runlist: u32,
    pub chid: u32,
    pub tsg: u32,
    pub engine: u32,
    pub doorbell_offset: u32,
    pub subctx_id: u32,
    pub tsg_max_subctx: u32,
    pub sysmem: u8,
    pub in_subctx: u8,
}
