// SPDX-License-Identifier: MIT

//! Linux services and platform facts used by the GSP-RM client.

use core::{
    ffi::c_void,
    ptr,
    sync::atomic::{AtomicBool, Ordering},
};
use kernel::{bindings, ffi::c_char, module_param::KernelParam, task::Task};

#[cfg(nv_rs_gsp_edu)]
mod edu_gsp_services;

unsafe extern "C" {








    fn nv_rs_pci_bar0_fill32(pci: *mut c_void, offset: u64, value: u32, count: u32) -> i32;
    fn nv_rs_pci_bar0_write_vram_ptes(
        pci: *mut c_void,
        offset: u64,
        start: u64,
        step: u64,
        flags: u64,
        count: u32,
    ) -> i32;
    fn nv_rs_pci_bar0_write_sysmem_ptes(
        pci: *mut c_void,
        offset: u64,
        dmas: *const u64,
        flags: u64,
        count: u32,
    ) -> i32;
}

static mut GSP: bool = true;
static GSP_RM_580: &[u8] = b"580\0";
static mut GSP_RM: *const c_char = GSP_RM_580.as_ptr().cast();
#[cfg(nv_rs_unified)]
static mut GA10X_NVLINK: *const c_char = c"off".as_ptr().cast();
static mut EVENTS: bool = true;
static mut PASSTHRU: i32 = -1;
static mut V100_RESERVE_MB: u32 = 0;
static mut PRIMARY: i32 = -1;
static TRACE: AtomicBool = AtomicBool::new(false);

unsafe extern "C" fn set_trace(value: *const c_char, param: *const bindings::kernel_param) -> i32 {
    let mut value_out = false;
    let mut local = unsafe { param.read() };
    local.__bindgen_anon_1.arg = (&raw mut value_out).cast();
    let status = unsafe { bindings::param_set_bool(value, &local) };
    if status == 0 {
        TRACE.store(value_out, Ordering::Relaxed);
    }
    status
}

unsafe extern "C" fn get_trace(buffer: *mut c_char, param: *const bindings::kernel_param) -> i32 {
    let mut value = TRACE.load(Ordering::Relaxed);
    let mut local = unsafe { param.read() };
    local.__bindgen_anon_1.arg = (&raw mut value).cast();
    unsafe { bindings::param_get_bool(buffer, &local) }
}

static TRACE_OPS: bindings::kernel_param_ops = bindings::kernel_param_ops {
    flags: bindings::KERNEL_PARAM_OPS_FL_NOARG,
    set: Some(set_trace),
    get: Some(get_trace),
    free: None,
};

macro_rules! metadata {
    ($id:ident, $entry:literal) => {
        #[used(compiler)]
        #[link_section = ".modinfo"]
        static $id: [u8; concat!($entry, "\0").len()] = {
            let bytes = concat!($entry, "\0").as_bytes();
            unsafe { *bytes.as_ptr().cast() }
        };
    };
}

macro_rules! param {
    ($id:ident, $name:literal, $ops:expr, $arg:expr, $mode:expr) => {
        #[used(compiler)]
        #[link_section = "__param"]
        static $id: KernelParam = KernelParam::new(bindings::kernel_param {
            name: concat!($name, "\0").as_ptr().cast(),
            mod_: &raw mut bindings::__this_module,
            ops: $ops,
            perm: $mode,
            level: -1,
            flags: 0,
            __bindgen_anon_1: bindings::kernel_param__bindgen_ty_1 { arg: $arg },
        });
    };
}
param!(
    PARAM_GSP,
    "ga10x_gsp",
    &raw const bindings::param_ops_bool,
    (&raw mut GSP).cast(),
    0o444
);
param!(
    PARAM_EVENTS,
    "ga10x_events",
    &raw const bindings::param_ops_bool,
    (&raw mut EVENTS).cast(),
    0o444
);
param!(
    PARAM_TRACE,
    "gsp_route_trace",
    &raw const TRACE_OPS,
    ptr::null_mut(),
    0o644
);
#[cfg(nv_rs_unified)]
param!(PARAM_NVLINK, "ga10x_nvlink", &raw const bindings::param_ops_charp, (&raw mut GA10X_NVLINK).cast(), 0o444);
#[cfg(nv_rs_unified)]
metadata!(TYPE_NVLINK, "parmtype=ga10x_nvlink:charp");
#[cfg(nv_rs_unified)]
metadata!(DESC_NVLINK, "parm=ga10x_nvlink:GSP-RM NVLink mode: off (default), probe (read-only queries), status (GA102-GA107 CAPS and STATUS)");

/// Read the immutable NVLink boot option, preserving unknown values for the caller's diagnostic.
#[cfg(nv_rs_unified)]
pub(crate) fn nvlink_mode() -> Option<nv_rs_core::gpu::nvlink_gsp::Mode> {
    use nv_rs_core::gpu::nvlink_gsp::Mode;
    // SAFETY: the parameter is read-only after module initialization.
    let value = unsafe { GA10X_NVLINK };
    if value.is_null() {
        return Some(Mode::Off);
    }
    // SAFETY: param_ops_charp retains the NUL-terminated value through module exit.
    Mode::parse(unsafe { core::ffi::CStr::from_ptr(value.cast()) }.to_bytes())
}

param!(PARAM_GSP_RM, "ga10x_gsp_rm", &raw const bindings::param_ops_charp, (&raw mut GSP_RM).cast(), 0o444);
metadata!(TYPE_GSP_RM, "parmtype=ga10x_gsp_rm:charp");
metadata!(DESC_GSP_RM, "parm=ga10x_gsp_rm:GSP-RM profile release or auto (default: 580)");
param!(PARAM_V100_RESERVE, "v100_internal_vram_mb", &raw const bindings::param_ops_uint, (&raw mut V100_RESERVE_MB).cast(), 0o444);
param!(PARAM_PASSTHRU, "gsp_passthru", &raw const bindings::param_ops_int, (&raw mut PASSTHRU).cast(), 0o444);
param!(PARAM_PRIMARY, "gsp_primary", &raw const bindings::param_ops_int, (&raw mut PRIMARY).cast(), 0o444);
metadata!(TYPE_V100_RESERVE, "parmtype=v100_internal_vram_mb:uint");
metadata!(DESC_V100_RESERVE, "parm=v100_internal_vram_mb:GV100 internal VRAM in MiB, 0 selects 212 MiB + FB/512");
metadata!(TYPE_PASSTHRU, "parmtype=gsp_passthru:int");
metadata!(TYPE_PRIMARY, "parmtype=gsp_primary:int");
metadata!(DESC_PASSTHRU, "parm=gsp_passthru:GspSystemInfo.bIsPassthru, -1 auto or 0/1 override");
metadata!(DESC_PRIMARY, "parm=gsp_primary:GspSystemInfo.bIsPrimary, -1 auto or 0/1 override");
metadata!(TYPE_GSP, "parmtype=ga10x_gsp:bool");
metadata!(TYPE_EVENTS, "parmtype=ga10x_events:bool");
metadata!(TYPE_TRACE, "parmtype=gsp_route_trace:bool");
metadata!(DESC_GSP, "parm=ga10x_gsp:GA10x: boot GSP-RM and run the kernel-side RM in ga10x*.rs; 0 = gsp_bringup's own path (default: 1)");
metadata!(DESC_EVENTS, "parm=ga10x_events:GA10x and GV100: RM events from the engines' non-stall interrupts (default: 1)");
metadata!(DESC_TRACE, "parm=gsp_route_trace:Log GA10x GSP-RM routing: controls, mirrored allocs and frees, and UVM R620 fault cancellations (default: 0)");

/// Return the read-only GSP load option.
#[no_mangle]
pub extern "C" fn nv_rs_ga10x_gsp_enabled() -> bool {
    gsp_enabled()
}

pub(crate) fn gsp_enabled() -> bool {
    unsafe { GSP }
}

/// Return the read-only RM non-stall events option.
#[no_mangle]
pub extern "C" fn nv_rs_ga10x_events_enabled() -> bool {
    unsafe { EVENTS }
}

/// Return the current writable route logging option.
#[no_mangle]
pub extern "C" fn nv_rs_ga10x_route_trace() -> bool {
    TRACE.load(Ordering::Relaxed)
}

unsafe fn device(pci: *mut c_void) -> *mut bindings::device {
    if pci.is_null() {
        ptr::null_mut()
    } else {
        unsafe { nv_rs_pci_device(pci) }.cast()
    }
}

unsafe fn pdev(pci: *mut c_void) -> *mut bindings::pci_dev {
    if pci.is_null() {
        ptr::null_mut()
    } else {
        unsafe { nv_rs_pci_pdev(pci) }.cast()
    }
}

/// Log a GSP event with up to four hexadecimal values.
/// # Safety
/// The message must be a C string. Non-null PCI is a live lease.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_ga10x_note(
    pci: *mut c_void,
    what: *const c_char,
    a: u64,
    b: u64,
    c: u64,
    d: u64,
) {
    let dev = unsafe { device(pci) };
    unsafe {
        if dev.is_null() {
            bindings::_printk(
                c"\x016nvidia_rs: ga10x: %s %llx %llx %llx %llx\n"
                    .as_ptr()
                    .cast(),
                what,
                a,
                b,
                c,
                d,
            );
        } else {
            bindings::_dev_info(
                dev,
                c"ga10x: %s %llx %llx %llx %llx\n".as_ptr().cast(),
                what,
                a,
                b,
                c,
                d,
            );
        }
    }
}

/// Log a GSP error with up to four hexadecimal values.
/// # Safety
/// The message must be a C string. Non-null PCI is a live lease.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_ga10x_error(
    pci: *mut c_void,
    what: *const c_char,
    a: u64,
    b: u64,
    c: u64,
    d: u64,
) {
    let dev = unsafe { device(pci) };
    unsafe {
        if dev.is_null() {
            bindings::_printk(
                c"\x013nvidia_rs: ga10x: %s %llx %llx %llx %llx\n"
                    .as_ptr()
                    .cast(),
                what,
                a,
                b,
                c,
                d,
            );
        } else {
            bindings::_dev_err(
                dev,
                c"ga10x: %s %llx %llx %llx %llx\n".as_ptr().cast(),
                what,
                a,
                b,
                c,
                d,
            );
        }
    }
}

/// Log a bounded GPU error string.
/// # Safety
/// Non-null what is a C string, non-null text is readable for min(len, 256)
/// bytes, and non-null PCI is a live lease.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_ga10x_text(
    pci: *mut c_void,
    what: *const c_char,
    a: u32,
    b: u32,
    c: u32,
    text: *const u8,
    len: u32,
) {
    let dev = unsafe { device(pci) };
    if dev.is_null() {
        return;
    }
    let empty = c"".as_ptr().cast();
    let what = if what.is_null() { empty } else { what };
    let (text, len) = if text.is_null() {
        (empty, 0)
    } else {
        (text.cast(), len.min(256) as i32)
    };
    unsafe {
        bindings::_dev_err(
            dev,
            c"ga10x: %s %u %u %u: %.*s\n".as_ptr().cast(),
            what,
            a,
            b,
            c,
            len,
            text,
        )
    };
}

/// Wait in process context using the previous short, medium, and long delay paths.
#[no_mangle]
pub extern "C" fn nv_rs_os_sleep_us(us: u32) {
    delay_us(us)
}

pub(crate) fn delay_us(us: u32) {
    unsafe {
        if us < 10 {
            bindings::udelay(us as _);
        } else if us <= 20_000 {
            bindings::usleep_range_state(
                us as _,
                us.wrapping_add(us / 4) as _,
                bindings::TASK_UNINTERRUPTIBLE,
            );
        } else {
            bindings::msleep(us.wrapping_add(999) / 1000);
        }
    }
}

/// Linux PCI facts used by the GSP system-info image.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct PciInfo {
    pub(crate) bar: [u64; 6],
    pub(crate) bar_len: [u64; 6],
    pub(crate) io_bars: u32,
    pub(crate) vendor: u16,
    pub(crate) device: u16,
    pub(crate) subsystem_vendor: u16,
    pub(crate) subsystem_device: u16,
    pub(crate) revision: u8,
    pub(crate) flr_supported: u8,
    pub(crate) bar0_64b: u8,
    pub(crate) behind_bridge: u8,
    pub(crate) dev_id: u32,
    pub(crate) max_user_va: u64,
    pub(crate) page_size: u64,
    pub(crate) domain: u32,
    pub(crate) link_cap: u32,
    pub(crate) hypervisor_type: u32,
    pub(crate) is_passthru: u8,
    pub(crate) oor_arch: u8,
    pub(crate) upstream_l0s_unsupported: u8,
    pub(crate) upstream_l1_unsupported: u8,
    pub(crate) upstream_address_valid: u8,
    pub(crate) fhb_revision_id: u8,
    pub(crate) fhb_device_id: u16,
    pub(crate) fhb_vendor_id: u16,
    pub(crate) fhb_subdevice_id: u16,
    pub(crate) fhb_subvendor_id: u16,
    pub(crate) primary_vga: u8,
    pub(crate) upstream_l1_supported: u8,
    pub(crate) upstream_ltr_supported: u8,
    pub(crate) pad2: [u8; 3],
    pub(crate) console_fb_size: u64,
    pub(crate) pf0_device_control2: u32,
    pub(crate) chipset_l1ss_enable: u32,
    pub(crate) pcie_atomics_cpl_dev_cap_mask: u32,
    pub(crate) pad3: u32,
    pub(crate) pcie_atomics_op_mask: u64,
}

#[cfg(CONFIG_X86)]
fn boot_has(feature: u32) -> bool {
    // Read the feature bits that Linux has accepted and enabled at boot.
    let cpu = &raw const bindings::boot_cpu_data;
    let bits = unsafe { (&raw const (*cpu).__bindgen_anon_3.x86_capability).cast::<u32>() };
    unsafe { bits.add((feature / 32) as usize).read() & (1 << (feature % 32)) != 0 }
}

#[derive(Default)]
struct PciePath {
    link: Option<u32>,
    root: bool,
    switched: bool,
    ltr_blocked: bool,
}

impl PciePath {
    fn port(&mut self, root: bool, link: Option<u32>, caps: u32, control: u16) {
        self.switched |= self.link.is_some() && root;
        self.root |= root;
        self.link.get_or_insert(link.filter(|v| *v != u32::MAX).unwrap_or(0));
        self.ltr_blocked |= caps == u32::MAX || caps & 0x800 == 0
            || control == u16::MAX || control & 0x400 == 0;
    }

    fn publish(&self, out: &mut PciInfo) {
        // ASPM comes from the nearest port. Disable flags require a known,
        // distinct root port. LTR must be enabled at every hop.
        let link = self.link.unwrap_or(0);
        out.upstream_address_valid = u8::from(self.link.is_some());
        out.behind_bridge = u8::from(self.switched);
        out.upstream_l1_supported = u8::from(link & 0x800 != 0);
        out.upstream_l0s_unsupported = u8::from(self.switched && link & 0x400 == 0);
        out.upstream_l1_unsupported = u8::from(self.switched && link & 0x800 == 0);
        out.upstream_ltr_supported = u8::from(self.root && !self.ltr_blocked);
    }
}

#[cfg(nv_rs_unified)]
pub(crate) fn bridge_subsystem(domain: u32, vendor: u16, device: u16) -> Option<(u16, u16)> {
    let mut found = None;
    let mut current = ptr::null_mut();
    // pci_get_device consumes the last reference, including on exhaustion.
    unsafe {
        loop {
            current = bindings::pci_get_device(vendor.into(), device.into(), current);
            let Some(dev) = current.as_ref() else { break };
            if dev.class >> 16 != 6 || crate::pci_adapter_native::device_domain(current) != domain {
                continue;
            }
            let id = (u32::from((*dev.bus).number) << 8) | dev.devfn;
            if found.is_none_or(|(first, _)| id < first) {
                found = Some((id, (dev.subsystem_vendor, dev.subsystem_device)));
            }
        }
    }
    found.map(|(_, subsystem)| subsystem)
}

/// Read the PCI facts used during GSP initialization.
/// # Safety
/// The caller must hold the PCI lease live.
pub(crate) unsafe fn read_pci_info(pci: *mut c_void, out: &mut PciInfo) -> Result<(), i32> {
    let dev = unsafe { pdev(pci) };
    if dev.is_null() {
        return Err(-(bindings::ENODEV as i32));
    }
    unsafe {
        let mut cmd = 0;
        let mut cap = 0;
        bindings::pci_read_config_word(dev, bindings::PCI_COMMAND as _, &mut cmd);
        #[cfg(nv_rs_unified)]
        use crate::pci_adapter_native::GpuBar;
        for i in 0..6usize {
            #[cfg(not(nv_rs_unified))]
            let index = i;
            #[cfg(nv_rs_unified)]
            let index = match i {
                1 => GpuBar::Video.resource_index(dev),
                3 => GpuBar::Instance.resource_index(dev),
                _ => i,
            };
            let res = (&raw const (*dev).resource)
                .cast::<bindings::resource>()
                .add(index);
            let start = (*res).start;
            let end = (*res).end;
            out.bar[i] = start;
            if end != 0 {
                out.bar_len[i] = end.wrapping_sub(start).wrapping_add(1);
            }
            if (*res).flags & bindings::IORESOURCE_IO as usize != 0
                && cmd & bindings::PCI_COMMAND_IO as u16 != 0
            {
                out.io_bars |= 1u32.wrapping_shl(i as u32);
            }
        }
        out.vendor = (*dev).vendor;
        out.device = (*dev).device;
        out.subsystem_vendor = (*dev).subsystem_vendor;
        out.subsystem_device = (*dev).subsystem_device;
        out.revision = (*dev).revision;
        #[cfg(nv_rs_unified)]
        { out.primary_vga = u8::from(crate::pci_adapter_native::rom_shadowed(dev)); }
        // PCIe Device Control 2 and atomic completion widths (Device Capabilities 2).
        let mut caps = 0;
        bindings::pcie_capability_read_dword(dev, 0x28, &mut out.pf0_device_control2);
        if bindings::pcie_capability_read_dword(dev, 0x24, &mut caps) == 0 {
            out.pcie_atomics_cpl_dev_cap_mask = ((caps >> 7) & 1) * 0x15
                | ((caps >> 8) & 1) * 0x2a | ((caps >> 9) & 1) * 0x40;
        }
        let mut path = PciePath::default();
        let mut route = out.pf0_device_control2 & 0x40 != 0;
        let mut bus = (*dev).bus;
        while !bus.is_null() && !(*bus).parent.is_null() {
            let up = (*bus).self_;
            if up.is_null() { break; }
            if (*up).pcie_cap == 0 {
                path.port(false, None, 0, 0);
                break;
            }
            let kind = (u32::from((*up).pcie_flags_reg) & bindings::PCI_EXP_FLAGS_TYPE) >> 4;
            let has_caps = bindings::pcie_capability_read_dword(up, 0x24, &mut caps) == 0;
            let mut link = 0;
            let nearest = (path.link.is_none()
                && bindings::pcie_capability_read_dword(up, bindings::PCI_EXP_LNKCAP as _, &mut link) == 0)
                .then_some(link);
            let mut ctl = 0;
            let has_control = bindings::pcie_capability_read_word(up, 0x28, &mut ctl) == 0;
            path.port(kind == bindings::PCI_EXP_TYPE_ROOT_PORT, nearest,
                      if has_caps { caps } else { 0 }, if has_control { ctl } else { 0 });
            if kind == bindings::PCI_EXP_TYPE_ROOT_PORT {
                if route && has_caps { out.pcie_atomics_op_mask = u64::from((caps >> 7) & 7); }
                let l1ss = bindings::pci_find_ext_capability(up, 0x1e);
                if l1ss != 0 {
                    bindings::pci_read_config_dword(up, i32::from(l1ss) + 8, &mut out.chipset_l1ss_enable);
                }
                break;
            }
            route &= has_caps && caps & 0x40 != 0 && has_control && ctl & 0x80 == 0;
            bus = (*up).bus;
        }
        #[cfg(nv_rs_unified)]
        { out.console_fb_size = crate::pci_adapter_native::firmware_console_size(dev); }
        if bindings::pcie_capability_read_dword(dev, bindings::PCI_EXP_DEVCAP as _, &mut cap) == 0 {
            out.flr_supported = u8::from(cap & bindings::PCI_EXP_DEVCAP_FLR != 0);
        }
        out.bar0_64b =
            u8::from((*dev).resource[0].flags & bindings::IORESOURCE_MEM_64 as usize != 0);
        let bus = (*dev).bus;
        path.publish(out);
        out.dev_id = (u32::from((*bus).number) << 8 | (*dev).devfn) & 0xffff;
        out.max_user_va = nv_rs_pci_gsp_task_size();
        out.page_size = bindings::PAGE_SIZE as u64;
        #[cfg(nv_rs_unified)]
        { out.domain = crate::pci_adapter_native::device_domain(dev); }
        #[cfg(not(nv_rs_unified))]
        { out.domain = nv_rs_pci_gsp_domain(pci); }
        let host = bindings::pci_get_domain_bus_and_slot(out.domain as i32, 0, 0);
        if !host.is_null() {
            out.fhb_vendor_id = (*host).vendor;
            out.fhb_device_id = (*host).device;
            out.fhb_subvendor_id = (*host).subsystem_vendor;
            out.fhb_subdevice_id = (*host).subsystem_device;
            out.fhb_revision_id = (*host).revision;
            bindings::pci_dev_put(host);
        }
        bindings::pcie_capability_read_dword(dev, bindings::PCI_EXP_LNKCAP as _, &mut out.link_cap);
        #[cfg(CONFIG_X86)]
        {
            out.is_passthru = u8::from(boot_has(bindings::X86_FEATURE_HYPERVISOR));
        }
        let override_ = ptr::read_volatile(&raw const PASSTHRU);
        if override_ >= 0 { out.is_passthru = u8::from(override_ != 0); }
    }
    Ok(())
}

#[cfg(all(CONFIG_ACPI, CONFIG_X86))]
#[path = "gsp_acpi.rs"]
mod acpi;

/// Fill the ACPI and primary-device fields of the GSP system-info image.
/// # Safety
/// A non-null PCI must be live and sysinfo writable for len bytes in process context.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_ga10x_fill_acpi_sysinfo(
    pci: *mut c_void,
    sysinfo: *mut u8,
    len: u32,
) {
    let dev = unsafe { device(pci) };
    if dev.is_null() || sysinfo.is_null() || len < 0x3a8 {
        return;
    }
    let override_ = unsafe { ptr::read_volatile(&raw const PRIMARY) };
    let primary = u8::from(if override_ >= 0 { override_ != 0 } else { unsafe { nv_rs_pci_gsp_is_primary(pci) } });
    unsafe { sysinfo.add(0x380).write(primary) };
    #[cfg(all(CONFIG_ACPI, CONFIG_X86))]
    unsafe {
        acpi::fill(dev, sysinfo, primary)
    };
}

fn pci_errno(code: i32) -> i32 {
    if code <= bindings::PCIBIOS_SUCCESSFUL as i32 {
        return code;
    }
    -(match code as u32 {
        bindings::PCIBIOS_FUNC_NOT_SUPPORTED => bindings::ENOENT,
        bindings::PCIBIOS_BAD_VENDOR_ID => bindings::ENOTTY,
        bindings::PCIBIOS_DEVICE_NOT_FOUND => bindings::ENODEV,
        bindings::PCIBIOS_BAD_REGISTER_NUMBER => bindings::EFAULT,
        bindings::PCIBIOS_SET_FAILED => bindings::EIO,
        bindings::PCIBIOS_BUFFER_TOO_SMALL => bindings::ENOSPC,
        _ => bindings::ERANGE,
    } as i32)
}

/// Read a PCI configuration dword.
/// # Safety
/// Non-null PCI must be live, and value writable.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_ga10x_cfg_read32(
    pci: *mut c_void,
    offset: u32,
    value: *mut u32,
) -> i32 {
    let dev = unsafe { pdev(pci) };
    if dev.is_null() || value.is_null() || unsafe { nv_rs_pci_is_removed(pci) } {
        return -(bindings::ENODEV as i32);
    }
    pci_errno(unsafe { bindings::pci_read_config_dword(dev, offset as i32, value) })
}

/// Write a PCI configuration dword.
/// # Safety
/// Non-null PCI must be a live owned PCI lease.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_ga10x_cfg_write32(pci: *mut c_void, offset: u32, value: u32) -> i32 {
    let dev = unsafe { pdev(pci) };
    if dev.is_null() || unsafe { nv_rs_pci_is_removed(pci) } {
        return -(bindings::ENODEV as i32);
    }
    pci_errno(unsafe { bindings::pci_write_config_dword(dev, offset as i32, value) })
}

/// Fill a range in the BAR0 VRAM window.
/// # Safety
/// PCI is a live lease and offset and count refer to a valid MMIO range.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_ga10x_bar0_fill32(
    pci: *mut c_void,
    offset: u64,
    value: u32,
    count: u32,
) -> i32 {
    unsafe { nv_rs_pci_bar0_fill32(pci, offset, value, count) }
}

/// Fill consecutive VRAM PTEs through the BAR0 window.
/// # Safety
/// PCI is a live lease and the caller owns the BAR0 window and described ranges.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_ga10x_bar0_write_vram_ptes(
    pci: *mut c_void,
    offset: u64,
    start: u64,
    step: u64,
    flags: u64,
    count: u32,
) -> i32 {
    unsafe { nv_rs_pci_bar0_write_vram_ptes(pci, offset, start, step, flags, count) }
}

/// Write system-memory PTEs through the BAR0 window.
/// # Safety
/// PCI, the BAR0 window, and count DMA addresses must remain owned and live.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_ga10x_bar0_write_sysmem_ptes(
    pci: *mut c_void,
    offset: u64,
    dmas: *const u64,
    flags: u64,
    count: u32,
) -> i32 {
    unsafe { nv_rs_pci_bar0_write_sysmem_ptes(pci, offset, dmas, flags, count) }
}

/// Check the current Linux task's administrative capability.
#[no_mangle]
pub extern "C" fn nv_rs_os_capable_admin() -> bool {
    capable_admin()
}

pub(crate) fn capable_admin() -> bool {
    unsafe { bindings::capable(bindings::CAP_SYS_ADMIN as _) }
}

/// Return the current task group's global PID.
#[no_mangle]
pub extern "C" fn nv_rs_os_tgid() -> u32 {
    unsafe { (*Task::current_raw()).tgid as u32 }
}

#[cfg(CONFIG_X86)]
fn ordered_tsc() -> u64 {
    use core::arch::asm;
    let (lo, hi): (u32, u32);
    // Same alternatives as Linux rdtsc_ordered: prefer RDTSCP, then a
    // supported LFENCE/RDTSC pair, then RDTSC on older processors.
    unsafe {
        if boot_has(bindings::X86_FEATURE_RDTSCP) {
            asm!("rdtscp", out("eax") lo, out("edx") hi, out("ecx") _, options(nostack));
        } else if boot_has(bindings::X86_FEATURE_LFENCE_RDTSC) {
            asm!("lfence", "rdtsc", out("eax") lo, out("edx") hi, options(nostack));
        } else {
            asm!("rdtsc", out("eax") lo, out("edx") hi, options(nostack));
        }
    }
    (u64::from(hi) << 32) | u64::from(lo)
}

/// Return wall-clock microseconds, ordered TSC cycles, or raw monotonic nanoseconds.
#[no_mangle]
pub extern "C" fn nv_rs_os_cpu_clock(which: u32) -> u64 {
    u8::try_from(which).ok().and_then(cpu_clock).unwrap_or(0)
}

pub(crate) fn cpu_clock(which: u8) -> Option<u64> {
    let value = match which {
        1 => {
            (unsafe { bindings::ktime_get_with_offset(bindings::tk_offsets_TK_OFFS_REAL) } as u64)
                / 1000
        }
        #[cfg(CONFIG_X86)]
        2 => ordered_tsc(),
        3 => unsafe { bindings::ktime_get_raw() as u64 },
        _ => return None,
    };
    (value != 0).then_some(value)
}

// Direct same-crate calls to native Rust modules.
#[cfg(nv_rs_unified)]
use crate::pci_adapter_native::nv_rs_pci_device;
#[cfg(nv_rs_unified)]
use crate::pci_adapter_native::nv_rs_pci_is_removed;

// Direct same-crate calls to native Rust modules.
#[cfg(nv_rs_unified)]
use crate::pci_adapter_native::nv_rs_pci_gsp_is_primary;
#[cfg(nv_rs_unified)]
use crate::pci_adapter_native::nv_rs_pci_gsp_task_size;
#[cfg(nv_rs_unified)]
use crate::pci_adapter_native::nv_rs_pci_pdev;


pub(crate) fn nv_rs_ga10x_gsp_rm() -> &'static core::ffi::CStr {
    // SAFETY: charp is read-only after module init and owned by this module.
    unsafe {
        if GSP && !GSP_RM.is_null() {
            core::ffi::CStr::from_ptr(GSP_RM.cast())
        } else {
            c"580"
        }
    }
}

/// Probe through the firmware loader, including its configured compressed-file paths.
pub(crate) fn nv_rs_firmware_installed(name: &core::ffi::CStr) -> bool {
    if name.to_bytes().is_empty() { return false; }
    let mut firmware: *const bindings::firmware = ptr::null();
    let found = unsafe {
        bindings::request_firmware_direct(&mut firmware, name.as_ptr().cast(), ptr::null_mut()) == 0
    };
    if !firmware.is_null() {
        unsafe { bindings::release_firmware(firmware) };
    }
    found
}

fn read_link_registers(dev: *mut bindings::pci_dev) -> (u32, u32) {
    let (mut cap, mut control, mut status) = (0, 0, 0);
    unsafe {
        bindings::pcie_capability_read_dword(dev, bindings::PCI_EXP_LNKCAP as i32, &mut cap);
        let ok = bindings::pcie_capability_read_word(dev, bindings::PCI_EXP_LNKCTL as i32, &mut control) == 0
            && bindings::pcie_capability_read_word(dev, bindings::PCI_EXP_LNKSTA as i32, &mut status) == 0;
        (cap, if ok { u32::from(control) | (u32::from(status) << 16) } else { 0 })
    }
}

/// Read only the current interrupt number while the caller holds the PCI lease.
#[cfg(nv_rs_unified)]
pub(crate) unsafe fn current_irq(pci: *mut c_void) -> Option<u32> {
    // SAFETY: the engine retains the lease through this call. PCI recovery can replace the IRQ.
    unsafe {
        let dev = pdev(pci);
        if dev.is_null() || nv_rs_pci_is_removed(pci) {
            return None;
        }
        Some(core::ptr::read_volatile(core::ptr::addr_of!((*dev).irq)))
    }
}

/// The caller holds the GPU PCI lease live.
#[cfg(nv_rs_unified)]
pub(crate) unsafe fn read_link_caps(pci: *mut c_void) -> nv_rs_core::gpu::cpu_rm_info::LinkCaps {
    use nv_rs_core::gpu::cpu_rm_info::LinkCaps;

    let mut caps = LinkCaps::default();
    unsafe {
        let dev = pdev(pci);
        if dev.is_null() || nv_rs_pci_is_removed(pci) {
            return caps;
        }
        caps.irq = (*dev).irq;
        (caps.gpu, caps.gpu_ctrl_status) = read_link_registers(dev);
        let mut bus = (*dev).bus;
        while !bus.is_null() && !(*bus).parent.is_null() {
            let up = (*bus).self_;
            if up.is_null() {
                break;
            }
            let kind = (u32::from((*up).pcie_flags_reg) & bindings::PCI_EXP_FLAGS_TYPE) >> 4;
            if (*up).pcie_cap != 0 && kind == bindings::PCI_EXP_TYPE_ROOT_PORT {
                (caps.root, caps.root_ctrl_status) = read_link_registers(up);
                break;
            }
            bus = (*up).bus;
        }
    }
    caps
}

#[cfg(nv_rs_unified)]
mod radix3 {
    use core::{ffi::c_void, ptr::NonNull};
    use kernel::{alloc::{flags::GFP_KERNEL, KBox}, bindings as b};

    use crate::{
        kernel_vec::AutoKernelVec,
        pci_adapter_native::{nv_rs_pci_device, nv_rs_pci_get, nv_rs_pci_is_removed, nv_rs_pci_put},
        uvm_page_native::page_layout::direct_address,
    };

    const GSP_PAGE: usize = 4096;
    const HOST_PAGE: usize = b::PAGE_SIZE;
    const ENTRIES: usize = GSP_PAGE / size_of::<u64>();
    const _: () = assert!(HOST_PAGE >= GSP_PAGE && HOST_PAGE % GSP_PAGE == 0);

    enum Payload<'a> {
        Firmware(&'a [u8]),
        SaveArea(usize),
    }

    struct PayloadPage {
        page: NonNull<b::page>,
        dma: b::dma_addr_t,
    }

    struct TablePage {
        cpu: NonNull<c_void>,
        dma: b::dma_addr_t,
    }

    impl TablePage {
        fn write(&mut self, index: usize, address: u64) {
            debug_assert!(index < ENTRIES);
            // Coherent table entries contain little-endian DMA addresses.
            unsafe { self.cpu.cast::<u64>().as_ptr().add(index).write_volatile(address.to_le()) };
        }
    }

    /// Owns single host-page payload mappings and separate coherent GSP table pages.
    pub(crate) struct Radix3Image {
        pub(crate) retained: crate::retained_native::Link,
        pci: Option<NonNull<c_void>>,
        pub(crate) device: NonNull<b::device>,
        direction: b::dma_data_direction,
        payload: AutoKernelVec<PayloadPage>,
        tables: AutoKernelVec<TablePage>,
        page_count: usize,
    }

    impl Radix3Image {
        /// # Safety
        /// The caller holds a live PCI lease for the duration of this call.
        #[inline(never)]
        pub(crate) unsafe fn load(pci: *mut c_void, bytes: &[u8]) -> Result<KBox<Self>, i32> {
            // SAFETY: The caller holds a PCI lease through allocation.
            unsafe { Self::allocate(pci, Payload::Firmware(bytes)) }
        }

        /// # Safety
        /// The caller holds a live PCI lease for the duration of this call.
        pub(crate) unsafe fn save_area(pci: *mut c_void, bytes: usize) -> Result<KBox<Self>, i32> {
            // SAFETY: The caller holds a PCI lease through allocation.
            unsafe { Self::allocate(pci, Payload::SaveArea(bytes)) }
        }

        #[inline(never)]
        unsafe fn allocate(pci: *mut c_void, payload: Payload<'_>) -> Result<KBox<Self>, i32> {
            use b::dma_data_direction as Direction;
            let (len, data, direction) = match payload {
                Payload::Firmware(bytes) => (bytes.len(), bytes, Direction::DMA_TO_DEVICE),
                Payload::SaveArea(len) => (len, &[][..], Direction::DMA_BIDIRECTIONAL),
            };
            let page_count = len.div_ceil(GSP_PAGE);
            let level2 = page_count.div_ceil(ENTRIES);
            let level1 = level2.div_ceil(ENTRIES);
            if level1 == 0 {
                return Err(-(b::EINVAL as i32));
            }
            if level1 > ENTRIES {
                return Err(-(b::EFBIG as i32));
            }

            let pci = NonNull::new(pci).ok_or(-(b::ENODEV as i32))?;
            if !unsafe { nv_rs_pci_get(pci.as_ptr()) } {
                return Err(-(b::ENODEV as i32));
            }
            let device = (!unsafe { nv_rs_pci_is_removed(pci.as_ptr()) })
                .then(|| unsafe { b::get_device(nv_rs_pci_device(pci.as_ptr()).cast()) })
                .and_then(NonNull::new);
            let Some(device) = device else {
                unsafe { nv_rs_pci_put(pci.as_ptr()) };
                return Err(-(b::ENODEV as i32));
            };

            let mut image = Self {
                retained: crate::retained_native::Link::new(),
                pci: Some(pci),
                device,
                direction,
                payload: AutoKernelVec::new(),
                tables: AutoKernelVec::new(),
                page_count,
            };
            let table_count = level2 + level1 + 1;
            let host_pages = len.div_ceil(HOST_PAGE);
            if !image.payload.0.reserve(host_pages)
                || !image.tables.0.reserve(table_count)
            {
                return Err(-(b::ENOMEM as i32));
            }
            image.map_payload(host_pages, data)?;
            for _ in 0..table_count {
                let mut dma = 0;
                let cpu = NonNull::new(unsafe {
                    b::dma_alloc_attrs(device.as_ptr(), GSP_PAGE, &mut dma, b::GFP_KERNEL | b::__GFP_ZERO, 0)
                }).ok_or(-(b::ENOMEM as i32))?;
                // Capacity was reserved before any DMA allocation.
                image.tables.0.push(TablePage { cpu, dma }).unwrap();
            }
            image.fill_tables(level2, level1);
            KBox::new(image, GFP_KERNEL).map_err(|_| -(b::ENOMEM as i32))
        }

        #[inline(never)]
        fn map_payload(&mut self, host_pages: usize, bytes: &[u8]) -> Result<(), i32> {
            let mut chunks = bytes.chunks(HOST_PAGE);
            for _ in 0..host_pages {
                // The save area has no image. Zero each page before making it
                // accessible to GSP-RM, including unused bytes in the last page.
                let chunk = chunks.next().unwrap_or_default();
                let flags = if chunk.len() == HOST_PAGE {
                    b::GFP_KERNEL
                } else {
                    b::GFP_KERNEL | b::__GFP_ZERO
                };
                let page = NonNull::new(unsafe { b::alloc_pages(flags, 0) })
                    .ok_or(-(b::ENOMEM as i32))?;
                let cpu = direct_address(page.as_ptr()).cast::<u8>();
                let words = chunk.chunks_exact(size_of::<u64>());
                let tail = words.remainder();
                for (index, word) in words.enumerate() {
                    let value = u64::from_ne_bytes(word.try_into().unwrap());
                    unsafe { cpu.cast::<u64>().add(index).write_volatile(value) };
                }
                for (index, byte) in tail.iter().copied().enumerate() {
                    unsafe { cpu.add(chunk.len() - tail.len() + index).write_volatile(byte) };
                }
                let dma = unsafe { b::dma_map_page_attrs(self.device.as_ptr(), page.as_ptr(), 0, HOST_PAGE, self.direction, 0) };
                if dma == b::dma_addr_t::MAX {
                    unsafe { b::__free_pages(page.as_ptr(), 0) };
                    return Err(-(b::EIO as i32));
                }
                #[cfg(CONFIG_DMA_API_DEBUG)]
                unsafe { b::debug_dma_mapping_error(self.device.as_ptr(), dma) };
                self.payload.0.push(PayloadPage { page, dma }).unwrap();
            }
            Ok(())
        }

        fn fill_tables(&mut self, level2: usize, level1: usize) {
            let (leaf, parents) = self.tables.0.as_mut_slice().split_at_mut(level2);
            let (middle, root) = parents.split_at_mut(level1);
            for page in 0..self.page_count {
                let offset = page * GSP_PAGE;
                let payload = &self.payload.0.as_slice()[offset / HOST_PAGE];
                let address = payload.dma as u64 + (offset % HOST_PAGE) as u64;
                leaf[page / ENTRIES].write(page % ENTRIES, address);
            }
            for (index, table) in leaf.iter().enumerate() {
                middle[index / ENTRIES].write(index % ENTRIES, table.dma as u64);
            }
            for (index, table) in middle.iter().enumerate() {
                root[0].write(index, table.dma as u64);
            }
            unsafe { b::dma_wmb() };
        }

        /// Bus address of a 4 KiB GSP page. Do not expose host-page padding.
        pub(crate) fn page(&self, index: usize) -> Option<u64> {
            if index >= self.page_count {
                return None;
            }
            let offset = index.checked_mul(GSP_PAGE)?;
            let payload = self.payload.0.as_slice().get(offset / HOST_PAGE)?;
            (payload.dma as u64).checked_add((offset % HOST_PAGE) as u64)
        }

        pub(crate) fn address(&self) -> u64 {
            self.tables.0.as_slice().last().map_or(0, |table| table.dma as u64)
        }

        pub(crate) fn page_count(&self) -> u64 {
            self.page_count as u64
        }

        pub(crate) fn take_pci_lease(&mut self) -> Option<NonNull<c_void>> {
            self.pci.take()
        }

        pub(crate) fn release_pci_lease(&mut self) {
            if let Some(pci) = self.pci.take() {
                unsafe { nv_rs_pci_put(pci.as_ptr()) };
            }
        }
    }

    impl Drop for Radix3Image {
        fn drop(&mut self) {
            let dev = self.device.as_ptr();
            unsafe {
                for table in self.tables.0.as_slice().iter().rev() {
                    b::dma_free_attrs(dev, GSP_PAGE, table.cpu.as_ptr(), table.dma, 0);
                }
                for page in self.payload.0.as_slice() {
                    b::dma_unmap_page_attrs(dev, page.dma, HOST_PAGE, self.direction, 0);
                    b::__free_pages(page.page.as_ptr(), 0);
                }
                b::put_device(dev);
            }
            self.release_pci_lease();
        }
    }
}

#[cfg(nv_rs_unified)]
pub(crate) use radix3::Radix3Image;

pub(crate) unsafe fn nv_rs_ga10x_xid(line: *const u8, len: u32) {
    if !line.is_null() {
        let bytes = unsafe { core::slice::from_raw_parts(line, len.min(512) as usize) };
        kernel::pr_err!("{}\n", core::str::from_utf8(bytes).unwrap_or("invalid GPU Xid"));
    }
}
/// Copy a fallback PCI ROM while the caller holds the diagnostic GPU lease.
#[cfg(nv_rs_unified)]
pub(crate) unsafe fn copy_expansion_rom(pci: *mut c_void, out: &mut [u8]) -> Result<usize, i32> {
    if out.len() < 512 {
        return Err(-22);
    }
    // SAFETY: the caller retains the device lease through the ROM unmap.
    let dev = unsafe { pdev(pci) };
    // SAFETY: the same lease pins the removal flag.
    if dev.is_null() || unsafe { nv_rs_pci_is_removed(pci) } {
        return Err(-19);
    }
    let mut size = 0;
    // SAFETY: the device remains referenced, and size is writable.
    let rom = unsafe { bindings::pci_map_rom(dev, &mut size) };
    if rom.is_null() {
        return Err(-2);
    }
    let len = size.min(out.len());
    if len >= 512 {
        // SAFETY: both the active mapping and the destination cover len bytes.
        unsafe { bindings::memcpy_fromio(out.as_mut_ptr().cast(), rom, len) };
    }
    // SAFETY: pair every successful map, including undersized ROMs.
    unsafe { bindings::pci_unmap_rom(dev, rom) };
    if len < 512 {
        Err(-2)
    } else {
        Ok(len)
    }
}

pub(crate) fn nv_rs_gsp_log(_pci: *mut c_void, stage: u32, a: u32, b: u32) {
    kernel::pr_debug!("GSP stage={} {:#x} {:#x}\n", stage, a, b);
}
pub(crate) fn nv_rs_v100_internal_vram_mb() -> u32 {
    // SAFETY: the module parameter is read-only after load.
    unsafe { ptr::read_volatile(&raw const V100_RESERVE_MB) }
}
pub(crate) fn nv_rs_gv100_irq_diag_log(gpu: u32, kind: u32, a: u32, b: u32, c: u32, d: u32) {
    match kind {
        6 => kernel::pr_warn!("GPU {} Xid 80, PBDMA error pbdma_mask={:#x} intr0={:#x} intr1={:#x} pfifo={:#x}\n", gpu, a, b, c, d),
        7 => kernel::pr_warn!("GPU {} Xid 32, PBDMA HCE error pbdma_mask={:#x} intr1={:#x} hce_dbg0={:#x} hce_dbg1={:#x}\n", gpu, a, b, c, d),
        _ => kernel::pr_warn!("GV100 GPU {} IRQ {} {:#x} {:#x} {:#x} {:#x}\n", gpu, kind, a, b, c, d),
    }
}

// Standalone FFI declarations for individually compiled oracle and guest modules.
#[cfg(not(nv_rs_unified))]
unsafe extern "C" {
    fn nv_rs_pci_device(pci: *mut c_void) -> *mut c_void;
    fn nv_rs_pci_is_removed(pci: *mut c_void) -> bool;
    fn nv_rs_pci_gsp_is_primary(pci: *mut c_void) -> bool;
    fn nv_rs_pci_gsp_domain(pci: *mut c_void) -> u32;
    fn nv_rs_pci_gsp_task_size() -> u64;
    fn nv_rs_pci_pdev(pci: *mut c_void) -> *mut c_void;
}
