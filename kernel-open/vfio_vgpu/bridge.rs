// SPDX-License-Identifier: MIT
//! Typed boundary between a PF-managed virtual GPU and its VFIO host.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Profile {
    pub vram_bytes: u64,
    pub bar1_bytes: u64,
    pub plugin_heap_bytes: u64,
    pub boot42: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AttachFailure {
    pub error: i32,
    pub retire: bool,
}

/// The prepared response owns its guest page until finish or cancellation.
/// The guest address and pinned mapping stay together in the host-defined type.
pub trait Host {
    type Response;

    fn read_guest_dma(&mut self, gpa: u64, dst: &mut [u8]) -> Result<(), i32>;
    fn write_guest_dma(&mut self, gpa: u64, src: &[u8]) -> Result<(), i32>;
    fn prepare_setup_response(&mut self, gpa: u64, len: usize) -> Result<Self::Response, i32>;
    fn finish_setup_response(&mut self, response: Self::Response, src: &[u8]);
    fn read_guest_fbmem(&mut self, bar2_offset: u64, dst: &mut [u8]) -> Result<(), i32>;
    fn write_guest_fbmem(&mut self, bar2_offset: u64, src: &[u8]) -> Result<(), i32>;
    fn hw_bar0_read32(&mut self, offset: u64) -> Result<u32, i32>;
    fn hw_bar0_write32(&mut self, offset: u64, value: u32) -> Result<(), i32>;
    fn inject_irq(&mut self, vector: u32);
}

/// Only these operations must remain available during retirement.
pub trait Mediator {
    fn detach(&mut self) -> Result<(), i32>;
    fn settle(&mut self) -> Result<(), i32>;
}

/// VF ownership transfers back to the PF on removal. A failed handoff
/// returns the still-owned state so the caller can retry containment.
pub trait Bridge: Sized {
    type Host: Host;
    type Vf: Mediator;
    type Handoff;

    fn init() -> Result<Self, i32>;
    fn exit(self);
    fn register_vf(&mut self, pf_gpu_id: u32, gfid: u32) -> Result<Self::Vf, i32>;
    fn unregister_vf(&mut self, vf: Self::Vf) -> Result<(), (i32, Self::Vf)>;
    fn attach_vf(
        &mut self,
        vf: &mut Self::Vf,
        profile: &Profile,
        host: Self::Host,
    ) -> Result<(), AttachFailure>;
    fn handoff_vf(
        &mut self,
        vf: Self::Handoff,
        reset_methods: &[u8],
        no_flr_reset: bool,
    ) -> Result<(), (i32, Self::Handoff)>;
    fn check_ioas_replacement(&self, vf: &Self::Vf) -> Result<(), i32>;
    fn bar0_read(&self, vf: &mut Self::Vf, offset: u64, size: u32) -> Result<u64, i32>;
    fn bar0_write(&self, vf: &mut Self::Vf, offset: u64, size: u32, value: u64) -> Result<(), i32>;
    fn handle_doorbell(&self, vf: &mut Self::Vf, token: u32) -> Result<(), i32>;
    fn inject_irq(&self, vf: &mut Self::Vf, vector: u32) -> Result<(), i32>;
    fn bar1_info(&self, vf: &Self::Vf) -> Result<(u64, u64), i32>;
}
