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
    fn bar(self) -> usize {
        if matches!(self, Self::Bar2) {
            3
        } else {
            1
        }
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

        let bar = self.bar();
        if !memory_bar(pci.pdev, bar)
            || resource_len(pci.pdev, bar)
                .checked_sub(bytes)
                .is_none_or(|last| offset > last)
        {
            return Err(ENXIO);
        }

        let base = unsafe {
            match self {
                Self::Bar1 => bindings::pci_iomap_range(pci.pdev, 1, offset as _, bytes as _),
                Self::Bar2 => bindings::pci_iomap(pci.pdev, 3, bytes as _),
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

#[no_mangle]
unsafe extern "C" fn nv_rs_pci_bar0_info(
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

#[no_mangle]
unsafe extern "C" fn nv_rs_pci_bar1_bytes(raw: *mut c_void, bytes: *mut u64) -> i32 {
    errno((|| {
        let pci = unsafe { lease(raw) }?;
        if bytes.is_null() {
            return Err(EINVAL);
        }
        if cfg!(nv_rs_pci_edu) || pci.removed() {
            return Err(ENODEV);
        }
        if !memory_bar(pci.pdev, 1) {
            return Err(ENXIO);
        }
        unsafe { bytes.write(resource_len(pci.pdev, 1)) };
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
        let address = mapping.within(offset, 4)?;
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

#[no_mangle]
unsafe extern "C" fn nv_rs_pci_read32(raw: *mut c_void, offset: u64, out: *mut u32) -> i32 {
    errno(access32(raw, None, offset, Access32::Read(out)))
}

#[no_mangle]
unsafe extern "C" fn nv_rs_pci_write32(raw: *mut c_void, offset: u64, value: u32) -> i32 {
    errno(access32(raw, None, offset, Access32::Write(value)))
}

#[no_mangle]
unsafe extern "C" fn nv_rs_pci_flush32(raw: *mut c_void, offset: u64, out: *mut u32) -> i32 {
    // The caller chooses a readback register with safe hardware semantics.
    unsafe { nv_rs_pci_read32(raw, offset, out) }
}

fn irq_access32(raw: *mut c_void, offset: u64, access: Access32) -> Status {
    // IRQ owners retain the lease and synchronize their IRQ before removal.
    let pci = unsafe { lease(raw) }?;
    access.validate(offset)?;
    if pci.removed() {
        return Err(ENODEV);
    }
    access.run(pci.bar0, offset)
}

#[no_mangle]
unsafe extern "C" fn nv_rs_pci_read32_irq(raw: *mut c_void, offset: u64, out: *mut u32) -> i32 {
    errno(irq_access32(raw, offset, Access32::Read(out)))
}

#[no_mangle]
unsafe extern "C" fn nv_rs_pci_write32_irq(raw: *mut c_void, offset: u64, value: u32) -> i32 {
    errno(irq_access32(raw, offset, Access32::Write(value)))
}

macro_rules! aperture {
    ($window:ident, $unmap:ident, $read:ident, $write:ident) => {
        #[no_mangle]
        unsafe extern "C" fn $unmap(raw: *mut c_void) {
            Window::$window.unmap(raw);
        }

        #[no_mangle]
        unsafe extern "C" fn $read(raw: *mut c_void, offset: u64, out: *mut u32) -> i32 {
            errno(access32(
                raw,
                Some(Window::$window),
                offset,
                Access32::Read(out),
            ))
        }

        #[no_mangle]
        unsafe extern "C" fn $write(raw: *mut c_void, offset: u64, value: u32) -> i32 {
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

#[no_mangle]
unsafe extern "C" fn nv_rs_pci_bar1_map(raw: *mut c_void, offset: u64, bytes: u64) -> i32 {
    errno(Window::Bar1.map(raw, offset, bytes))
}

#[no_mangle]
unsafe extern "C" fn nv_rs_pci_bar2_map(raw: *mut c_void, bytes: u64) -> i32 {
    errno(Window::Bar2.map(raw, 0, bytes))
}

unsafe fn map_wc(pci: *mut bindings::pci_dev, offset: u64, bytes: u64) -> *mut c_void {
    #[cfg(target_arch = "aarch64")]
    unsafe {
        bindings::pci_iomap_wc_range(pci, 1, offset as _, bytes as _)
    }
    #[cfg(not(target_arch = "aarch64"))]
    unsafe {
        bindings::ioremap_wc(resource_start(pci, 1).wrapping_add(offset), bytes as _)
    }
}

#[no_mangle]
unsafe extern "C" fn nv_rs_pci_bar1_zero(raw: *mut c_void, offset: u64, bytes: u64) -> i32 {
    errno((|| {
        let pci = unsafe { lease(raw) }?;
        if bytes == 0 || (offset | bytes) & 0xfff != 0 { return Err(EINVAL); }
        if cfg!(nv_rs_pci_edu) { return Err(ENODEV); }
        let locked = pci.lock();
        locked.alive()?;
        let start = resource_start(pci.pdev, 1);
        if !memory_bar(pci.pdev, 1) || start == 0 ||
            resource_len(pci.pdev, 1).checked_sub(bytes).is_none_or(|max| offset > max) {
            return Err(ENXIO);
        }
        start.checked_add(offset).ok_or(ERANGE)?;
        let mapped = unsafe { map_wc(pci.pdev, offset, bytes) }.cast::<u8>();
        if mapped.is_null() { return Err(ENOMEM); }
        unsafe {
            for at in (0..bytes as usize).step_by(8) {
                bindings::writeq(0, mapped.add(at).cast());
            }
            nv_rs_pci_context_wc_flush();
            bindings::readl(mapped.add((bytes as usize).wrapping_sub(4)).cast());
            bindings::iounmap(mapped.cast());
        }
        Ok(())
    })())
}

#[no_mangle]
unsafe extern "C" fn nv_rs_pci_bar1_wc_map(raw: *mut c_void, offset: u64, bytes: u64) -> i32 {
    errno(Window::Wc.map(raw, offset, bytes))
}

#[no_mangle]
unsafe extern "C" fn nv_rs_pci_bar1_wc_unmap(raw: *mut c_void) {
    if !cfg!(nv_rs_pci_edu) {
        Window::Wc.unmap(raw);
    }
}

fn wc_address(raw: *mut c_void, offset: u64, width: u64, count: u32) -> Status<*mut c_void> {
    let pci = unsafe { lease(raw) }?;
    if offset & (width.wrapping_sub(1)) != 0 {
        return Err(EINVAL);
    }
    if pci.removed() {
        return Err(ENODEV);
    }
    // WC callers serialize mapping and unmapping with the owning GPU's
    // context or fault path. They may run while sleeping is forbidden.
    let mapping = unsafe { (&raw const (*pci.state.get()).windows.wc).read() };
    if mapping.base.is_null() {
        return Err(ENODEV);
    }
    mapping.within(offset, u64::from(count).wrapping_mul(width))
}

#[no_mangle]
unsafe extern "C" fn nv_rs_pci_bar1_wc_read64(raw: *mut c_void, offset: u64, out: *mut u64) -> i32 {
    errno((|| {
        if out.is_null() {
            return Err(EINVAL);
        }
        let address = wc_address(raw, offset, 8, 1)?;
        unsafe {
            let low = bindings::readl(address);
            let high = bindings::readl(address.cast::<u8>().add(4).cast());
            out.write(u64::from(low) | (u64::from(high) << 32));
        }
        Ok(())
    })())
}

#[no_mangle]
unsafe extern "C" fn nv_rs_pci_bar1_wc_write64(raw: *mut c_void, offset: u64, value: u64) -> i32 {
    errno((|| {
        let address = wc_address(raw, offset, 8, 1)?;
        unsafe {
            bindings::writel_relaxed(value as u32, address);
            bindings::writel_relaxed((value >> 32) as u32, address.cast::<u8>().add(4).cast());
        }
        nv_rs_pci_context_wc_flush();
        Ok(())
    })())
}

#[no_mangle]
extern "C" fn nv_rs_pci_context_wc_flush() {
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

#[no_mangle]
unsafe extern "C" fn nv_rs_pci_bar1_wc_write_words(
    raw: *mut c_void,
    offset: u64,
    words: *const u32,
    count: u32,
) -> i32 {
    if words.is_null() {
        return EINVAL;
    }
    errno(wc_write32(raw, offset, count, |i| unsafe {
        words.add(i).read()
    }))
}

#[no_mangle]
unsafe extern "C" fn nv_rs_pci_bar1_wc_fill32(
    raw: *mut c_void,
    offset: u64,
    value: u32,
    count: u32,
) -> i32 {
    errno(wc_write32(raw, offset, count, |_| value))
}

#[no_mangle]
unsafe extern "C" fn nv_rs_pci_bar0_fill32(
    raw: *mut c_void,
    offset: u64,
    value: u32,
    count: u32,
) -> i32 {
    errno((|| {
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
    })())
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
        #[no_mangle]
        unsafe extern "C" fn $vram(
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

        #[no_mangle]
        unsafe extern "C" fn $sysmem(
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

macro_rules! irq_lock {
    ($lock:ident, $unlock:ident, $field:ident) => {
        #[no_mangle]
        unsafe extern "C" fn $lock(raw: *mut c_void) -> c_ulong {
            let pci = unsafe { &*raw.cast::<Lease>() };
            unsafe { bindings::_raw_spin_lock_irqsave(pci.$field.get()) }
        }

        #[no_mangle]
        unsafe extern "C" fn $unlock(raw: *mut c_void, flags: c_ulong) {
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

#[cfg(not(nv_rs_pci_edu))]
mod rebar {
    use super::*;
    use kernel::module_param::KernelParam;

    static mut RESIZE: bool = true;

    #[used(compiler)]
    #[link_section = "__param"]
    static RESIZE_PARAM: KernelParam = KernelParam::new(bindings::kernel_param {
        name: c"enable_resizable_bar".as_ptr().cast(),
        mod_: &raw mut bindings::__this_module,
        ops: &raw const bindings::param_ops_bool,
        perm: 0o444,
        level: -1,
        flags: 0,
        __bindgen_anon_1: bindings::kernel_param__bindgen_ty_1 {
            arg: (&raw mut RESIZE).cast(),
        },
    });

    macro_rules! info {
        ($id:ident, $value:literal) => {
            #[used(compiler)]
            #[link_section = ".modinfo"]
            static $id: [u8; concat!($value, "\0").len()] =
                unsafe { *concat!($value, "\0").as_bytes().as_ptr().cast() };
        };
    }

    info!(TYPE, "parmtype=enable_resizable_bar:bool");
    info!(DESC, "parm=enable_resizable_bar:Automatically resize PCIe BAR1 to the largest supported ReBAR aperture (default: 1; skipped on primary boot display or framebuffer-claimed BAR1)");

    fn largest(sizes: u64) -> i32 {
        31i32.wrapping_sub((sizes as u32).leading_zeros() as i32)
    }

    fn resize(dev: *mut bindings::pci_dev, size: i32) -> i32 {
        unsafe {
            #[cfg(nv_rs_pci_resize_exclude)]
            {
                bindings::pci_resize_resource(dev, 1, size, 0)
            }
            #[cfg(not(nv_rs_pci_resize_exclude))]
            {
                bindings::pci_resize_resource(dev, 1, size)
            }
        }
    }

    fn unassigned(dev: *mut bindings::pci_dev, bar: usize) -> bool {
        resource_flags(dev, bar) & bindings::IORESOURCE_UNSET as c_ulong != 0
    }

    pub(super) fn resize_bar1(dev: *mut bindings::pci_dev) {
        if !unsafe { RESIZE } {
            return;
        }
        let len = resource_len(dev, 1);
        if len == 0 {
            return;
        }
        let mut sizes = unsafe { bindings::pci_rebar_get_possible_sizes(dev, 1) };
        if sizes == 0 {
            return;
        }
        let mut requested = largest(sizes);
        let old = unsafe { bindings::pci_rebar_bytes_to_size(len) };
        let bus = unsafe { (*dev).bus };
        let host = unsafe { bindings::pci_find_host_bridge(bus) };
        if old < 0
            || requested <= old
            || (!host.is_null()
                && unsafe { bindings::pci_host_bridge::preserve_config_raw(host) != 0 })
        {
            return;
        }
        let device = unsafe { &raw mut (*dev).dev };
        if is_primary(dev)
            || unsafe {
                !(*resource(dev, 1)).child.is_null() || !(*resource(dev, 3)).child.is_null()
            }
        {
            unsafe {
                bindings::_dev_info(
                    device,
                    c"nvdriver: skipping BAR1 ReBAR resize on active primary/framebuffer GPU\n"
                        .as_ptr()
                        .cast(),
                )
            };
            return;
        }

        let command_reg = bindings::PCI_COMMAND as i32;
        let mut command = 0;
        let release_bar3 = resource_len(dev, 3) != 0 && !unassigned(dev, 3);
        unsafe {
            bindings::pci_read_config_word(dev, command_reg, &mut command);
            bindings::pci_write_config_word(
                dev,
                command_reg,
                command & !(bindings::PCI_COMMAND_MEMORY as u16),
            );
            bindings::pci_release_resource(dev, 1);
            if release_bar3 {
                bindings::pci_release_resource(dev, 3);
            }
        }

        let resized = loop {
            let rc = resize(dev, requested);
            if rc == 0 {
                break requested != old;
            }
            if rc != -(bindings::ENOSPC as i32) || requested <= old {
                break false;
            }
            sizes &= !(1u64.wrapping_shl(requested as u32));
            if sizes == 0 {
                break false;
            }
            requested = largest(sizes);
            if requested <= old {
                break false;
            }
        };

        unsafe { bindings::pci_assign_unassigned_bus_resources(bus) };
        if unassigned(dev, 1) || (release_bar3 && unassigned(dev, 3)) {
            if resized {
                let rc = resize(dev, old);
                unsafe {
                    if rc != 0 {
                        bindings::_dev_warn(
                            device,
                            c"nvdriver: failed to restore original BAR1 size (%d)\n"
                                .as_ptr()
                                .cast(),
                            rc,
                        );
                    }
                    bindings::pci_assign_unassigned_bus_resources(bus);
                }
            }
            if unassigned(dev, 1) {
                unsafe {
                    bindings::_dev_warn(
                        device,
                        c"nvdriver: BAR1 remained unassigned after ReBAR resize attempt\n"
                            .as_ptr()
                            .cast(),
                    )
                };
            }
        }
        unsafe { bindings::pci_write_config_word(dev, command_reg, command) };
    }
}

#[cfg(not(nv_rs_pci_edu))]
pub(super) fn resize_bar1(pdev: *mut bindings::pci_dev) {
    rebar::resize_bar1(pdev);
}
