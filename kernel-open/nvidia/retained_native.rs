// SPDX-License-Identifier: MIT
//! Explicit recovery of DMA owners left behind by an unconfirmed GSP stop.
//! Reset is always explicit. Only physical disconnect also permits disposal.

use crate::nv_rs_core::gpu::{chip_arch::BootId, ga10x_gsp as fw, gsp_boot::GspFirmwareChipFamily};
use crate::{dma_native, gsp_native::Radix3Image, pci_adapter_native as pci};
use core::pin::Pin;
use core::{mem::MaybeUninit, ptr};
use kernel::{alloc::KBox, bindings as b};

pub(crate) enum Owner {
    Dma(*mut dma_native::Context),
    Image(*mut Radix3Image),
    Sleep(*mut crate::sleep_buffer_native::Backing),
}

// Let tools distinguish unified Rust retention from builds with a helper module.
#[used(compiler)]
#[link_section = ".modinfo"]
static RETENTION: [u8; b"nv_rs_dma_retention=integrated\0".len()] =
    *b"nv_rs_dma_retention=integrated\0";

// Compare identities only. Never dereference DMA providers after unbind.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct DmaConfig {
    ops: usize,
    domain: usize,
    ranges: usize,
}
impl DmaConfig {
    unsafe fn capture(dev: *mut b::device) -> Self {
        // SAFETY: the caller holds a device reference through the snapshot.
        unsafe {
            Self {
                #[cfg(CONFIG_DMA_OPS)]
                ops: ptr::read_volatile(&raw const (*dev).dma_ops) as usize,
                #[cfg(not(CONFIG_DMA_OPS))]
                ops: 0,
                #[cfg(CONFIG_IOMMU_API)]
                domain: b::iommu_get_domain_for_dev(dev) as usize,
                #[cfg(not(CONFIG_IOMMU_API))]
                domain: 0,
                ranges: ptr::read_volatile(&raw const (*dev).dma_range_map) as usize,
            }
        }
    }
}

// Embedded in the owner so teardown never has to allocate memory.
pub(crate) struct Link {
    next: *mut Link,
    device: *mut b::device,
    owner: MaybeUninit<Owner>,
    config: DmaConfig,
}
impl Link {
    pub(crate) fn new() -> Self {
        Self {
            next: ptr::null_mut(),
            device: ptr::null_mut(),
            owner: MaybeUninit::uninit(),
            config: DmaConfig::default(),
        }
    }
}

struct Registry {
    head: *mut Link,
    // Successful recovery does not make this device eligible for re-probe.
    recovered: [*mut b::device; 160],
}
// SAFETY: All list access and ownership transfers are serialized by SETS.
unsafe impl Send for Registry {}
kernel::sync::global_lock! {
    unsafe(uninit) static SETS: Mutex<Registry> = Registry {
        head: ptr::null_mut(), recovered: [ptr::null_mut(); 160],
    };
}

pub(crate) unsafe fn init() {
    unsafe { SETS.init() }
}

impl Registry {
    fn has(&self, dev: *mut b::device) -> bool {
        let mut p = self.head;
        while !p.is_null() {
            // SAFETY: Linked owners are live until detached under this mutex.
            unsafe {
                if (*p).device == dev {
                    return true;
                }
                p = (*p).next;
            }
        }
        false
    }

    fn matches(&self, dev: *mut b::device, config: DmaConfig) -> bool {
        let mut p = self.head;
        while !p.is_null() {
            // SAFETY: linked owners are live through this critical section.
            unsafe {
                if (*p).device == dev && (*p).config != config {
                    return false;
                }
                p = (*p).next;
            }
        }
        true
    }

    fn detach(&mut self, dev: *mut b::device) -> *mut Link {
        let mut out = ptr::null_mut();
        let mut slot = &raw mut self.head;
        // SAFETY: Exclusive access to the list, with no allocation or callbacks.
        unsafe {
            while !(*slot).is_null() {
                let p = *slot;
                if (*p).device == dev {
                    *slot = (*p).next;
                    (*p).next = out;
                    out = p;
                } else {
                    slot = &raw mut (*p).next;
                }
            }
        }
        out
    }
}

pub(crate) fn pending_count() -> u32 {
    let sets = SETS.lock();
    let mut p = sets.head;
    let mut count = 0u32;
    while !p.is_null() {
        count = count.saturating_add(1);
        // SAFETY: SETS excludes detach while counting outstanding claims.
        p = unsafe { (*p).next };
    }
    count
}

pub(crate) fn blocked(dev: *mut b::device) -> bool {
    let sets = SETS.lock();
    sets.has(dev) || sets.recovered.contains(&dev)
}

/// # Safety
/// The caller gives up exclusive ownership of the object containing link.
/// The device reference is valid until this call returns.
pub(crate) unsafe fn retain(link: *mut Link, dev: *mut b::device, owner: Owner) {
    unsafe {
        if !b::try_module_get(&raw mut b::__this_module) {
            // Module exit cannot leave a callback behind. Keep DMA backing alive.
            b::_dev_warn(
                dev,
                c"DMA retained during module exit until reboot\n"
                    .as_ptr()
                    .cast(),
            );
            return;
        }
        let mut sets = SETS.lock();
        (*link).device = b::get_device(dev);
        (*link).config = DmaConfig::capture(dev);
        (*link).owner.write(owner);
        (*link).next = sets.head;
        sets.head = link;
    }
}

pub(crate) fn retain_image(image: KBox<Radix3Image>) {
    let raw = KBox::into_raw(image);
    // SAFETY: The box owns a device reference independent of the PCI lease.
    unsafe {
        let lease = (*raw).take_pci_lease();
        retain(
            &raw mut (*raw).retained,
            (*raw).device.as_ptr(),
            Owner::Image(raw),
        );
        if let Some(lease) = lease {
            pci::nv_rs_pci_put(lease.as_ptr());
        }
    }
}

unsafe fn dispose(mut p: *mut Link) {
    // SAFETY: Only a detached list after verified FLR or disconnect can reach this point.
    unsafe {
        while !p.is_null() {
            let next = (*p).next;
            let dev = (*p).device;
            match (*p).owner.assume_init_read() {
                Owner::Dma(ctx) => dma_native::release_retained(ctx),
                Owner::Image(image) => drop(KBox::from_raw(image)),
                Owner::Sleep(buffer) => drop(KBox::from_raw(buffer)),
            }
            b::put_device(dev);
            b::module_put(&raw mut b::__this_module);
            p = next;
        }
    }
}

fn parse_bdf(input: &[u8]) -> Option<(i32, u32, u32)> {
    let s = input.strip_suffix(b"\n").unwrap_or(input);
    if s.len() != 12 || s[4] != b':' || s[7] != b':' || s[10] != b'.' {
        return None;
    }
    let hex = |bytes: &[u8]| {
        if !bytes.iter().all(u8::is_ascii_hexdigit) {
            return None;
        }
        u32::from_str_radix(core::str::from_utf8(bytes).ok()?, 16).ok()
    };
    let slot = hex(&s[8..10])?;
    let function = hex(&s[11..])?;
    if slot >= 32 || function >= 8 {
        return None;
    }
    Some((hex(&s[..4])? as i32, hex(&s[5..7])?, slot * 8 + function))
}

const IO: i32 = -(b::EIO as i32);
const BUSY: i32 = -(b::EBUSY as i32);
const UNSUPPORTED: i32 = -(b::EOPNOTSUPP as i32);
const ABSENT: i32 = -(b::ENOENT as i32);
const GONE: i32 = -(b::ENODEV as i32);
type Status = Result<(), i32>;
fn check(rc: i32) -> Status {
    if rc == 0 {
        Ok(())
    } else {
        Err(if rc < 0 { rc } else { IO })
    }
}

unsafe fn reset_mapped(pdev: *mut b::pci_dev, bar: *mut core::ffi::c_void, len: u64) -> Status {
    // SAFETY: BAR0 remains mapped under the device lock through restore.
    unsafe {
        let read = |offset: u32| b::readl(bar.wrapping_byte_add(offset as usize));
        let boot = (read(0), read(0xa00));
        if boot.0 == u32::MAX {
            return Err(GONE);
        }
        let family = GspFirmwareChipFamily::from_boot_id(&BootId::from_pmc_boot(boot.0, boot.1));
        let regs = fw::gsp_after_reset_regs(family).ok_or(UNSUPPORTED)?;
        if regs.iter().any(|&r| u64::from(r) + 4 > len) {
            return Err(UNSUPPORTED);
        }
        let before = regs.map(read);
        check(pci::nv_rs_pci_save_state_master_disabled(pdev))?;
        let scratch = bar.wrapping_byte_add(0x1478);
        let readable = |v: u32| v != u32::MAX && v >> 20 != 0xbad;
        let old = read(0x1478);
        let mark = readable(old) && old & 1 == 0;
        if mark {
            b::writel(old | 1, scratch);
        }
        let set = read(0x1478);
        let rc = b::pcie_reset_flr(pdev, false);
        b::pci_restore_state(pdev);
        let result = (|| {
            check(rc)?;
            pci::quiesce_function(pdev)?;
            if (read(0), read(0xa00)) != boot {
                return Err(IO);
            }
            for attempt in 0..=400 {
                let values = regs.map(read);
                match fw::gsp_after_reset(family, values) {
                    fw::GspAfterReset::Stopped => return Ok(()),
                    fw::GspAfterReset::NotStopped => return Err(IO),
                    fw::GspAfterReset::Booting if attempt < 400 => b::msleep(10),
                    _ => return Err(-(b::ETIMEDOUT as i32)),
                }
            }
            Err(IO)
        })();
        let after = read(0x1478);
        if mark && readable(after) && after & 1 != 0 {
            b::writel(after & !1, scratch);
            let _ = read(0x1478);
        }
        b::_dev_info(
            &raw mut (*pdev).dev,
            c"FLR WPR2 before=%x scratch set=%x after=%x verified=%u\n"
                .as_ptr()
                .cast(),
            before[3],
            set,
            after,
            result.is_ok() as u32,
        );
        result
    }
}

unsafe fn reset_unbound(p: *mut b::pci_dev) -> Status {
    // SAFETY: PCI device lock and runtime reference held for the entire operation.
    unsafe {
        if !(*p).driver.is_null() || !(*p).dev.driver.is_null() || (*p).is_virtfn() != 0 {
            return Err(BUSY);
        }
        #[cfg(CONFIG_PCI_IOV)]
        if b::pci_num_vf(p) != 0 {
            return Err(BUSY);
        }
        let bar = &(*p).resource[0];
        let len = bar.end.saturating_sub(bar.start).saturating_add(1);
        if len < 2 << 20 || b::pcie_reset_flr(p, true) != 0 {
            return Err(UNSUPPORTED);
        }
        if (*p).pm_cap != 0 {
            let mut state = 0u16;
            if b::pci_read_config_word(p, (*p).pm_cap as i32 + b::PCI_PM_CTRL as i32, &mut state)
                != 0
                || state == u16::MAX
            {
                return Err(IO);
            }
            if state & b::PCI_PM_CTRL_STATE_MASK as u16 != 0
                && state & b::PCI_PM_CTRL_NO_SOFT_RESET as u16 == 0
            {
                return Err(UNSUPPORTED);
            }
        }
        check(b::pci_set_power_state(p, 0))?;
        b::pci_clear_master(p);
        check(b::pci_enable_device_mem(p))?;
        let addr = b::pci_iomap(p, 0, 0);
        let result = if addr.is_null() {
            Err(-(b::ENOMEM as i32))
        } else {
            let result = reset_mapped(p, addr, len as u64);
            b::pci_iounmap(p, addr);
            result
        };
        b::pci_disable_device(p);
        result
    }
}

unsafe fn recover(p: *mut b::pci_dev) -> Status {
    unsafe {
        let dev = &raw mut (*p).dev;
        if !SETS.lock().has(dev) {
            return Err(ABSENT);
        }
        #[cfg(CONFIG_PM)]
        let resume = b::__pm_runtime_resume(dev, b::RPM_GET_PUT as i32);
        #[cfg(not(CONFIG_PM))]
        let resume = 0;
        let result = if resume < 0 {
            Err(resume)
        } else if b::pci_dev_trylock(p) == 0 {
            Err(BUSY)
        } else {
            let result = (|| {
                let mut sets = SETS.lock();
                if !sets.has(dev) {
                    return Err(ABSENT);
                }
                let i = sets
                    .recovered
                    .iter()
                    .position(|&d| d == dev)
                    .or_else(|| sets.recovered.iter().position(|d| d.is_null()))
                    .ok_or(-(b::ENOSPC as i32))?;
                if !sets.matches(dev, DmaConfig::capture(dev)) {
                    return Err(BUSY);
                }
                reset_unbound(p)?;
                if !sets.matches(dev, DmaConfig::capture(dev)) {
                    return Err(BUSY);
                }
                if sets.recovered[i].is_null() {
                    sets.recovered[i] = b::get_device(dev);
                }
                let list = sets.detach(dev);
                drop(sets);
                #[cfg(nv_rs_unified)]
                {
                    let id = (pci::device_domain(p) << 16)
                        | (u32::from((*(*p).bus).number) << 8)
                        | ((*p).devfn >> 3 & 31);
                    crate::modeset_exports::note_gpu_quiescence(id, 0, true);
                }
                dispose(list);
                Ok(())
            })();
            b::pci_dev_unlock(p);
            result
        };
        #[cfg(CONFIG_PM)]
        {
            use core::sync::atomic::{AtomicI32, Ordering};
            // Balance RPM_GET_PUT on success and failure without scheduling idle.
            AtomicI32::from_ptr(&raw mut (*dev).power.usage_count.counter)
                .fetch_sub(1, Ordering::SeqCst);
        }
        result
    }
}

unsafe extern "C" fn store(
    _: *mut b::device_driver,
    buf: *const kernel::ffi::c_char,
    len: usize,
) -> isize {
    // SAFETY: sysfs supplies len bytes and keeps the driver registered.
    unsafe {
        let Some((domain, bus, devfn)) = parse_bdf(core::slice::from_raw_parts(buf.cast(), len))
        else {
            return -(b::EINVAL as isize);
        };
        let p = b::pci_get_domain_bus_and_slot(domain, bus, devfn);
        if p.is_null() {
            return GONE as isize;
        }
        let result = recover(p);
        if let Err(error) = result {
            b::_dev_warn(
                &raw mut (*p).dev,
                c"release_retained failed (%d), kept DMA memory\n"
                    .as_ptr()
                    .cast(),
                error,
            );
        }
        b::pci_dev_put(p);
        result.map_or_else(|e| e as isize, |()| len as isize)
    }
}

static mut ATTR: b::driver_attribute = b::driver_attribute {
    attr: b::attribute {
        name: c"release_retained".as_ptr().cast(),
        mode: 0o200,
        ..unsafe { MaybeUninit::zeroed().assume_init() }
    },
    show: None,
    store: Some(store),
};

// A normal unbind does not prove the GSP has stopped. Only reap on a
// permanently disconnected PCI function and with matching DMA configuration.
unsafe fn reap_disconnected(p: *mut b::pci_dev) {
    // SAFETY: the PCI bus notifier lends us a live function until return.
    unsafe {
        let dev = &raw mut (*p).dev;
        let mut sets = SETS.lock();
        if !sets.has(dev) || !pci::disconnected(p) || !sets.matches(dev, DmaConfig::capture(dev)) {
            return;
        }
        let list = sets.detach(dev);
        drop(sets);
        dispose(list);
    }
}

unsafe extern "C" fn bus_event(
    _: *mut b::notifier_block,
    event: kernel::ffi::c_ulong,
    data: *mut core::ffi::c_void,
) -> i32 {
    if event == b::bus_notifier_event_BUS_NOTIFY_UNBOUND_DRIVER as kernel::ffi::c_ulong
        || event == b::bus_notifier_event_BUS_NOTIFY_DEL_DEVICE as kernel::ffi::c_ulong
    {
        // SAFETY: only on pci_bus_type, where data is the embedded device.
        unsafe {
            reap_disconnected(data.byte_sub(core::mem::offset_of!(b::pci_dev, dev)).cast());
        }
    }
    0
}
static mut BUS: b::notifier_block = b::notifier_block {
    notifier_call: Some(bus_event),
    next: ptr::null_mut(),
    priority: 0,
};

pub(crate) unsafe fn register(driver: *mut b::device_driver) -> i32 {
    unsafe {
        let rc = b::bus_register_notifier(&raw const b::pci_bus_type, &raw mut BUS);
        if rc != 0 {
            return rc;
        }
        let rc = b::driver_create_file(driver, &raw const ATTR);
        if rc != 0 {
            b::bus_unregister_notifier(&raw const b::pci_bus_type, &raw mut BUS);
        }
        rc
    }
}
pub(crate) unsafe fn unregister(driver: *mut b::device_driver) {
    unsafe {
        b::driver_remove_file(driver, &raw const ATTR);
        b::bus_unregister_notifier(&raw const b::pci_bus_type, &raw mut BUS);
        for dev in &mut SETS.lock().recovered {
            if !dev.is_null() {
                b::put_device(*dev);
                *dev = ptr::null_mut();
            }
        }
    }
}
