// SPDX-License-Identifier: MIT

//! RMAPI procfs metadata and NVIDIA capability minors.

use core::{ffi::c_void, mem::MaybeUninit, ptr};
use kernel::{bindings, ffi::c_char};

const MINOR_COUNT: u32 = 8192;
const NVLINK_FABRIC: u32 = 0;
const MIG_CONFIG: u32 = 1;
const MIG_MONITOR: u32 = 2;
const MIG_GPU_BASE: u32 = 3;
const MAX_GPUS: u32 = 32;
const MAX_INSTANCES: u32 = 15;
const MAX_COMPUTE_INSTANCES: u32 = 8;
const FABRIC_IMEX: u32 = MIG_GPU_BASE + MAX_GPUS * MAX_INSTANCES * (1 + MAX_COMPUTE_INSTANCES);
const _: () = assert!(FABRIC_IMEX == 4323 && FABRIC_IMEX < MINOR_COUNT);

const LOOKUP_FOLLOW: u32 = 1;

type ProcDir = bindings::proc_dir_entry;
type SeqFile = bindings::seq_file;
type Show = unsafe extern "C" fn(*mut SeqFile, *mut c_void) -> i32;

// These procfs and namei APIs are exported by Linux but absent from the
// kernel crate bindings on Debian 7.3.
unsafe extern "C" {
    fn kern_path(name: *const c_char, flags: u32, result: *mut bindings::path) -> i32;
    fn proc_mkdir(name: *const c_char, parent: *mut ProcDir) -> *mut ProcDir;
    pub(crate) fn proc_create_single_data(
        name: *const c_char,
        mode: bindings::umode_t,
        parent: *mut ProcDir,
        show: Show,
        data: *mut c_void,
    ) -> *mut ProcDir;
    pub(crate) fn proc_remove(entry: *mut ProcDir);
}

// Module startup and shutdown serialize these fields. The kernel owns open
// capabilities files and their references through CAPS_OPS.
static mut CAPS_DEVICE: MaybeUninit<bindings::cdev> = MaybeUninit::uninit();
static mut CAPS_DEVNO: bindings::dev_t = 0;
static mut MINORS_DIR: *mut ProcDir = ptr::null_mut();

unsafe extern "C" fn caps_noop(_: *mut bindings::inode, _: *mut bindings::file) -> i32 {
    0
}

static mut CAPS_OPS: bindings::file_operations = bindings::file_operations {
    owner: &raw mut bindings::__this_module,
    open: Some(caps_noop),
    release: Some(caps_noop),
    ..unsafe { MaybeUninit::zeroed().assume_init() }
};

pub(crate) fn acquire_capability(minor: u32, descriptor: i32) -> Result<u64, u32> {
    if minor != MIG_CONFIG && minor != MIG_MONITOR {
        return Err(0x1f);
    }
    if unsafe { CAPS_DEVNO } == 0 {
        return Err(0x56);
    }
    let fd = u32::try_from(descriptor).map_err(|_| 0x1bu32)?;
    let file = unsafe { bindings::fget(fd) };
    if file.is_null() {
        return Err(0x1b);
    }
    unsafe {
        let inode = (*file).f_inode;
        if inode.is_null()
            || !core::ptr::eq((*file).f_op, &raw const CAPS_OPS)
            || ((*inode).i_rdev & ((1 << bindings::MINORBITS) - 1)) != minor
        {
            bindings::fput(file);
            return Err(0x1b);
        }
    }
    Ok(file.expose_provenance() as u64)
}

/// The token owns the file reference retained by acquire_capability.
pub(crate) unsafe fn release_capability(token: u64) {
    if token != 0 {
        unsafe { bindings::fput(core::ptr::with_exposed_provenance_mut(token as usize)) };
    }
}

fn register_caps() -> i32 {
    let mut devno = 0;
    let rc = unsafe {
        bindings::alloc_chrdev_region(&mut devno, 0, MINOR_COUNT, c"nvidia-caps".as_ptr().cast())
    };
    if rc < 0 {
        return rc;
    }
    let device = (&raw mut CAPS_DEVICE).cast::<bindings::cdev>();
    unsafe {
        bindings::cdev_init(device, &raw const CAPS_OPS);
        (*device).owner = &raw mut bindings::__this_module;
    }
    let rc = unsafe { bindings::cdev_add(device, devno, MINOR_COUNT) };
    if rc < 0 {
        unsafe { bindings::unregister_chrdev_region(devno, MINOR_COUNT) };
        return rc;
    }
    unsafe { CAPS_DEVNO = devno };
    0
}

unsafe extern "C" fn show_capability(seq: *mut SeqFile, _: *mut c_void) -> i32 {
    let minor = unsafe { (*seq).private } as u32;
    let mode = if minor == MIG_MONITOR {
        0o444u32
    } else {
        0o400u32
    };
    unsafe {
        bindings::seq_printf(
            seq,
            c"DeviceFileMinor: %u\nDeviceFileMode: %u\nDeviceFileModify: 0\n"
                .as_ptr()
                .cast(),
            minor,
            mode,
        );
    }
    0
}

unsafe extern "C" fn show_mig_minors(seq: *mut SeqFile, _: *mut c_void) -> i32 {
    unsafe {
        bindings::seq_printf(
            seq,
            c"config %u\nmonitor %u\n".as_ptr().cast(),
            MIG_CONFIG,
            MIG_MONITOR,
        );
    }
    let mut minor = MIG_GPU_BASE;
    for gpu in 0..MAX_GPUS {
        for instance in 0..MAX_INSTANCES {
            unsafe {
                bindings::seq_printf(
                    seq,
                    c"gpu%u/gi%u/access %u\n".as_ptr().cast(),
                    gpu,
                    instance,
                    minor,
                );
            }
            minor = minor.wrapping_add(1);
            for compute in 0..MAX_COMPUTE_INSTANCES {
                unsafe {
                    bindings::seq_printf(
                        seq,
                        c"gpu%u/gi%u/ci%u/access %u\n".as_ptr().cast(),
                        gpu,
                        instance,
                        compute,
                        minor,
                    );
                }
                minor = minor.wrapping_add(1);
            }
        }
    }
    0
}

unsafe extern "C" fn show_nvlink_minors(seq: *mut SeqFile, _: *mut c_void) -> i32 {
    unsafe { bindings::seq_printf(seq, c"fabric-mgmt %u\n".as_ptr().cast(), NVLINK_FABRIC) };
    0
}

unsafe extern "C" fn show_sys_minors(seq: *mut SeqFile, _: *mut c_void) -> i32 {
    unsafe { bindings::seq_printf(seq, c"fabric-imex-mgmt %u\n".as_ptr().cast(), FABRIC_IMEX) };
    0
}

fn add_file(parent: *mut ProcDir, name: &core::ffi::CStr, show: Show, minor: u32) {
    unsafe {
        proc_create_single_data(
            name.as_ptr().cast(),
            0o444,
            parent,
            show,
            minor as usize as *mut c_void,
        );
    }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_caps_init(parent: *mut ProcDir) -> *mut ProcDir {
    let mut existing = MaybeUninit::<bindings::path>::uninit();
    if unsafe {
        kern_path(
            c"/proc/driver/nvidia-caps".as_ptr().cast(),
            LOOKUP_FOLLOW,
            existing.as_mut_ptr(),
        )
    } == 0
    {
        unsafe {
            bindings::path_put(existing.as_ptr());
            bindings::_printk(c"\x016nvidia_rs: /proc/driver/nvidia-caps already exists; skipping nvidia-caps chrdev\n".as_ptr().cast());
        }
        return ptr::null_mut();
    }
    if register_caps() != 0 {
        unsafe {
            bindings::_printk(c"\x014nvidia_rs: failed to register nvidia-caps chrdev; skipping capabilities procfs\n".as_ptr().cast());
        }
        return ptr::null_mut();
    }
    let caps = unsafe { proc_mkdir(c"capabilities".as_ptr().cast(), parent) };
    if !caps.is_null() {
        add_file(caps, c"fabric-imex-mgmt", show_capability, FABRIC_IMEX);
        let mig = unsafe { proc_mkdir(c"mig".as_ptr().cast(), caps) };
        if !mig.is_null() {
            add_file(mig, c"config", show_capability, MIG_CONFIG);
            add_file(mig, c"monitor", show_capability, MIG_MONITOR);
        }
    }
    let minors = unsafe { proc_mkdir(c"driver/nvidia-caps".as_ptr().cast(), ptr::null_mut()) };
    if !minors.is_null() {
        add_file(minors, c"mig-minors", show_mig_minors, 0);
        add_file(minors, c"nvlink-minors", show_nvlink_minors, 0);
        add_file(minors, c"sys-minors", show_sys_minors, 0);
    }
    unsafe { MINORS_DIR = minors };
    caps
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_caps_exit() {
    let minors = unsafe { MINORS_DIR };
    if !minors.is_null() {
        unsafe { proc_remove(minors) };
    }
    let devno = unsafe { CAPS_DEVNO };
    if devno != 0 {
        unsafe {
            bindings::cdev_del((&raw mut CAPS_DEVICE).cast());
            bindings::unregister_chrdev_region(devno, MINOR_COUNT);
        }
    }
    unsafe {
        MINORS_DIR = ptr::null_mut();
        CAPS_DEVNO = 0;
    }
}

unsafe extern "C" {
    fn nv_rs_registry_msi_options(
        global: *mut *const c_char,
        per_device: *mut *const c_char,
    ) -> u32;
    fn nv_rs_unpriv_profiling() -> bool;
    #[cfg(not(nv_rs_rmapi_edu))]
    fn nv_rs_ga10x_gsp_enabled() -> bool;
}

unsafe extern "C" fn show_params(seq: *mut SeqFile, _: *mut c_void) -> i32 {
    let version = crate::rmapi_ioctl_native::active_driver_version();
    let major = version.iter().take_while(|b| b.is_ascii_digit()).fold(0u32, |v, b| {
        v.saturating_mul(10).saturating_add(u32::from(*b - b'0'))
    });
    let modern = major >= 615;
    #[cfg(nv_rs_unified)]
    let topology = crate::gpu_owner_native::params::p2p_topology();
    #[cfg(not(nv_rs_unified))]
    let topology = 0u32;
    let mut global = ptr::null();
    let mut per_device = ptr::null();
    #[cfg(nv_rs_unified)]
    let (uid, gid, mode) = {
        use crate::gpu_owner_native::params;
        (params::nv_rs_dev_uid(), params::nv_rs_dev_gid(), params::nv_rs_dev_mode())
    };
    #[cfg(not(nv_rs_unified))]
    let (uid, gid, mode) = (0u32, 0u32, 0o666u32);
    #[cfg(nv_rs_unified)]
    let ordering = crate::gpu_owner_native::params::ro_mode();
    #[cfg(not(nv_rs_unified))]
    let ordering = 0u32;
    let enable_msi = unsafe { nv_rs_registry_msi_options(&mut global, &mut per_device) };
    #[cfg(not(nv_rs_rmapi_edu))]
    let gpu_firmware = unsafe { nv_rs_ga10x_gsp_enabled() };
    #[cfg(nv_rs_rmapi_edu)]
    let gpu_firmware = true;
    #[cfg(all(nv_rs_unified, not(nv_rs_pci_edu)))]
    let (nvlink, resize) = (
        crate::gpu_owner_native::params::nv_rs_nvlink_enabled(),
        crate::pci_adapter_native::resize_enabled(),
    );
    #[cfg(any(not(nv_rs_unified), nv_rs_pci_edu))]
    let (nvlink, resize) = (true, true);
    let admin_only = !unsafe { nv_rs_unpriv_profiling() };
    let empty = c"".as_ptr().cast();
    unsafe {
        bindings::seq_printf(
            seq,
            c"\
    ResmanDebugLevel: 4294967295\n\
    RmLogonRC: 1\n\
    ModifyDeviceFiles: 0\n\
    DeviceFileUID: %u\n\
    DeviceFileGID: %u\n\
    DeviceFileMode: %u\n\
    InitializeSystemMemoryAllocations: 1\n\
    %s\
    EnableMSI: %u\n\
    EnablePCIeGen3: 0\n\
    MemoryPoolSize: 0\n\
    KMallocHeapMaxSize: 0\n\
    VMallocHeapMaxSize: 0\n\
    IgnoreMMIOCheck: 0\n\
    EnableStreamMemOPs: 0\n\
    %s\
    NvLinkDisable: %u\n\
    RmProfilingAdminOnly: %u\n\
    %s\
    EnableS0ixPowerManagement: 0\n\
    S0ixPowerManagementVideoMemoryThreshold: 256\n\
    DynamicPowerManagement: 3\n\
    DynamicPowerManagementVideoMemoryThreshold: 200\n\
    %sRegisterPCIDriver: 1\n\
    EnablePCIERelaxedOrderingMode: %u\n\
    %sEnableResizableBar: %u\n\
    EnableGpuFirmware: %u\n\
    EnableGpuFirmwareLogs: 2\n\
    RmNvlinkBandwidthLinkCount: 0\n\
    EnableDbgBreakpoint: 0\n\
    OpenRmEnableUnsupportedGpus: 1\n\
    DmaRemapPeerMmio: 1\n\
    ImexChannelCount: 2048\n\
    CreateImexChannel0: 0\n\
    %s\
    RegistryDwords: \"%s\"\n\
    RegistryDwordsPerDevice: \"%s\"\n\
    %sRmMsg: \"\"\n\
    GpuBlacklist: \"\"\n\
    TemporaryFilePath: \"\"\n\
    ExcludedGpus: \"\"\n\
            ".as_ptr().cast(),
            uid, gid, mode & 0o666,
            if modern { c"".as_ptr() } else { c"UsePageAttributeTable: 4294967295\n".as_ptr() },
            enable_msi,
            if major >= 620 { c"EnableNUMA: 0\n" } else if modern {
                c"EnableUserNUMAManagement: 0\n"
            } else { c"EnableUserNUMAManagement: 1\n" }.as_ptr(),
            u32::from(!nvlink), u32::from(admin_only),
            if modern {
                c"PreserveVideoMemoryAllocations: 2\nUseKernelSuspendNotifiers: 1\n"
            } else { c"PreserveVideoMemoryAllocations: 0\n" }.as_ptr(),
            if modern { c"TegraGpuPgMask: 4294967295\n".as_ptr() } else { c"".as_ptr() },
            ordering,
            if major >= 620 { c"EnablePCIeErrorRecovery: 1\n".as_ptr() } else { c"".as_ptr() },
            u32::from(resize), if gpu_firmware { 18u32 } else { 0u32 },
            if modern {
                c"EnableSystemMemoryPools: 529\nOsEnableCxlSupport: 1\nEnableDebuggerInterface: 0\nGpuInitOnProbe: 2\nCoherentGPUMemoryMode: \"driver\"\n"
            } else {
                match topology {
                    1 => c"GrdmaPciTopoCheckOverride: 1\nCoherentGPUMemoryMode: \"\"\n",
                    2 => c"GrdmaPciTopoCheckOverride: 2\nCoherentGPUMemoryMode: \"\"\n",
                    _ => c"GrdmaPciTopoCheckOverride: 0\nCoherentGPUMemoryMode: \"\"\n",
                }
            }.as_ptr(),
            if global.is_null() { empty } else { global },
            if per_device.is_null() {
                empty
            } else {
                per_device
            },
            if modern { c"RegistryBinaryFilePerDevice: \"\"\n".as_ptr() } else { c"".as_ptr() },
        );
    }
    0
}

unsafe extern "C" fn show_warnings(seq: *mut SeqFile, _: *mut c_void) -> i32 {
    unsafe { bindings::__seq_puts(seq, c"The NVIDIA graphics driver tries to detect potential problems\nwith the host system and warns about them using the system's\nlogging mechanisms. Important warning message are also logged\nto dedicated text files in this directory.\n".as_ptr().cast()) };
    0
}

unsafe extern "C" fn show_patches(seq: *mut SeqFile, _: *mut c_void) -> i32 {
    unsafe { bindings::__seq_puts(seq, c"The NVIDIA graphics driver's kernel interface files can be\npatched to improve compatibility with new Linux kernels or to\nfix bugs in these files. When applied, each official patch\nprovides a short text file with a short description of itself\nin this directory.\n".as_ptr().cast()) };
    0
}

unsafe extern "C" fn show_registry(seq: *mut SeqFile, _: *mut c_void) -> i32 {
    unsafe { bindings::__seq_puts(seq, c"Binary: \"\"\n".as_ptr().cast()) };
    0
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_proc_info_init(parent: *mut ProcDir) {
    add_file(parent, c"params", show_params, 0);
    add_file(parent, c"registry", show_registry, 0);
    let warnings = unsafe { proc_mkdir(c"warnings".as_ptr().cast(), parent) };
    if !warnings.is_null() {
        add_file(warnings, c"README", show_warnings, 0);
    }
    let patches = unsafe { proc_mkdir(c"patches".as_ptr().cast(), parent) };
    if !patches.is_null() {
        add_file(patches, c"README", show_patches, 0);
    }
}
