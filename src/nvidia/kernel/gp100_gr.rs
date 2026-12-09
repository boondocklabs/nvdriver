//! GP100 graphics engine setup before starting the context controllers, for the Pascal CUDA
//! runtime of `gp107_firmware`. Register sequence and firmware layout references: Linux v6.8
//! Nouveau nvkm/engine/gr/{gf100,gf117,gk104,gk20a,gm107,gm200,gp100}.c and ctxgp100.c.
//! The topology-driven form (GPC/TPC/PPC discovery, tile map, attribute layout) is the
//! generalisation of the GP107 code that PRs #358 (GP104/GP106) and #411 (GP102) made, with
//! yossigorbov's GP106 fixes (PGRAPH FIFO re-enable before sw_ctx, four zcull map registers).
use core::{cell::Cell, ffi::c_void};

use crate::{clock::LinuxClock, firmware_pack::FirmwareBytes, gpu::LockedGpuRegisters};
use nv_rs_core::gpu::pascal_gr_init;
use nv_rs_core::rmapi::gpu::GrFloorsweeping;

const GR_STATUS: u32 = 0x40060c;
const GR_ACTIVITY: u32 = 0x400700;

unsafe extern "C" {
    fn nv_rs_os_schedule_tick();
    fn nv_rs_bringup_note(pci: *mut c_void, stage: u32, value: u32);
}

pub(crate) struct NonContextInit {
    registers: FirmwareBytes,
    golden: Option<GoldenInit>,
    /// The PES masks the last `initialize` made the SM order from (0x2080121b answers it).
    pes: Cell<Option<PesMasks>>,
}

impl NonContextInit {
    #[inline(never)]
    pub(crate) unsafe fn request(pci: *mut c_void, with_golden: bool) -> Result<Self, i32> {
        unsafe {
            let data =
                FirmwareBytes::request(pci, crate::gp107_firmware::gp100_file!("gr/sw_nonctx"))?;
            if !pascal_gr_init::validate(data.bytes()) {
                return Err(-22);
            }
            let golden = with_golden.then(|| GoldenInit::request(pci)).transpose()?;
            Ok(Self {
                registers: data,
                golden,
                pes: Cell::new(None),
            })
        }
    }

    /// The PES masks of the SM order the last `initialize` programmed.
    pub(crate) fn pes_masks(&self) -> Option<PesMasks> {
        self.pes.get()
    }

    pub(crate) fn initialize_context(
        &self,
        guard: &mut LockedGpuRegisters,
        buffer_base: u64,
    ) -> Result<(), i32> {
        self.golden.as_ref().ok_or(-22)?.program(guard, buffer_base)
    }

    /// Run under the GPU register lock immediately after resetting GR. The
    /// caller owns cleanup and ensures no FIFO channels can address GR.
    #[inline(never)]
    pub(crate) fn initialize(
        &self,
        guard: &mut LockedGpuRegisters,
    ) -> Result<GrFloorsweeping, i32> {
        let (topology, rows) =
            pascal_gr_init::initialize(guard, self.registers.bytes(), self, -22)?;
        unsafe { nv_rs_bringup_note(guard.pci_token(), 0x4c47_004d, rows as u32) };
        self.pes.set(Some(topology.pes_masks()));
        Ok(topology.floorsweeping())
    }
}

impl nv_rs_core::gpu::registers::RegisterAccess for LockedGpuRegisters {
    type Error = i32;

    fn read_reg(&mut self, offset: u32) -> Result<u32, i32> {
        LockedGpuRegisters::read(self, offset)
    }
    fn write_reg(&mut self, offset: u32, value: u32) -> Result<(), i32> {
        LockedGpuRegisters::write(self, offset, value)
    }
}

impl pascal_gr_init::GrProfile<LockedGpuRegisters> for NonContextInit {
    type Topology = Topology;

    fn wait_idle(&self, guard: &mut LockedGpuRegisters) -> Result<(), i32> {
        let mut clock = LinuxClock;
        let start = clock.monotonic_ns();
        loop {
            let _ = guard.read(GR_ACTIVITY)?;
            if guard.read(GR_STATUS)? & 1 == 0 {
                return Ok(());
            }
            if clock.monotonic_ns().wrapping_sub(start) >= 2_000_000_000 {
                return Err(-110);
            }
            unsafe { nv_rs_os_schedule_tick() };
        }
    }
    fn topology(&self, guard: &mut LockedGpuRegisters) -> Result<Topology, i32> {
        read_topology(guard)
    }
    fn raster(&self, guard: &mut LockedGpuRegisters, topology: &Topology) -> Result<(), i32> {
        let pci = guard.pci_token();
        topology.program_raster(guard, |stage, value| unsafe {
            nv_rs_bringup_note(pci, stage, value)
        })
    }
    fn exceptions(&self, guard: &mut LockedGpuRegisters, topology: &Topology) -> Result<(), i32> {
        topology.initialize_exceptions(guard)
    }
}

pub(crate) use nv_rs_core::gpu::gp100_gr::GOLDEN_BUFFER_BYTES;
use nv_rs_core::gpu::gp100_gr::{ContextInit, Topology};
use nv_rs_core::gpu::gp100_sm_order::PesMasks;

/// The compute class the context self-test binds (PASCAL_COMPUTE_A).
pub(crate) const COMPUTE_CLASS: u32 = nv_rs_core::gpu::pascal_grctx::GP100_COMPUTE_CLASS;

struct GoldenInit {
    context: FirmwareBytes,
    bundles: FirmwareBytes,
    methods: FirmwareBytes,
}

impl GoldenInit {
    unsafe fn request(pci: *mut c_void) -> Result<Self, i32> {
        unsafe {
            let context =
                FirmwareBytes::request(pci, crate::gp107_firmware::gp100_file!("gr/sw_ctx"))?;
            let bundles = FirmwareBytes::request(
                pci,
                crate::gp107_firmware::gp100_file!("gr/sw_bundle_init"),
            )?;
            let methods = FirmwareBytes::request(
                pci,
                crate::gp107_firmware::gp100_file!("gr/sw_method_init"),
            )?;
            let _ = ContextInit::new(context.bytes(), bundles.bytes(), methods.bytes())?;
            Ok(Self {
                context,
                bundles,
                methods,
            })
        }
    }

    #[inline(never)]
    fn program(&self, guard: &mut LockedGpuRegisters, buffer_base: u64) -> Result<(), i32> {
        let pci = guard.pci_token();
        ContextInit::new(
            self.context.bytes(),
            self.bundles.bytes(),
            self.methods.bytes(),
        )?
        .program(guard, buffer_base, wait_graphics, |stage, value| unsafe {
            nv_rs_bringup_note(pci, stage, value)
        })
    }
}

#[inline(never)]
fn wait_graphics(guard: &mut LockedGpuRegisters, status: u32, busy: u32) -> Result<(), i32> {
    let mut clock = LinuxClock;
    let start = clock.monotonic_ns();
    loop {
        if guard.read(status)? & busy == 0 {
            return Ok(());
        }
        if clock.monotonic_ns().wrapping_sub(start) >= 2_000_000_000 {
            return Err(-110);
        }
        unsafe { nv_rs_os_schedule_tick() };
    }
}

fn read_topology(guard: &mut LockedGpuRegisters) -> Result<Topology, i32> {
    let pci = guard.pci_token();
    Topology::read(guard, |stage, value| unsafe {
        nv_rs_bringup_note(pci, stage, value)
    })
}
