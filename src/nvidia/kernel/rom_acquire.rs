//! Actual supplied-image source acquisition with retained GPU/CPU ownership.
use crate::{gpu::GpuLease, rom::OwnedCandidate, rom_cache::LinuxRomStorage};
use core::ffi::c_void;
use nv_rs_abi::NvStatus;
#[cfg(not(nv_rs_unified))]
unsafe extern "C" {
    fn nv_rs_rom_acpi_read(
        pci: *mut c_void,
        offset: u32,
        bytes: u32,
        destination: *mut c_void,
        status: *mut u32,
    ) -> i32;
}

/// Outcome of a single ACPI `_ROM` chunk read via [`read_acpi_rom_chunk`].
#[allow(dead_code)] // unused in `tests/rom-fw-mock` which includes `rom_acquire.rs` directly
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AcpiRomReadError {
    /// Transport or PCI device error (`rc != 0`, e.g. `-ENODEV` on removal).
    Transport(i32),
    /// ACPI `_ROM` returned a non-zero `NvStatus` (`0xffff` `NV_ERR_GENERIC` for
    /// short reads / `_ROM` evaluation failures / malformed output per stock
    /// `_nv049576rm`, `0x1f` missing handle / invalid argument, `0x3d` invalid
    /// pointer, `0x56` unsupported or atomic context).
    Status(u32),
}

/// Read one firmware chunk without losing the distinction between PCI and firmware errors.
///
/// # Safety
/// `pci` must be a valid `nv_rs_pci` token owned by the caller (or null, which
/// `nv_rs_rom_acpi_read` rejects with `-ENODEV`).
#[allow(dead_code)] // unused in `tests/rom-fw-mock` which includes `rom_acquire.rs` directly
pub(crate) unsafe fn read_acpi_rom_chunk(
    pci: *mut c_void,
    offset: u32,
    dst: &mut [u8],
) -> Result<(), AcpiRomReadError> {
    let len = u32::try_from(dst.len()).map_err(|_| AcpiRomReadError::Transport(-22))?;
    if len > 4096 {
        return Err(AcpiRomReadError::Status(0x1f));
    }
    #[cfg(nv_rs_unified)]
    let status = unsafe { crate::rom_acpi_native::read_chunk(pci, offset, dst) }
        .map_err(AcpiRomReadError::Transport)?;
    #[cfg(all(test, feature = "host"))]
    let status = acpi_chunk_tests::read(pci, offset, dst)?;
    #[cfg(not(any(nv_rs_unified, all(test, feature = "host"))))]
    let status = {
        let mut status = 0xffffu32;
        let rc = unsafe { nv_rs_rom_acpi_read(pci, offset, len, dst.as_mut_ptr().cast(), &mut status) };
        if rc != 0 {
            return Err(AcpiRomReadError::Transport(rc));
        }
        status
    };
    if status != 0 {
        return Err(AcpiRomReadError::Status(status));
    }
    Ok(())
}
struct Acpi<'a> {
    gpu: &'a GpuLease,
    pci: *mut c_void,
}
impl nv_rs_core::gpu::rom_acpi::Read for Acpi<'_> {
    fn read(&mut self, offset: u32, destination: &mut [u8]) -> Result<NvStatus, NvStatus> {
        self.gpu.identity().map_err(|_| NvStatus(0xffff))?;
        match unsafe { read_acpi_rom_chunk(self.pci, offset, destination) } {
            Ok(()) => Ok(NvStatus(0)),
            Err(AcpiRomReadError::Status(value)) => Ok(NvStatus(value)),
            Err(AcpiRomReadError::Transport(_)) => Err(NvStatus(0xffff)),
        }
    }
}
use nv_rs_core::gpu::{
    registers::RegisterIo, rom_acquire, rom_dcb_factory::Gv100PfFactory, rom_source, RuntimeVariant,
};
#[must_use = "retain the candidate and owning GPU while resolving the reported next source"]
pub struct Attempt {
    // Temporary storage must drop before its module-owning GPU token.
    core: rom_acquire::Attempt<LinuxRomStorage>,
    gpu: GpuLease,
    runtime: RuntimeVariant,
}
#[must_use = "a selected source still requires complete tail/cache/FW construction"]
pub struct Candidate {
    temporary: rom_acquire::Temporary<LinuxRomStorage>,
    gpu: GpuLease,
}
/// Existing supplied-source API name remains a compatible alias.
pub type SuppliedCandidate = Candidate;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Unavailable(i32),
    Factory(NvStatus),
    Removed(i32),
    Stage(rom_acquire::Error),
}
pub struct Failure {
    pub error: Error,
    pub owner: Option<Attempt>,
}
impl Attempt {
    /// # Safety
    /// Sourcepolicy/PMU presence/existing-image facts, runtime and metadata are
    /// from this GPU's actual serialized owning source factory. Display's
    /// object/child/interface route is owned and synchronized through this call.
    /// The supplied bytes are the actual constructor input (not a later source
    /// substituted ahead of registry/platform priority). No winner is inferred
    /// from a raw snapshot. Full tail and consumers remain separate obligations.
    #[allow(clippy::too_many_arguments, clippy::result_large_err)]
    pub unsafe fn supplied<const N: usize, D: RegisterIo>(
        owner: &GpuLease,
        runtime: RuntimeVariant,
        policy: rom_acquire::Policy,
        state: &mut rom_acquire::State<N>,
        provided: Option<&[u8]>,
        display: Option<rom_source::Display<'_, D>>,
    ) -> Result<Self, Failure> {
        // SAFETY: `gpu.lock_register_io()` serializes this GPU's operation mutex in sleepable
        // non-recursive context and drops `boot` before returning; caller upholds `supplied`'s
        // safety contract for the source factory, runtime, policy, state, and display inputs.
        unsafe {
            let gpu = owner.try_clone().map_err(|error| Failure {
                error: Error::Unavailable(error),
                owner: None,
            })?;
            let mut boot = gpu.lock_register_io().map_err(|error| Failure {
                error: Error::Unavailable(error),
                owner: None,
            })?;
            let (architecture, implementation) = gpu.identity().map_err(|error| Failure {
                error: Error::Unavailable(error),
                owner: None,
            })?;
            let binding = rom_source::Selection::select(architecture, implementation, runtime)
                .map_err(|status| Failure {
                    error: Error::Factory(status),
                    owner: None,
                })?;
            let factory = Gv100PfFactory::select(architecture, implementation, runtime).map_err(
                |status| Failure {
                    error: Error::Factory(status),
                    owner: None,
                },
            )?;
            let core = rom_acquire::supplied(
                binding,
                factory,
                policy,
                state,
                provided,
                LinuxRomStorage,
                &mut boot,
                display,
            );
            let available = gpu.identity();
            drop(boot);
            let attempt = Self { core, gpu, runtime };
            if let Err(error) = available {
                return Err(Failure {
                    error: Error::Removed(error),
                    owner: Some(attempt),
                });
            }
            Ok(attempt)
        }
    }
    pub fn decision(&self) -> rom_acquire::Decision {
        self.core.decision()
    }
    pub fn observed(&self) -> rom_acquire::Observed {
        self.core.observed()
    }
    pub fn temporary_bytes(&self) -> Result<Option<&[u8]>, i32> {
        self.gpu.identity()?;
        Ok(self.core.temporary().and_then(|t| t.bytes()))
    }
    /// # Safety
    /// state is this attempt's actual retained constructor state; cache is the
    /// serialized live global image owner, retained through the entire copy.
    /// owner_key is this GPU's actual+d70 identifier, never an untrusted handle.
    pub unsafe fn resume_cache<const N: usize>(
        &mut self,
        state: &mut rom_acquire::State<N>,
        cache: &nv_rs_core::gpu::rom_cache::Cache<LinuxRomStorage>,
        owner_key: u64,
    ) -> Result<rom_acquire::Decision, Error> {
        // SAFETY: `self.gpu.lock_register_io()` acquires this GPU's sleepable operation mutex
        // non-recursively and drops `_operation` on return; caller upholds `resume_cache`'s
        // safety contract for `state`, `cache`, and `owner_key`.
        unsafe {
            let _operation = self.gpu.lock_register_io().map_err(Error::Unavailable)?;
            let result = self
                .core
                .resume_cache(state, cache, owner_key)
                .map_err(Error::Stage)?;
            self.gpu.identity().map_err(Error::Removed)?;
            Ok(result)
        }
    }
    /// # Safety
    /// The actual same-GPU source factory owns GPIO20f0 selected006045/057325,
    /// VBIOS168=060195 and KernelBif1e90 selected005901/039154. gpu921 is the
    /// actual bypass byte; these facts cannot be inferred from boot identity.
    /// State is this attempt's retained constructor state. Physical byte tails
    /// and ranges beyond the recovered512KiB aperture remain unsupported.
    pub unsafe fn resume_prom<const N: usize>(
        &mut self,
        state: &mut rom_acquire::State<N>,
        gpu921: bool,
    ) -> Result<rom_acquire::Decision, Error> {
        // SAFETY: `self.gpu.lock_register_io()` acquires this GPU's sleepable operation mutex
        // non-recursively and drops `io` on return; caller upholds `resume_prom`'s safety
        // contract for `state`, `gpu921`, and same-GPU source factory prerequisites.
        unsafe {
            // Reject wrong source priority before taking an operation or reading.
            if self.core.decision() != rom_acquire::Decision::Need(rom_acquire::Next::Prom) {
                return Err(Error::Stage(rom_acquire::Error::InvalidContinuation));
            }
            let mut io = self.gpu.lock_register_io().map_err(Error::Unavailable)?;
            let (architecture, implementation) = self.gpu.identity().map_err(Error::Unavailable)?;
            let selection = nv_rs_core::gpu::rom::PromSelection::select(
                architecture,
                implementation,
                self.runtime,
            )
            .map_err(Error::Factory)?;
            let result = self
                .core
                .resume_prom(state, selection, gpu921, &mut io)
                .map_err(Error::Stage)?;
            self.gpu.identity().map_err(Error::Removed)?;
            Ok(result)
        }
    }
    /// # Safety
    /// State/timeout session and services belong to this GPU's actual source
    /// factory and GPU1e08 defaults; PCI is its owned Linux lease. ACPI handle
    /// follows the device lifetime under this operation guard. No registry key
    /// or boot identity supplies the unresolved source/runtime policy facts.
    pub unsafe fn resume_acpi<const N: usize, T: nv_rs_core::gpu::timeout::Io>(
        &mut self,
        pci: *mut c_void,
        state: &mut rom_acquire::State<N>,
        session: &mut nv_rs_core::gpu::timeout::Session,
        time: &mut T,
    ) -> Result<rom_acquire::Decision, Error> {
        // SAFETY: `self.gpu.matches_pci(pci)` checks that `pci` matches this GPU lease,
        // `self.gpu.lock_register_io()` serializes this GPU's sleepable operation mutex
        // non-recursively and drops `_operation` on return, and caller upholds `resume_acpi`'s
        // safety contract for `pci`, `state`, `session`, and `time`.
        unsafe {
            if !matches!(
                self.core.decision(),
                rom_acquire::Decision::Need(rom_acquire::Next::Acpi { .. })
            ) {
                return Err(Error::Stage(rom_acquire::Error::InvalidContinuation));
            }
            if !self.gpu.matches_pci(pci) {
                return Err(Error::Unavailable(-18));
            }
            let _operation = self.gpu.lock_register_io().map_err(Error::Unavailable)?;
            let mut reader = Acpi {
                gpu: &self.gpu,
                pci,
            };
            let result = self
                .core
                .resume_acpi(state, &mut reader, session, time)
                .map_err(Error::Stage)?;
            self.gpu.identity().map_err(Error::Removed)?;
            Ok(result)
        }
    }
    #[allow(clippy::result_large_err)] // caller must retain the entire failed source owner
    pub fn into_selected(self) -> Result<Candidate, Self> {
        let Self { core, gpu, runtime } = self;
        match core.into_selected() {
            Ok(selected) => Ok(Candidate {
                temporary: selected.into_temporary(),
                gpu,
            }),
            Err(core) => Err(Self { core, gpu, runtime }),
        }
    }
}
impl Candidate {
    pub fn bytes(&self) -> Result<&[u8], i32> {
        self.gpu.identity()?;
        self.temporary.bytes().ok_or(-5)
    }
    pub fn capacity(&self) -> usize {
        self.temporary.capacity()
    }
    pub const fn source_id(&self) -> u8 {
        self.temporary.source_id()
    }
}
unsafe impl OwnedCandidate for Candidate {
    fn clone_lifetime(&self) -> Result<GpuLease, i32> {
        self.gpu.try_clone()
    }
    fn bytes(&self) -> Result<&[u8], i32> {
        self.bytes()
    }
    fn with_tail_candidate<T>(
        &mut self,
        apply: impl FnOnce(&mut [u8], &mut usize) -> T,
    ) -> Result<T, i32> {
        self.gpu.identity()?;
        self.temporary.with_backing(apply).ok_or(-5)
    }
}

// Retained source storage/GPU ownership must not be discarded to shrink errors.
const _: () = assert!(core::mem::size_of::<Failure>() <= 256);

#[cfg(all(test, feature = "host"))]
pub(crate) mod acpi_chunk_tests {
    use super::{read_acpi_rom_chunk, AcpiRomReadError};
    use core::ffi::c_void;
    use core::marker::PhantomData;

    #[derive(Default)]
    struct Fixture {
        rc: i32,
        status: u32,
        fill: u8,
        image: Option<std::boxed::Box<[u8]>>,
        fail_once: Option<u32>,
        fail_call: Option<u32>,
        stats: (u32, u32, u32, *mut c_void),
    }

    std::thread_local! {
        static ROM: std::cell::RefCell<Fixture> = std::cell::RefCell::new(Fixture {
            status: 0x56,
            ..Fixture::default()
        });
    }

    pub(super) fn read(pci: *mut c_void, offset: u32, dst: &mut [u8]) -> Result<u32, AcpiRomReadError> {
        ROM.with_borrow_mut(|rom| {
            rom.stats = (rom.stats.0 + 1, offset, dst.len() as u32, pci);
            if rom.rc != 0 {
                return Err(AcpiRomReadError::Transport(rom.rc));
            }
            if rom.status != 0 {
                return Ok(rom.status);
            }
            if rom.fail_call == Some(rom.stats.0) {
                return Ok(0xffff);
            }
            if rom.fail_once == Some(offset) {
                rom.fail_once = None;
                return Ok(0xffff);
            }
            if let Some(image) = &rom.image {
                let Some(bytes) = image.get(offset as usize..).and_then(|tail| tail.get(..dst.len())) else {
                    return Ok(0xffff);
                };
                dst.copy_from_slice(bytes);
            } else {
                for (i, byte) in dst.iter_mut().enumerate() {
                    *byte = rom.fill.wrapping_add(i as u8);
                }
            }
            Ok(0)
        })
    }

    fn configure(rc: i32, status: u32, fill: u8) {
        ROM.set(Fixture { rc, status, fill, ..Fixture::default() });
    }

    fn stats() -> (u32, u32, u32, *mut c_void) {
        ROM.with_borrow(|rom| rom.stats)
    }

    pub(crate) struct AcpiImageGuard(PhantomData<*const ()>);

    impl AcpiImageGuard {
        pub(crate) fn install(image: &[u8]) -> Self {
            ROM.set(Fixture { image: Some(image.into()), ..Fixture::default() });
            Self(PhantomData)
        }

        pub(crate) fn fail_call(&self, call: u32) {
            ROM.with_borrow_mut(|rom| rom.fail_call = (call != 0).then_some(call));
        }

        pub(crate) fn calls(&self) -> u32 {
            stats().0
        }

        /// Simulate a single failed firmware fetch without poisoning retries.
        pub(crate) fn fail_once(&self, offset: u32) {
            ROM.with_borrow_mut(|rom| rom.fail_once = Some(offset));
        }
    }

    impl Drop for AcpiImageGuard {
        fn drop(&mut self) {
            configure(0, 0x56, 0);
        }
    }

    #[test]
    fn read_acpi_rom_chunk_succeeds_and_forwards_parameters() {
        let _guard = AcpiImageGuard(PhantomData);
        let fake_pci = 0x1234usize as *mut c_void;
        configure(0, 0, 0x40);

        let mut small = [0u8; 16];
        // SAFETY: host test fixture treats `fake_pci` as an opaque token; `small` is writable.
        let res = unsafe { read_acpi_rom_chunk(fake_pci, 0x1000, &mut small) };
        assert_eq!(res, Ok(()));
        assert_eq!(stats(), (1, 0x1000, 16, fake_pci));
        for (i, b) in small.iter().enumerate() {
            assert_eq!(*b, 0x40u8.wrapping_add(i as u8));
        }

        // Exact 4096-byte boundary must be admitted and copied cleanly.
        configure(0, 0, 0xa5);
        let mut full = [0u8; 4096];
        // SAFETY: `full` is a writable 4096-byte buffer; host fixture never dereferences `fake_pci`.
        let res_full = unsafe { read_acpi_rom_chunk(fake_pci, 0x2000, &mut full) };
        assert_eq!(res_full, Ok(()));
        assert_eq!(stats(), (1, 0x2000, 4096, fake_pci));
        assert_eq!(full[0], 0xa5);
        assert_eq!(full[4095], 0xa5u8.wrapping_add(255));
    }

    #[test]
    fn read_acpi_rom_chunk_classifies_transport_failures_and_firmware_statuses() {
        let _guard = AcpiImageGuard(PhantomData);
        let mut buf = [0u8; 64];

        // Transport errors (`rc != 0`) take precedence even when firmware status is 0 or nonzero.
        for (rc, status) in [(-19i32, 0u32), (-5, 0xffff), (-22, 0x56)] {
            configure(rc, status, 0);
            // SAFETY: `buf` is writable; host fixture returns `rc` without dereferencing null.
            let err = unsafe { read_acpi_rom_chunk(core::ptr::null_mut(), 0, &mut buf) };
            assert_eq!(err, Err(AcpiRomReadError::Transport(rc)));
            assert_eq!(stats().0, 1);
        }

        // Zero transport return with nonzero `NvStatus` maps to `AcpiRomReadError::Status`.
        for status in [0xffffu32, 0x1f, 0x3d, 0x56] {
            configure(0, status, 0);
            // SAFETY: `buf` is writable; host fixture writes `status` and returns 0.
            let err = unsafe { read_acpi_rom_chunk(core::ptr::null_mut(), 0x200, &mut buf) };
            assert_eq!(err, Err(AcpiRomReadError::Status(status)));
            assert_eq!(stats().0, 1);
        }
    }

    #[test]
    fn read_acpi_rom_chunk_rejects_oversized_requests_before_read() {
        let _guard = AcpiImageGuard(PhantomData);
        configure(0, 0, 0x11);

        let mut oversized = [0u8; 4097];
        // SAFETY: `oversized` is writable; wrapper rejects `> 4096` before invoking C FFI.
        let err = unsafe { read_acpi_rom_chunk(core::ptr::null_mut(), 0, &mut oversized) };
        assert_eq!(err, Err(AcpiRomReadError::Status(0x1f)));
        assert_eq!(stats().0, 0, "oversized request must not reach the reader");
    }
}
