// SPDX-License-Identifier: MIT

//! MMIO apertures, bounds, and access ordering for a retained PCI lease.

use super::*;

const ERANGE: i32 = -(bindings::ERANGE as i32);
const ENOMEM: i32 = -(bindings::ENOMEM as i32);

#[derive(Clone, Copy)]
pub(super) struct Mapping {
    pub(super) base: *mut c_void,
    pub(super) len: u64,
}

impl Mapping {
    const EMPTY: Self = Self {
        base: ptr::null_mut(),
        len: 0,
    };

    fn within(self, offset: u64, bytes: u64) -> Status<*mut c_void> {
        if self
            .len
            .checked_sub(offset)
            .is_none_or(|remaining| bytes > remaining)
        {
            return Err(ERANGE);
        }
        Ok(self.base.cast::<u8>().wrapping_add(offset as usize).cast())
    }
}

pub(super) struct Windows {
    bar1: Mapping,
    bar2: Mapping,
    wc: Mapping,
}

#[derive(Clone, Copy)]
enum Window {
    Bar1,
    Bar2,
    Wc,
}

impl Window {
    fn bar(self, dev: *mut bindings::pci_dev) -> usize {
        match self {
            Self::Bar2 => GpuBar::Instance,
            Self::Bar1 | Self::Wc => GpuBar::Video,
        }.resource_index(dev)
    }

    fn mapping(self, windows: &mut Windows) -> &mut Mapping {
        match self {
            Self::Bar1 => &mut windows.bar1,
            Self::Bar2 => &mut windows.bar2,
            Self::Wc => &mut windows.wc,
        }
    }

    fn map(self, raw: *mut c_void, offset: u64, bytes: u64) -> Status {
        let pci = unsafe { lease(raw) }?;
        if bytes == 0 || (offset | bytes) & 0xfff != 0 {
            return Err(EINVAL);
        }
        if cfg!(nv_rs_pci_edu) {
            return Err(ENODEV);
        }
        let mut locked = pci.lock();
        locked.alive()?;
        let mapping = self.mapping(&mut locked.state().windows);
        if !mapping.base.is_null() {
            return Err(EBUSY);
        }

        let bar = self.bar(pci.pdev);
        if !memory_bar(pci.pdev, bar)
            || resource_len(pci.pdev, bar)
                .checked_sub(bytes)
                .is_none_or(|last| offset > last)
        {
            return Err(ENXIO);
        }

        let base = unsafe {
            match self {
                Self::Bar1 => bindings::pci_iomap_range(pci.pdev, bar as _, offset as _, bytes as _),
                Self::Bar2 => bindings::pci_iomap(pci.pdev, bar as _, bytes as _),
                Self::Wc => map_wc(pci.pdev, offset, bytes),
            }
        };
        if base.is_null() {
            return Err(ENOMEM);
        }
        *mapping = Mapping { base, len: bytes };
        Ok(())
    }

    fn release(self, pdev: *mut bindings::pci_dev, mapping: &mut Mapping) {
        if !mapping.base.is_null() {
            unsafe {
                match self {
                    Self::Wc => bindings::iounmap(mapping.base),
                    _ => bindings::pci_iounmap(pdev, mapping.base),
                }
            };
            *mapping = Mapping::EMPTY;
        }
    }

    fn unmap(self, raw: *mut c_void) {
        if let Ok(pci) = unsafe { lease(raw) } {
            let mut locked = pci.lock();
            self.release(pci.pdev, self.mapping(&mut locked.state().windows));
        }
    }
}

pub(super) unsafe fn release_all(pci: &Lease) {
    // There are no callers or IRQ owners at the last reference.
    let windows = unsafe { &mut (*pci.state.get()).windows };
    Window::Bar2.release(pci.pdev, &mut windows.bar2);
    Window::Wc.release(pci.pdev, &mut windows.wc);
    Window::Bar1.release(pci.pdev, &mut windows.bar1);
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_pci_bar0_info(
    raw: *mut c_void,
    mapped: *mut u64,
    physical: *mut u64,
    bytes: *mut u64,
) -> i32 {
    errno((|| {
        let pci = unsafe { lease(raw) }?;
        if mapped.is_null() || physical.is_null() || bytes.is_null() {
            return Err(EINVAL);
        }
        if pci.removed() {
            return Err(ENODEV);
        }
        unsafe {
            mapped.write(pci.bar0.base.addr() as u64);
            physical.write(resource_start(pci.pdev, 0));
            bytes.write(pci.bar0.len);
        }
        Ok(())
    })())
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_pci_bar1_bytes(raw: *mut c_void, bytes: *mut u64) -> i32 {
    errno((|| {
        let pci = unsafe { lease(raw) }?;
        if bytes.is_null() {
            return Err(EINVAL);
        }
        if cfg!(nv_rs_pci_edu) || pci.removed() {
            return Err(ENODEV);
        }
        if !memory_bar(pci.pdev, GpuBar::Video.resource_index(pci.pdev)) {
            return Err(ENXIO);
        }
        unsafe { bytes.write(resource_len(pci.pdev, GpuBar::Video.resource_index(pci.pdev))) };
        Ok(())
    })())
}

enum Access32 {
    Read(*mut u32),
    Write(u32),
}

impl Access32 {
    fn validate(&self, offset: u64) -> Status {
        if offset & 3 != 0 || matches!(self, Self::Read(out) if out.is_null()) {
            Err(EINVAL)
        } else {
            Ok(())
        }
    }

    fn run(self, mapping: Mapping, offset: u64) -> Status {
        self.run_after(mapping, offset, || {})
    }

    fn run_after(self, mapping: Mapping, offset: u64, before_write: impl FnOnce()) -> Status {
        let address = mapping.within(offset, 4)?;
        before_write();
        // SAFETY: Offset and destination were validated under the caller's lease.
        unsafe {
            match self {
                Self::Read(out) => out.write(bindings::readl(address)),
                Self::Write(value) => bindings::writel(value, address),
            }
        }
        Ok(())
    }
}

fn access32(raw: *mut c_void, window: Option<Window>, offset: u64, access: Access32) -> Status {
    let pci = unsafe { lease(raw) }?;
    access.validate(offset)?;
    let mut locked = pci.lock();
    locked.alive()?;
    let map = match window {
        Some(which) => {
            let map = *which.mapping(&mut locked.state().windows);
            if map.base.is_null() {
                return Err(ENXIO);
            }
            map
        }
        None => pci.bar0,
    };
    access.run(map, offset)
}

/// # Safety
/// The caller retains the PCI lease for this access.
pub(crate) unsafe fn read_bar0(raw: *mut c_void, offset: u64) -> Status<u32> {
    let mut value = 0;
    access32(raw, None, offset, Access32::Read(&mut value))?;
    Ok(value)
}

/// # Safety
/// The caller retains the PCI lease for this access.
pub(crate) unsafe fn write_bar0(raw: *mut c_void, offset: u64, value: u32) -> Status {
    access32(raw, None, offset, Access32::Write(value))
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_pci_read32(raw: *mut c_void, offset: u64, out: *mut u32) -> i32 {
    #[cfg(nv_rs_pci_edu)]
    if crate::gp100_profile::enabled() {
        // Let the adapter check access and perform a real EDU register read.
        return errno(access32(raw, None, 0, Access32::Read(out)).map(|()| {
            // SAFETY: the successful read above validated this caller's output.
            unsafe { out.write(crate::gp100_profile::read(offset)) };
        }));
    }
    errno(access32(raw, None, offset, Access32::Read(out)))
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_pci_write32(raw: *mut c_void, offset: u64, value: u32) -> i32 {
    #[cfg(nv_rs_pci_edu)]
    if crate::gp100_profile::enabled() {
        // EDU offset 4 is its test register. Record only admitted writes.
        return errno(access32(raw, None, 4, Access32::Write(value)).map(|()| {
            crate::gp100_profile::write(offset, value);
        }));
    }
    errno(access32(raw, None, offset, Access32::Write(value)))
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_pci_write32_unless_suspend_revoked(
    raw: *mut c_void,
    offset: u64,
    value: u32,
) -> i32 {
    // SAFETY: The adapter caller holds the PCI lease.
    errno(unsafe { write_bar0_unless_revoked(raw, offset, value) })
}

/// # Safety
/// The caller retains the PCI lease while publishing the command.
pub(crate) unsafe fn write_bar0_unless_revoked(raw: *mut c_void, offset: u64, value: u32) -> Status {
    // SAFETY: The caller retains the lease across the entire access.
    unsafe { write_bar0_after_unless_revoked(raw, offset, value, || {}) }
}

/// Validate the register without attempting a write or checking device liveness.
///
/// # Safety
/// The caller retains the PCI lease while validating the register.
pub(crate) unsafe fn check_bar0_write32(raw: *mut c_void, offset: u64) -> Status {
    // SAFETY: The owner's lease pins the BAR metadata.
    let pci = unsafe { lease(raw) }?;
    Access32::Write(0).validate(offset)?;
    pci.bar0.within(offset, 4).map(|_| ())
}

/// Run the publication hook only for an admitted write, under the suspend lock.
///
/// # Safety
/// The caller holds the PCI lease and the hook must not re-enter the adapter.
pub(crate) unsafe fn write_bar0_after_unless_revoked(
    raw: *mut c_void,
    offset: u64,
    value: u32,
    before_write: impl FnOnce(),
) -> Status {
    // SAFETY: The owner retains the PCI mapping until this call returns.
    let pci = unsafe { lease(raw) }?;
    let access = Access32::Write(value);
    access.validate(offset)?;
    let locked = pci.lock();
    locked.alive()?;
    if pci.suspend_dma_revoked.load(Ordering::Relaxed) {
        return Err(EIO);
    }
    access.run_after(pci.bar0, offset, before_write)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn nv_rs_pci_flush32(raw: *mut c_void, offset: u64, out: *mut u32) -> i32 {
    // The caller chooses a readback register with safe hardware semantics.
    unsafe { nv_rs_pci_read32(raw, offset, out) }
}

fn irq_access32(raw: *mut c_void, offset: u64, access: Access32) -> Status {
    irq_access32_after(raw, offset, access, || {})
}

fn irq_access32_after(
    raw: *mut c_void,
    offset: u64,
    access: Access32,
    before_write: impl FnOnce(),
) -> Status {
    // SAFETY: IRQ owners retain the lease and synchronize their IRQ before removal.
    let pci = unsafe { lease(raw) }?;
    access.validate(offset)?;
    if pci.removed() {
        return Err(ENODEV);
    }
    access.run_after(pci.bar0, offset, before_write)
}

/// Run the publication hook immediately before an admitted hard-IRQ write.
///
/// # Safety
/// The IRQ owner pins the lease until synchronization. The hook must be IRQ-safe.
pub(crate) unsafe fn write_bar0_irq_after(
    raw: *mut c_void,
    offset: u64,
    value: u32,
    before_write: impl FnOnce(),
) -> Status {
    irq_access32_after(raw, offset, Access32::Write(value), before_write)
}

/// # Safety
/// The IRQ owner pins the lease until the handler is synchronized.
pub(crate) unsafe fn read_bar0_irq(raw: *mut c_void, offset: u32) -> Status<u32> {
    let mut value = 0;
    irq_access32(raw, u64::from(offset), Access32::Read(&mut value))?;
    Ok(value)
}

/// # Safety
/// The IRQ owner pins the lease until the handler is synchronized.
pub(crate) unsafe fn write_bar0_irq(raw: *mut c_void, offset: u32, value: u32) -> Status {
    irq_access32(raw, u64::from(offset), Access32::Write(value))
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_pci_read32_irq(raw: *mut c_void, offset: u64, out: *mut u32) -> i32 {
    errno(irq_access32(raw, offset, Access32::Read(out)))
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_pci_write32_irq(raw: *mut c_void, offset: u64, value: u32) -> i32 {
    errno(irq_access32(raw, offset, Access32::Write(value)))
}

/// BAR1 diagnostic access through the retained register handle.
#[cfg(nv_rs_unified)]
impl crate::ga10x_gsp::Regs {
    pub(crate) fn map_bar1(&mut self, offset: u64, bytes: u64) -> Status {
        Window::Bar1.map(self.0, offset, bytes)
    }

    pub(crate) fn unmap_bar1(&mut self) {
        Window::Bar1.unmap(self.0);
    }

    pub(crate) fn read_bar1(&self, offset: u64, out: &mut u32) -> Status {
        access32(self.0, Some(Window::Bar1), offset, Access32::Read(out))
    }

    pub(crate) fn write_bar1(&mut self, offset: u64, value: u32) -> Status {
        access32(self.0, Some(Window::Bar1), offset, Access32::Write(value))
    }
}

/// # Safety
/// The caller pins the PCI lease through the read.
pub(crate) unsafe fn read_bar2(raw: *mut c_void, offset: u32) -> Status<u32> {
    let mut value = 0;
    access32(raw, Some(Window::Bar2), u64::from(offset), Access32::Read(&mut value))?;
    Ok(value)
}

/// # Safety
/// The caller pins the PCI lease through the write.
pub(crate) unsafe fn write_bar2(raw: *mut c_void, offset: u32, value: u32) -> Status {
    access32(raw, Some(Window::Bar2), u64::from(offset), Access32::Write(value))
}

macro_rules! aperture {
    ($window:ident, $unmap:ident, $read:ident, $write:ident) => {
        #[unsafe(no_mangle)]
        pub(crate) unsafe extern "C" fn $unmap(raw: *mut c_void) {
            Window::$window.unmap(raw);
        }

        #[unsafe(no_mangle)]
        pub(crate) unsafe extern "C" fn $read(raw: *mut c_void, offset: u64, out: *mut u32) -> i32 {
            errno(access32(
                raw,
                Some(Window::$window),
                offset,
                Access32::Read(out),
            ))
        }

        #[unsafe(no_mangle)]
        pub(crate) unsafe extern "C" fn $write(raw: *mut c_void, offset: u64, value: u32) -> i32 {
            errno(access32(
                raw,
                Some(Window::$window),
                offset,
                Access32::Write(value),
            ))
        }
    };
}
aperture!(
    Bar1,
    nv_rs_pci_bar1_unmap,
    nv_rs_pci_bar1_read32,
    nv_rs_pci_bar1_write32
);
aperture!(
    Bar2,
    nv_rs_pci_bar2_unmap,
    nv_rs_pci_bar2_read32,
    nv_rs_pci_bar2_write32
);

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_pci_bar1_map(raw: *mut c_void, offset: u64, bytes: u64) -> i32 {
    errno(Window::Bar1.map(raw, offset, bytes))
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_pci_bar2_map(raw: *mut c_void, bytes: u64) -> i32 {
    errno(Window::Bar2.map(raw, 0, bytes))
}

unsafe fn map_wc(pci: *mut bindings::pci_dev, offset: u64, bytes: u64) -> *mut c_void {
    #[cfg(target_arch = "aarch64")]
    unsafe {
        bindings::pci_iomap_wc_range(pci, GpuBar::Video.resource_index(pci) as _, offset as _, bytes as _)
    }
    #[cfg(not(target_arch = "aarch64"))]
    unsafe {
        bindings::ioremap_wc(resource_start(pci, GpuBar::Video.resource_index(pci)).wrapping_add(offset), bytes as _)
    }
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_pci_bar1_zero(raw: *mut c_void, offset: u64, bytes: u64) -> i32 {
    errno((|| {
        let pci = unsafe { lease(raw) }?;
        if bytes == 0 || (offset | bytes) & 0xfff != 0 { return Err(EINVAL); }
        if cfg!(nv_rs_pci_edu) { return Err(ENODEV); }
        let locked = pci.lock();
        locked.alive()?;
        let start = resource_start(pci.pdev, GpuBar::Video.resource_index(pci.pdev));
        if !memory_bar(pci.pdev, GpuBar::Video.resource_index(pci.pdev)) || start == 0 ||
            resource_len(pci.pdev, GpuBar::Video.resource_index(pci.pdev)).checked_sub(bytes).is_none_or(|max| offset > max) {
            return Err(ENXIO);
        }
        start.checked_add(offset).ok_or(ERANGE)?;
        let mapped = unsafe { map_wc(pci.pdev, offset, bytes) }.cast::<u8>();
        if mapped.is_null() { return Err(ENOMEM); }
        unsafe {
            // Clear the write-combined window in bulk, as the kernel I/O API
            // can choose the appropriate store sequence for the guest.
            bindings::memset_io(mapped.cast(), 0, bytes as _);
            nv_rs_pci_context_wc_flush();
            bindings::readl(mapped.add((bytes as usize).wrapping_sub(4)).cast());
            bindings::iounmap(mapped.cast());
        }
        Ok(())
    })())
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_pci_bar1_wc_map(raw: *mut c_void, offset: u64, bytes: u64) -> i32 {
    errno(Window::Wc.map(raw, offset, bytes))
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_pci_bar1_wc_unmap(raw: *mut c_void) {
    if !cfg!(nv_rs_pci_edu) {
        Window::Wc.unmap(raw);
    }
}

fn wc_mapping(pci: &Lease, offset: u64, width: u64) -> Status<Mapping> {
    if offset & (width.wrapping_sub(1)) != 0 {
        return Err(EINVAL);
    }
    if pci.removed() {
        return Err(ENODEV);
    }
    // SAFETY: WC callers serialize mapping and unmapping with the owning
    // GPU's context or fault path. They may run while sleeping is forbidden.
    let mapping = unsafe { (&raw const (*pci.state.get()).windows.wc).read() };
    if mapping.base.is_null() {
        return Err(ENODEV);
    }
    Ok(mapping)
}

fn wc_address(raw: *mut c_void, offset: u64, width: u64, count: u32) -> Status<*mut c_void> {
    // SAFETY: the context pins its PCI lease for the duration of the access.
    let pci = unsafe { lease(raw) }?;
    wc_mapping(pci, offset, width)?.within(offset, u64::from(count).wrapping_mul(width))
}

unsafe fn read_wc_word(address: *mut c_void) -> u64 {
    // One non-tearing transaction rather than two uncached GPU round trips.
    #[cfg(all(CONFIG_64BIT, not(nv_rs_pci_host)))]
    // SAFETY: the caller checked the complete, aligned 8-byte window access.
    unsafe { bindings::readq(address) }
    #[cfg(any(not(CONFIG_64BIT), nv_rs_pci_host))]
    // SAFETY: the same range covers both aligned halves, low half first.
    unsafe {
        let low = bindings::readl(address);
        let high = bindings::readl(address.byte_add(4));
        u64::from(low) | (u64::from(high) << 32)
    }
}

/// Read a contiguous run of page table words. The caller retains the PCI
/// lease and the WC mapping, and excludes other writers throughout the copy.
pub(crate) unsafe fn read_ptes(
    raw: *mut Lease,
    offset: u64,
    out: &mut [core::mem::MaybeUninit<u64>],
) -> Status {
    // SAFETY: the caller holds the lease until the copy has completed.
    let pci = unsafe { lease(raw.cast()) }?;
    let mapping = wc_mapping(pci, offset, 8)?;
    if out.is_empty() {
        return Ok(());
    }
    let bytes = core::mem::size_of_val(out);
    let address = mapping.within(offset, bytes as u64)?;
    #[cfg(not(nv_rs_pci_host))]
    // SAFETY: the source range is live WC memory. The destination slice
    // exclusively owns the full copy span, which is initialized synchronously.
    unsafe {
        bindings::memcpy_fromio(out.as_mut_ptr().cast(), address, bytes);
    }
    #[cfg(nv_rs_pci_host)]
    for (index, word) in out.iter_mut().enumerate() {
        // SAFETY: the entire range was checked above. Host MMIO models 32-bit reads.
        word.write(unsafe { read_wc_word(address.byte_add(index * 8)) });
    }
    Ok(())
}

/// # Safety
/// The caller pins its lease and retains the WC window for this read.
pub(crate) unsafe fn wc_read(raw: *mut c_void, offset: u64) -> Status<u64> {
    let address = wc_address(raw, offset, 8, 1)?;
    // SAFETY: the aligned word falls entirely inside the pinned window.
    Ok(unsafe { read_wc_word(address) })
}

pub(crate) enum PteBatch<'a> {
    Values(&'a [u64]),
    Zero(u32),
}

/// The caller pins the live WC mapping until the final store fence.
pub(crate) unsafe fn store_ptes(raw: *mut c_void, offset: u64, batch: PteBatch<'_>) -> Status {
    let count = match batch {
        PteBatch::Values(values) => u32::try_from(values.len()).map_err(|_| EINVAL)?,
        PteBatch::Zero(n) => n,
    };
    if count == 0 {
        return Ok(());
    }
    let address = wc_address(raw, offset, 8, count)?.cast::<u64>();
    for index in 0..count as usize {
        let value = match batch {
            PteBatch::Values(values) => values[index],
            PteBatch::Zero(_) => 0,
        };
        // SAFETY: wc_address checked alignment and the entire mapped range.
        unsafe { bindings::writeq_relaxed(value, address.add(index).cast()) };
    }
    nv_rs_pci_context_wc_flush();
    Ok(())
}

/// # Safety
/// The caller pins its PCI lease and retains the WC aperture through the fence.
pub(crate) unsafe fn wc_write(raw: *mut c_void, offset: u64, value: u64) -> Status {
    // SAFETY: the pinned mapping outlives the single PTE store.
    unsafe { store_ptes(raw, offset, PteBatch::Values(&[value])) }
}

#[unsafe(no_mangle)]
pub(crate) extern "C" fn nv_rs_pci_context_wc_flush() {
    // Preserve the write-combining flush in atomic and interrupt contexts.
    #[cfg(target_arch = "x86_64")]
    unsafe { core::arch::asm!("sfence", options(nostack, preserves_flags)) };
    #[cfg(target_arch = "aarch64")]
    unsafe { core::arch::asm!("dsb st", options(nostack, preserves_flags)) };
}

fn wc_write32(
    raw: *mut c_void,
    offset: u64,
    count: u32,
    mut word: impl FnMut(usize) -> u32,
) -> Status {
    let address = wc_address(raw, offset, 4, count)?.cast::<u32>();
    for i in 0..count as usize {
        unsafe { bindings::writel_relaxed(word(i), address.add(i).cast()) };
    }
    nv_rs_pci_context_wc_flush();
    Ok(())
}

/// # Safety
/// The caller pins the lease and its mapped WC window until the store fence.
pub(crate) unsafe fn wc_words(raw: *mut c_void, offset: u64, words: &[u32]) -> Status {
    let count = u32::try_from(words.len()).map_err(|_| EINVAL)?;
    wc_write32(raw, offset, count, |i| words[i])
}

/// # Safety
/// The caller pins the lease and its mapped WC window until the store fence.
pub(crate) unsafe fn wc_fill(raw: *mut c_void, offset: u64, value: u32, count: u32) -> Status {
    wc_write32(raw, offset, count, |_| value)
}

/// # Safety
/// The caller pins the lease and its mapped WC window until the store fence.
pub(crate) unsafe fn wc_vram(raw: *mut c_void, offset: u64, start: u64, step: u64, flags: u64, count: u32) -> Status {
    wc_write_ptes(raw, offset, count, flags, |i| start.wrapping_add((i as u64).wrapping_mul(step)))
}

#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_pci_bar0_fill32(
    raw: *mut c_void,
    offset: u64,
    value: u32,
    count: u32,
) -> i32 {
    errno(unsafe { bar0_fill(raw, offset, value, count) })
}

/// The caller holds the lease and owns the BAR0 window for the entire write.
pub(crate) unsafe fn bar0_fill(raw: *mut c_void, offset: u64, value: u32, count: u32) -> Status {
    let pci = unsafe { lease(raw) }?;
    if offset & 3 != 0 {
        return Err(EINVAL);
    }
    let locked = pci.lock();
    locked.alive()?;
    if pci.bar0.base.is_null() {
        return Err(ENODEV);
    }
    let address = pci.bar0.within(offset, u64::from(count) * 4)?.cast::<u32>();
    for i in 0..count as usize {
        unsafe { bindings::writel(value, address.add(i).cast()) };
    }
    Ok(())
}

/// The caller owns the mapped BAR0 window and the table range.
pub(crate) unsafe fn bar0_vram(raw: *mut c_void, offset: u64, start: u64, step: u64, flags: u64, count: u32) -> Status {
    bar0_write_ptes(raw, offset, count, flags, |i| start.wrapping_add((i as u64).wrapping_mul(step)))
}

/// The caller owns the mapped BAR0 window and the table range.
pub(crate) unsafe fn bar0_sysmem(raw: *mut c_void, offset: u64, dmas: &[u64], flags: u64) -> Status {
    let count = u32::try_from(dmas.len()).map_err(|_| EINVAL)?;
    bar0_write_ptes(raw, offset, count, flags, |i| dmas[i])
}

/// The caller keeps the write-combining lease mapped through the store fence.
pub(crate) unsafe fn wc_sysmem(raw: *mut c_void, offset: u64, dmas: &[u64], flags: u64) -> Status {
    let count = u32::try_from(dmas.len()).map_err(|_| EINVAL)?;
    wc_write_ptes(raw, offset, count, flags, |i| dmas[i])
}

fn write_ptes(
    address: *mut c_void,
    count: u32,
    flags: u64,
    mut physical: impl FnMut(usize) -> u64,
) {
    let address = address.cast::<u64>();
    for i in 0..count as usize {
        // A single 64-bit MMIO store prevents a live PTE from tearing.
        unsafe { bindings::writeq_relaxed((physical(i) >> 4) | flags, address.add(i).cast()) };
    }
}

fn bar0_write_ptes(
    raw: *mut c_void,
    offset: u64,
    count: u32,
    flags: u64,
    physical: impl FnMut(usize) -> u64,
) -> Status {
    let pci = unsafe { lease(raw) }?;
    if offset & 7 != 0 {
        return Err(EINVAL);
    }
    let locked = pci.lock();
    locked.alive()?;
    if pci.bar0.base.is_null() {
        return Err(ENODEV);
    }
    let address = pci.bar0.within(offset, u64::from(count) * 8)?;
    write_ptes(address, count, flags, physical);
    unsafe { bindings::wmb() };
    Ok(())
}

fn wc_write_ptes(
    raw: *mut c_void,
    offset: u64,
    count: u32,
    flags: u64,
    physical: impl FnMut(usize) -> u64,
) -> Status {
    let address = wc_address(raw, offset, 8, count)?;
    write_ptes(address, count, flags, physical);
    nv_rs_pci_context_wc_flush();
    Ok(())
}

macro_rules! ptes {
    ($write:ident, $vram:ident, $sysmem:ident) => {
        #[unsafe(no_mangle)]
        pub(crate) unsafe extern "C" fn $vram(
            raw: *mut c_void,
            offset: u64,
            start: u64,
            step: u64,
            flags: u64,
            count: u32,
        ) -> i32 {
            errno($write(raw, offset, count, flags, |i| {
                start.wrapping_add((i as u64).wrapping_mul(step))
            }))
        }

        #[unsafe(no_mangle)]
        pub(crate) unsafe extern "C" fn $sysmem(
            raw: *mut c_void,
            offset: u64,
            dmas: *const u64,
            flags: u64,
            count: u32,
        ) -> i32 {
            if dmas.is_null() {
                return EINVAL;
            }
            errno($write(raw, offset, count, flags, |i| unsafe {
                dmas.add(i).read()
            }))
        }
    };
}
ptes!(
    bar0_write_ptes,
    nv_rs_pci_bar0_write_vram_ptes,
    nv_rs_pci_bar0_write_sysmem_ptes
);
ptes!(
    wc_write_ptes,
    nv_rs_pci_bar1_wc_write_vram_ptes,
    nv_rs_pci_bar1_wc_write_sysmem_ptes
);

/// The display interrupt mask and its software state share one IRQ-safe lock.
/// Caller holds the PCI lease and restores these flags on the acquiring CPU.
pub(crate) unsafe fn nv_rs_pci_disp_irq_lock(raw: *mut c_void) -> usize {
    let pci = unsafe { &*raw.cast::<Lease>() };
    unsafe { bindings::_raw_spin_lock_irqsave(pci.disp_irq.get()) as usize }
}

pub(crate) unsafe fn nv_rs_pci_disp_irq_unlock(raw: *mut c_void, flags: usize) {
    let pci = unsafe { &*raw.cast::<Lease>() };
    unsafe { bindings::_raw_spin_unlock_irqrestore(pci.disp_irq.get(), flags as c_ulong) };
}

macro_rules! irq_lock {
    ($lock:ident, $unlock:ident, $field:ident) => {
        #[unsafe(no_mangle)]
        pub(crate) unsafe extern "C" fn $lock(raw: *mut c_void) -> c_ulong {
            let pci = unsafe { &*raw.cast::<Lease>() };
            unsafe { bindings::_raw_spin_lock_irqsave(pci.$field.get()) }
        }

        #[unsafe(no_mangle)]
        pub(crate) unsafe extern "C" fn $unlock(raw: *mut c_void, flags: c_ulong) {
            let pci = unsafe { &*raw.cast::<Lease>() };
            unsafe { bindings::_raw_spin_unlock_irqrestore(pci.$field.get(), flags) };
        }
    };
}
irq_lock!(
    nv_rs_pci_timer_irq_lock,
    nv_rs_pci_timer_irq_unlock,
    timer_irq
);
irq_lock!(nv_rs_pci_fifo_irq_lock, nv_rs_pci_fifo_irq_unlock, fifo_irq);
irq_lock!(
    nv_rs_pci_context_irq_lock,
    nv_rs_pci_context_irq_unlock,
    context_irq
);
irq_lock!(
    nv_rs_pci_pmu_mutex_lock,
    nv_rs_pci_pmu_mutex_unlock,
    pmu_mutex_irq
);
irq_lock!(
    nv_rs_pci_pmu_dmem_lock,
    nv_rs_pci_pmu_dmem_unlock,
    pmu_dmem_irq
);

#[cfg(all(test, nv_rs_pci_host))]
#[test]
fn block_and_scalar_access_require_their_own_mapped_windows() {
    let _fixture = crate::host::start();
    let mut dev = bindings::pci_dev::new();
    let mut raw = ptr::null_mut();
    let mut out = [core::mem::MaybeUninit::new(42u64); 8];
    // SAFETY: the host model owns dev through the final put. The test
    // serializes all accesses and retains the opened lease throughout.
    unsafe {
        assert_eq!(nv_rs_pci_open(dev.raw(), &mut raw), 0);
        with_mmu_invalidate(raw, || {
            write_bar0(raw, 8, 0x1234).unwrap();
            assert_eq!(read_bar0_irq(raw, 8), Ok(0x1234));
            write_bar0_irq(raw, 8, 0x5678).unwrap();
            assert_eq!(read_bar0(raw, 8), Ok(0x5678));
        });
        // The live BAR0 does not authorize an unmapped BAR1 or BAR2.
        assert_eq!(read_ptes(raw.cast(), 0, &mut out), Err(ENODEV));
        assert!(out.iter().all(|word| word.assume_init() == 42));
        assert_eq!(store_ptes(raw, 0, PteBatch::Zero(8)), Err(ENODEV));
        assert_eq!(read_bar2(raw, 0), Err(ENXIO));
        assert_eq!(write_bar2(raw, 0, 1), Err(ENXIO));
        nv_rs_pci_put(raw);
    }
    assert!(dev.clean());
}
