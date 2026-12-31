// SPDX-License-Identifier: MIT

//! Read-only per-GPU procfs information.

use core::{ffi::{c_void, CStr}, mem, ptr, sync::atomic::Ordering};
use kernel::{bindings as b, ffi::c_char};

use super::{rmapi_device_state::DeviceLock, GpuNode, NodeLock};

#[allow(improper_ctypes)]
unsafe extern "C" {
    fn __seq_puts(file: *mut b::seq_file, text: *const c_char);
    fn nv_rs_rmapi_gpu_uuid(state: *mut c_void, gpu: u32, uuid: *mut u8) -> i32;
    fn nv_rs_runtime_engines() -> bool;
    fn nv_rs_live_pci_irq() -> bool;
    fn nv_rs_dyn_bar1_p2p() -> bool;
    fn nv_rs_unlock_ada_tensor() -> bool;
    fn nv_rs_disable_ecc() -> bool;
    fn nv_rs_unpriv_profiling() -> bool;
    fn nv_rs_idle_pstate() -> bool;
    fn nv_rs_idle_pstate_delay_s() -> u32;
    fn nv_rs_idle_pstate_gpc_khz() -> u32;
}

struct Snapshot {
    vendor: u32,
    device: u32,
    subvendor: u32,
    subdevice: u32,
    irq: u32,
    pcie: bool,
    platform: bool,
    present: bool,
    gpu_id: u32,
    boot0: u32,
    minor: i32,
    dma_mask: u64,
    rate: i32,
    bdf: [core::ffi::c_char; 32],
}

impl Snapshot {
    unsafe fn read(node: *mut GpuNode) -> Self {
        let mut snapshot = Self {
            vendor: 0, device: 0, subvendor: 0, subdevice: 0, irq: 0, pcie: true, platform: false, present: false,
            gpu_id: 0, boot0: 0, minor: -1, dma_mask: 0, rate: 0, bdf: [0; 32],
        };
        if node.is_null() {
            return snapshot;
        }
        let _device = DeviceLock::lock();
        unsafe {
            let pdev = (*node).pdev;
            if (*node).live && !pdev.is_null() {
                snapshot.vendor = u32::from((*pdev).vendor);
                snapshot.device = u32::from((*pdev).device);
                snapshot.subvendor = u32::from((*pdev).subsystem_vendor);
                snapshot.subdevice = u32::from((*pdev).subsystem_device);
                snapshot.irq = (*pdev).irq;
                snapshot.dma_mask = (*pdev).dma_mask;
                snapshot.pcie = (*pdev).pcie_cap != 0;
                snapshot.present = true;
            } else if (*node).live && !(*node).device.is_null() {
                snapshot.vendor = 0x10de;
                snapshot.device = u32::from((*node).device_id);
                snapshot.subvendor = snapshot.vendor;
                snapshot.subdevice = snapshot.device;
                snapshot.irq = (*node).irq;
                snapshot.dma_mask = 1u64.checked_shl(u32::from((*node).dma_bits)).unwrap_or(0).wrapping_sub(1);
                snapshot.platform = true;
                snapshot.present = true;
            }
            snapshot.gpu_id = (*node).gpu_id;
            snapshot.boot0 = (*node).boot0;
            snapshot.minor = (*node).minor_index;
            snapshot.rate = (*node).tensor_fp32_rate.load(Ordering::Relaxed);
            snapshot.bdf = (*node).bdf;
        }
        snapshot
    }

    fn uuid(&self) -> Option<[u8; 16]> {
        if !self.present { return None; }
        let mut bytes = [0; 16];
        let real_uuid = {
            let lock = NodeLock::uninterruptible();
            !lock.state().is_null() && unsafe {
                nv_rs_rmapi_gpu_uuid(lock.state().cast(), self.gpu_id, bytes.as_mut_ptr()) == 1
            }
        };
        real_uuid.then_some(bytes)
    }
}

fn text(text: &CStr) -> *const c_char {
    text.as_ptr().cast()
}

unsafe fn print_uuid(file: *mut b::seq_file, uuid: [u8; 16]) {
    let [a, b, c, d, e, f, g, h, i, j, k, l, m, n, o, p] = uuid.map(u32::from);
    unsafe {
        b::seq_printf(
            file,
            text(c"GPU UUID: \t GPU-%02x%02x%02x%02x-%02x%02x-%02x%02x-%02x%02x-%02x%02x%02x%02x%02x%02x\n"),
            a, b, c, d, e, f, g, h, i, j, k, l, m, n, o, p,
        );
    }
}

#[no_mangle]
unsafe extern "C" fn nv_rs_proc_gpu_info_show(file: *mut b::seq_file, _: *mut c_void) -> i32 {
    unsafe {
        let node = (*file).private.cast::<GpuNode>();
        let data = Snapshot::read(node);
        b::seq_printf(file, text(c"Model: \t\t NVIDIA GPU (0x%04x)\n"), data.device);
        b::seq_printf(file, text(c"IRQ:   \t\t %u\n"), data.irq);
        if let Some(uuid) = data.uuid() {
            print_uuid(file, uuid);
        } else {
            __seq_puts(file, text(c"GPU UUID: \t GPU-????????-????-????-????-????????????\n"));
        }
        __seq_puts(file, text(c"Video BIOS: \t ??.??.??.??.??\n"));
        let bus = if data.platform { c"Platform" } else if data.pcie { c"PCIe" } else { c"PCI" };
        b::seq_printf(file, text(c"Bus Type: \t %s\n"), text(bus));
        b::seq_printf(file, text(c"DMA Size: \t %u bits\n"), data.dma_mask.count_ones());
        b::seq_printf(file, text(c"DMA Mask: \t 0x%llx\n"), data.dma_mask);
        let location = if node.is_null() { text(c"unknown") } else { data.bdf.as_ptr().cast() };
        b::seq_printf(file, text(c"Bus Location: \t %s\n"), location);
        b::seq_printf(file, text(c"Device Minor: \t %d\n"), data.minor);
        __seq_puts(file, text(c"GPU Excluded:\t No\n"));
        let irq = if nv_rs_live_pci_irq() { c"Enabled" } else { c"Disabled" };
        b::seq_printf(file, text(c"Live PCI IRQ: \t %s\n"), text(irq));
        let rate = match data.rate {
            1 => c"half",
            2 => c"full",
            _ => c"unknown",
        };
        b::seq_printf(file, text(c"Tensor FP32-Acc Rate: \t %s\n"), text(rate));
    }
    0
}

#[cfg(nv_rs_unified)]
unsafe fn show_tgp(file: *mut b::seq_file, node: *mut GpuNode) {
    use crate::nv_rs_core::gpu::nvpcf::*;
    let publication = {
        let _guard = DeviceLock::lock();
        if node.is_null() { TgpPublication::default() } else { unsafe { (*node).tgp } }
    };
    // The parameter mutex must never nest inside the per-device spinlock.
    let config = crate::gpu_owner_native::params::overrides::tgp_snapshot();
    let TgpPublication { state, applied_mw: active, last_status: status, gen_id,
        target_mw: target, failclosed_epoch, rollback_owned } = publication;
    macro_rules! emit {
        ($fmt:expr $(, $value:expr)*) => {{
            unsafe { b::seq_printf(file, text($fmt) $(, $value)*); }
        }};
    }
    emit!(c"Laptop TGP Override:        ");
    if state == LAPTOP_TGP_STATUS_RESTORE_PENDING && status != 0 {
        emit!(c"Restore Pending (status 0x%x)", status);
    } else if state == LAPTOP_TGP_STATUS_RESTORE_PENDING
        || (rollback_owned && failclosed_epoch != config.failclosed_epoch) {
        emit!(c"Restore Pending");
    } else if !config.allow_override {
        emit!(c"Disabled");
    } else if !matches!(state, LAPTOP_TGP_STATUS_UNSET | LAPTOP_TGP_STATUS_NON_MOBILE)
        && gen_id != config.gen_id {
        if config.raw_target_mw == 0 { emit!(c"Pending (Default)"); }
        else { emit!(c"Pending (%u mW target)", config.raw_target_mw); }
    } else {
        match state {
            LAPTOP_TGP_STATUS_NON_MOBILE => emit!(c"Not Supported (Non-Mobile GPU)"),
            LAPTOP_TGP_STATUS_DEFAULT => emit!(c"Armed (Default)"),
            LAPTOP_TGP_STATUS_APPLIED => emit!(c"Applied (%u mW, target %u mW)", active, target),
            LAPTOP_TGP_STATUS_DC_INACTIVE => emit!(c"Inactive (On Battery / Fail-Closed)"),
            LAPTOP_TGP_STATUS_YIELDED => emit!(c"Yielded (External Limit, target %u mW)", target),
            LAPTOP_TGP_STATUS_UNSUPPORTED => {
                emit!(c"Not Supported");
                match (status, active) {
                    (0, 0) => {}
                    (0, _) => emit!(c" (active %u mW)", active),
                    (_, 0) => emit!(c" (status 0x%x)", status),
                    _ => emit!(c" (status 0x%x, active %u mW)", status, active),
                }
            }
            LAPTOP_TGP_STATUS_NOT_APPLIED | LAPTOP_TGP_STATUS_PENDING => {
                if state == LAPTOP_TGP_STATUS_PENDING {
                    emit!(c"Pending (");
                    if status == 0 { emit!(c"%u mW target", target); }
                    else { emit!(c"last status 0x%x, target %u mW", status, target); }
                } else {
                    emit!(c"Not Applied (");
                    if status != 0 { emit!(c"status 0x%x, ", status); }
                    emit!(c"target %u mW", target);
                }
                if active != 0 { emit!(c", active %u mW", active); }
                emit!(c")");
            }
            _ if config.raw_target_mw == 0 => emit!(c"Armed (Default)"),
            _ => emit!(c"Armed (%u mW target)", config.raw_target_mw),
        }
    }
    emit!(c"\n");
}

// SAFETY: procfs pins the registered node during the show callback. Take
// a snapshot before formatting so no driver locks nest under seq_file I/O.
#[cfg(nv_rs_unified)]
unsafe extern "C" fn memory_show(file: *mut b::seq_file, _: *mut c_void) -> i32 {
    unsafe {
        let report = {
            let _lock = NodeLock::uninterruptible();
            let gpu = {
                let _device = DeviceLock::lock();
                (*file).private.cast::<GpuNode>().as_ref()
                    .filter(|node| node.live).map(|node| node.gpu_id)
            };
            let pid = (*kernel::task::Task::current_raw()).tgid as u32;
            gpu.filter(|&id| id != 0).and_then(|id| crate::rmapi_node::memory_report(id, pid))
        };
        let Some(report) = report else {
            __seq_puts(file, text(c"# unavailable\n"));
            return 0;
        };
        b::seq_printf(file, text(c"Total:           %10llu kB\n"), report.total >> 10);
        b::seq_printf(file, text(c"Free:            %10llu kB\n"), report.free >> 10);
        b::seq_printf(file, text(c"LargestFree:     %10llu kB\n"), report.largest_free >> 10);
        if report.stay_known {
            let bytes = report.stay[0];
            b::seq_printf(file, text(c"Movable:         %10llu kB\n"), bytes >> 10);
        } else {
            __seq_puts(file, text(c"Movable:            unknown\n"));
        }
        b::seq_printf(file, text(c"MoveMaxRequest:  %10llu kB\n"), report.move_max >> 10);
        if report.stay_known && report.move_max != 0 {
            // Index zero is Movable, followed by the Stay discriminants in order.
            let reasons = [
                c"StaysRequested:", c"StaysPageKind:", c"StaysCpuMapped:", c"StaysOtherUser:",
                c"StaysUnmapped:", c"StaysMapping:", c"StaysDriver:", c"StaysSpaceShared:",
                c"StaysTooLarge:", c"StaysLibrary:", c"StaysInUse:",
            ];
            for (why, bytes) in reasons.iter().zip(report.stay.iter().skip(1)) {
                b::seq_printf(file, text(c"%-17s%10llu kB\n"), text(why), *bytes >> 10);
            }
        }
        0
    }
}

#[no_mangle]
unsafe extern "C" fn nv_rs_proc_gpu_power_show(file: *mut b::seq_file, _: *mut c_void) -> i32 {
    unsafe {
        let node = (*file).private.cast::<GpuNode>();
        let (mode, transitions, idle_seconds, cap_mw) = if node.is_null() {
            (0, 0, 0, 0)
        } else {
            (
                (*node).idle_pstate_mode.load(Ordering::Relaxed),
                (*node).idle_pstate_transitions.load(Ordering::Relaxed),
                (*node).idle_pstate_total_secs.load(Ordering::Relaxed),
                (*node).power_cap_mw.load(Ordering::Relaxed),
            )
        };
        let governor = if !nv_rs_idle_pstate() {
            c"disabled"
        } else if mode == 1 {
            c"low-power"
        } else {
            c"active"
        };
        #[cfg(nv_rs_unified)]
        let enabled = !node.is_null() && (*node).rtd3.load(Ordering::Acquire);
        #[cfg(not(nv_rs_unified))]
        let enabled = false;
        __seq_puts(file, text(if enabled {
            c"Runtime D3 status:          Enabled (coarse-grained)\nVideo Memory:               Active\n"
        } else {
            c"Runtime D3 status:          Not supported\nVideo Memory:               Active\n"
        }));
        b::seq_printf(file, text(c"Idle P-State Governor:      %s\n"), text(governor));
        b::seq_printf(file, text(c"Idle P-State Transitions:   %lld\n"), transitions);
        b::seq_printf(file, text(c"Idle P-State Total Seconds: %lld\n"), idle_seconds);
        #[cfg(nv_rs_unified)]
        show_tgp(file, node);
        if cap_mw > 0 {
            let milliwatts = cap_mw as u64;
            b::seq_printf(file, text(c"Power Limit Override:       %llu.%03llu W (%lld mW)\n\n"),
                milliwatts / 1000, milliwatts % 1000, cap_mw);
        } else {
            __seq_puts(file, text(c"Power Limit Override:       Default\n\n"));
        }
        __seq_puts(file, text(c"GPU Hardware Support:\n Video Memory Self Refresh: Supported\n Video Memory Off:          Supported\n"));
    }
    0
}

#[no_mangle]
unsafe extern "C" fn nv_rs_proc_gpu_registry_show(file: *mut b::seq_file, _: *mut c_void) -> i32 {
    use crate::gpu_owner_native::params::{
        nv_rs_disable_cuda_p2,
        nv_rs_unlock_nvenc_sessions,
    };
    #[cfg(nv_rs_unified)]
    let (gpc_offset, mem_offset) = {
        let (_, clocks) = crate::gpu_owner_native::params::overrides::clock_targets(None);
        (clocks.gpc_offset_mhz, clocks.mem_offset_mhz)
    };
    // EDU has no GSP clock override worker.
    #[cfg(not(nv_rs_unified))]
    let (gpc_offset, mem_offset) = (0i32, 0i32);
    unsafe {
        b::seq_printf(
            file,
            text(c"RuntimeEngines=%u\nLivePciIrq=%u\nDynBar1P2P=%u\nUnlockAdaTensor=%u\nUnlockNvencSessions=%u\nDisableCudaP2=%u\nGpcClkOffsetMhz=%d\nMemClkOffsetMhz=%d\nDisableEcc=%u\nUnprivProfiling=%u\nIdlePstate=%u\nIdlePstateDelayS=%u\nIdlePstateGpcKhz=%u\n"),
            u32::from(nv_rs_runtime_engines()), u32::from(nv_rs_live_pci_irq()),
            u32::from(nv_rs_dyn_bar1_p2p()), u32::from(nv_rs_unlock_ada_tensor()),
            u32::from(nv_rs_unlock_nvenc_sessions()), u32::from(nv_rs_disable_cuda_p2()),
            gpc_offset, mem_offset,
            u32::from(nv_rs_disable_ecc()), u32::from(nv_rs_unpriv_profiling()),
            u32::from(nv_rs_idle_pstate()), nv_rs_idle_pstate_delay_s(), nv_rs_idle_pstate_gpc_khz(),
        );
    }
    0
}

// Linux owns the proc entry storage. The root is published before PCI
// registration and removed after all GPU entries are deregistered.
pub(super) fn owns_root() -> bool {
    // SAFETY: the proc tree is allocated before PCI registration, removed after PCI unregister.
    unsafe { !ptr::read_volatile(&raw const ROOT).is_null() }
}

static mut ROOT: *mut b::proc_dir_entry = ptr::null_mut();
static mut GPUS: *mut b::proc_dir_entry = ptr::null_mut();
static mut CAPS: *mut b::proc_dir_entry = ptr::null_mut();

#[allow(improper_ctypes)]
unsafe extern "C" {
    static nv_rs_rmapi_gsp_abi: u32;
    fn kern_path(path: *const c_char, flags: u32, result: *mut b::path) -> i32;
    fn proc_mkdir(name: *const c_char, parent: *mut b::proc_dir_entry) -> *mut b::proc_dir_entry;
    fn proc_remove(entry: *mut b::proc_dir_entry);
    fn proc_create(
        name: *const c_char, mode: b::umode_t, parent: *mut b::proc_dir_entry, ops: *const c_void,
    ) -> *mut b::proc_dir_entry;
    fn proc_create_single_data(
        name: *const c_char, mode: b::umode_t, parent: *mut b::proc_dir_entry,
        show: unsafe extern "C" fn(*mut b::seq_file, *mut c_void) -> i32,
        data: *mut c_void,
    ) -> *mut b::proc_dir_entry;
    fn nv_rs_rmapi_proc_info_init(parent: *mut b::proc_dir_entry);
    fn nv_rs_rmapi_caps_init(parent: *mut b::proc_dir_entry) -> *mut b::proc_dir_entry;
    fn nv_rs_rmapi_caps_exit();
    #[cfg(not(nv_rs_unified))]
    fn nv_rs_rmapi_get_driver_version(out: *mut u8, size: usize) -> usize;
}

pub(crate) fn active_driver_version() -> [u8; 64] {
    let mut version = [0u8; 64];
    let len = {
        let lock = NodeLock::uninterruptible();
        if lock.state().is_null() { 0 } else {
            #[cfg(nv_rs_unified)]
            { crate::rmapi_node::copy_active_version(&mut version) }
            #[cfg(not(nv_rs_unified))]
            unsafe { nv_rs_rmapi_get_driver_version(version.as_mut_ptr(), version.len()) }
        }
    };
    if len == 0 || version[0] == 0 {
        // The profile is fixed during initialization, before publishing procfs.
        let selected = unsafe { ptr::read(&raw const super::rmapi_kernel_init::PROFILE_VERSION) };
        // Fixed copy sizes keep the fallback inline in the kernel object.
        if selected[0] != 0 {
            version[..selected.len()].copy_from_slice(&selected);
            version[selected.len()] = 0;
        } else if unsafe { ptr::read_volatile(&raw const nv_rs_rmapi_gsp_abi) } == 580 {
            version[..11].copy_from_slice(b"580.178.04\0");
        } else {
            version[..10].copy_from_slice(b"620.73.04\0");
        }
    }
    version[63] = 0;
    version
}

unsafe extern "C" fn version_show(file: *mut b::seq_file, _: *mut c_void) -> i32 {
    let version = active_driver_version();
    unsafe {
        b::seq_printf(
            file,
            text(c"NVRM version: NVIDIA UNIX Open Kernel Module for x86_64  %s  Release Build  (nvdriver clean-room Rust)\n"),
            version.as_ptr().cast::<c_char>(),
        );
        let compiler = env!("NV_RS_KERNEL_COMPILER").as_bytes();
        b::seq_printf(file, text(c"GCC version:  %.*s\n"), compiler.len() as i32, compiler.as_ptr());
    }
    0
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_proc_init() {
    unsafe {
        if !nv_rs_runtime_engines() {
            return;
        }
        const LOOKUP_FOLLOW: u32 = 1;
        let mut existing = mem::MaybeUninit::<b::path>::uninit();
        if kern_path(text(c"/proc/driver/nvidia"), LOOKUP_FOLLOW, existing.as_mut_ptr()) == 0 {
            b::path_put(existing.as_ptr());
            b::_printk(text(c"\x016nvidia_rs: /proc/driver/nvidia already exists; skipping procfs tree\n"));
            return;
        }
        let root = proc_mkdir(text(c"driver/nvidia"), ptr::null_mut());
        if root.is_null() {
            return;
        }
        ptr::write(&raw mut ROOT, root);
        nv_rs_rmapi_proc_info_init(root);
        proc_create_single_data(text(c"version"), 0o444, root, version_show, ptr::null_mut());
        proc_create(text(c"gpu-prio"), 0o666, root, (&raw const super::rmapi_proc_prio::OPS).cast());
        ptr::write(&raw mut GPUS, proc_mkdir(text(c"gpus"), root));
        ptr::write(&raw mut CAPS, nv_rs_rmapi_caps_init(root));
    }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_proc_exit() {
    unsafe {
        let root = ptr::replace(&raw mut ROOT, ptr::null_mut());
        if !root.is_null() {
            proc_remove(root);
            ptr::write(&raw mut GPUS, ptr::null_mut());
            ptr::write(&raw mut CAPS, ptr::null_mut());
        }
        nv_rs_rmapi_caps_exit();
    }
}

pub(super) unsafe fn nv_rs_rmapi_proc_gpu_register(
    node: *mut GpuNode, domain: u32, bus: u8, slot: u8, function: u8,
) {
    unsafe {
        let gpus = ptr::read(&raw const GPUS);
        if !gpus.is_null() {
            let bdf = (&raw mut (*node).bdf).cast();
            b::snprintf(bdf, 32, text(c"%04x:%02x:%02x.%u"), domain, u32::from(bus), u32::from(slot), u32::from(function));
            let entry = proc_mkdir(bdf, gpus);
            (*node).proc_dir = entry;
            if !entry.is_null() {
                let data = node.cast();
                proc_create_single_data(text(c"information"), 0o444, entry, nv_rs_proc_gpu_info_show, data);
                proc_create_single_data(text(c"power"), 0o444, entry, nv_rs_proc_gpu_power_show, data);
                #[cfg(nv_rs_unified)]
                proc_create_single_data(text(c"memory"), 0o444, entry, memory_show, data);
                proc_create_single_data(text(c"registry"), 0o444, entry, nv_rs_proc_gpu_registry_show, data);
            }
        }
        // The GPU capabilities tree is independent of the information tree.
        let caps = ptr::read(&raw const CAPS);
        if !caps.is_null() {
            let mut name = [0u8; 16];
            b::snprintf(name.as_mut_ptr().cast(), name.len(), text(c"gpu%d"), (*node).minor_index);
            let entry = proc_mkdir(name.as_ptr().cast(), caps);
            (*node).caps_dir = entry;
            if !entry.is_null() {
                proc_mkdir(text(c"mig"), entry);
            }
        }
    }
}
