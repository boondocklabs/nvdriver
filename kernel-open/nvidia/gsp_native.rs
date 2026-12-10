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
static mut EVENTS: bool = true;
static mut PASSTHRU: i32 = -1;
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
param!(PARAM_GSP_RM, "ga10x_gsp_rm", &raw const bindings::param_ops_charp, (&raw mut GSP_RM).cast(), 0o444);
metadata!(TYPE_GSP_RM, "parmtype=ga10x_gsp_rm:charp");
metadata!(DESC_GSP_RM, "parm=ga10x_gsp_rm:GSP-RM profile release or auto (default: 580)");
param!(PARAM_PASSTHRU, "gsp_passthru", &raw const bindings::param_ops_int, (&raw mut PASSTHRU).cast(), 0o444);
param!(PARAM_PRIMARY, "gsp_primary", &raw const bindings::param_ops_int, (&raw mut PRIMARY).cast(), 0o444);
metadata!(TYPE_PASSTHRU, "parmtype=gsp_passthru:int");
metadata!(TYPE_PRIMARY, "parmtype=gsp_primary:int");
metadata!(DESC_PASSTHRU, "parm=gsp_passthru:GspSystemInfo.bIsPassthru, -1 auto or 0/1 override");
metadata!(DESC_PRIMARY, "parm=gsp_primary:GspSystemInfo.bIsPrimary, -1 auto or 0/1 override");
metadata!(TYPE_GSP, "parmtype=ga10x_gsp:bool");
metadata!(TYPE_EVENTS, "parmtype=ga10x_events:bool");
metadata!(TYPE_TRACE, "parmtype=gsp_route_trace:bool");
metadata!(DESC_GSP, "parm=ga10x_gsp:GA10x: boot GSP-RM and run the kernel-side RM in ga10x*.rs; 0 = gsp_bringup's own path (default: 1)");
metadata!(DESC_EVENTS, "parm=ga10x_events:GA10x and GV100: RM events from the engines' non-stall interrupts (default: 1)");
metadata!(DESC_TRACE, "parm=gsp_route_trace:Log GA10x GSP-RM routing: controls, mirrored allocs and frees (default: 0)");

/// Return the read-only GSP load option.
#[no_mangle]
pub extern "C" fn nv_rs_ga10x_gsp_enabled() -> bool {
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
    pub(crate) pad2: [u8; 6],
}

#[cfg(CONFIG_X86)]
fn boot_has(feature: u32) -> bool {
    // Read the feature bits that Linux has accepted and enabled at boot.
    let cpu = &raw const bindings::boot_cpu_data;
    let bits = unsafe { (&raw const (*cpu).__bindgen_anon_3.x86_capability).cast::<u32>() };
    unsafe { bits.add((feature / 32) as usize).read() & (1 << (feature % 32)) != 0 }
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
        use crate::pci_adapter_native::GpuBar;
        for i in 0..6usize {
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
        if bindings::pcie_capability_read_dword(dev, bindings::PCI_EXP_DEVCAP as _, &mut cap) == 0 {
            out.flr_supported = u8::from(cap & bindings::PCI_EXP_DEVCAP_FLR != 0);
        }
        out.bar0_64b =
            u8::from((*dev).resource[0].flags & bindings::IORESOURCE_MEM_64 as usize != 0);
        let bus = (*dev).bus;
        out.behind_bridge = u8::from(!bus.is_null() && !(*bus).self_.is_null());
        out.dev_id = (u32::from((*bus).number) << 8 | (*dev).devfn) & 0xffff;
        out.max_user_va = nv_rs_pci_gsp_task_size();
        out.page_size = bindings::PAGE_SIZE as u64;
        out.domain = nv_rs_pci_gsp_domain(pci);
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
    match which {
        1 => {
            (unsafe { bindings::ktime_get_with_offset(bindings::tk_offsets_TK_OFFS_REAL) } as u64)
                / 1000
        }
        #[cfg(CONFIG_X86)]
        2 => ordered_tsc(),
        3 => unsafe { bindings::ktime_get_raw() as u64 },
        _ => 0,
    }
}

// Direct same-crate calls to native Rust modules.
#[cfg(nv_rs_unified)]
use crate::pci_adapter_native::nv_rs_pci_device;
#[cfg(nv_rs_unified)]
use crate::pci_adapter_native::nv_rs_pci_gsp_domain;
#[cfg(nv_rs_unified)]
use crate::pci_adapter_native::nv_rs_pci_is_removed;

// Direct same-crate calls to native Rust modules.
#[cfg(nv_rs_unified)]
use crate::pci_adapter_native::nv_rs_pci_gsp_is_primary;
#[cfg(nv_rs_unified)]
use crate::pci_adapter_native::nv_rs_pci_gsp_task_size;
#[cfg(nv_rs_unified)]
use crate::pci_adapter_native::nv_rs_pci_pdev;


#[no_mangle]
pub extern "C" fn nv_rs_ga10x_gsp_rm() -> *const c_char {
    unsafe { if GSP { GSP_RM } else { GSP_RM_580.as_ptr().cast() } }
}

/// Probe through the firmware loader, including its configured compressed-file paths.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_firmware_installed(name: *const u8) -> bool {
    if name.is_null() || unsafe { name.read() } == 0 { return false; }
    let mut firmware: *const bindings::firmware = ptr::null();
    let found = unsafe {
        bindings::request_firmware_direct(&mut firmware, name.cast(), ptr::null_mut()) == 0
    };
    if !firmware.is_null() {
        unsafe { bindings::release_firmware(firmware) };
    }
    found
}

#[no_mangle]
pub unsafe extern "C" fn nv_rs_ga10x_link_caps(
    pci: *mut c_void, gpu: *mut u32, root: *mut u32,
) {
    unsafe {
        if !gpu.is_null() { gpu.write(0); }
        if !root.is_null() { root.write(0); }
        let dev = pdev(pci);
        if dev.is_null() || nv_rs_pci_is_removed(pci) { return; }
        if !gpu.is_null() {
            bindings::pcie_capability_read_dword(dev, bindings::PCI_EXP_LNKCAP as i32, gpu);
        }
        if root.is_null() { return; }
        let mut bus = (*dev).bus;
        while !bus.is_null() && !(*bus).parent.is_null() {
            let up = (*bus).self_;
            if up.is_null() { break; }
            let kind = (u32::from((*up).pcie_flags_reg) & bindings::PCI_EXP_FLAGS_TYPE) >> 4;
            if (*up).pcie_cap != 0 && kind == bindings::PCI_EXP_TYPE_ROOT_PORT {
                bindings::pcie_capability_read_dword(up, bindings::PCI_EXP_LNKCAP as i32, root);
                return;
            }
            bus = (*up).bus;
        }
    }
}

// Standalone FFI declarations for individually compiled oracle and guest modules.
#[cfg(not(nv_rs_unified))]
unsafe extern "C" {
    fn nv_rs_pci_device(pci: *mut c_void) -> *mut c_void;
    fn nv_rs_pci_gsp_domain(pci: *mut c_void) -> u32;
    fn nv_rs_pci_is_removed(pci: *mut c_void) -> bool;
    fn nv_rs_pci_gsp_is_primary(pci: *mut c_void) -> bool;
    fn nv_rs_pci_gsp_task_size() -> u64;
    fn nv_rs_pci_pdev(pci: *mut c_void) -> *mut c_void;
}
