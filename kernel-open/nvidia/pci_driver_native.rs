// SPDX-License-Identifier: MIT

//! Linux PCI admission, probe lifetime, power management, and AER callbacks.

use core::{
    ffi::{c_void, CStr},
    mem::{size_of, MaybeUninit},
    ptr,
};
use kernel::{bindings, ffi::c_char, module_param::KernelParam, static_lock_class, types::Opaque};

#[cfg(nv_rs_unified)]
use crate::{dmabuf_native::vram as dmabuf, rmapi_ioctl_native::rmapi_bar1_dynamic as bar1};

#[cfg(nv_rs_unified)]
fn drain_deadline() -> usize {
    // SAFETY: jiffies is a live kernel counter. Both waits share one deadline.
    unsafe {
        ptr::read_volatile(&raw const bindings::jiffies)
            .wrapping_add(bindings::__msecs_to_jiffies(10_000)) as usize
    }
}

const ENODEV: i32 = -(bindings::ENODEV as i32);

struct SharedWait(Opaque<bindings::wait_queue_head>);
unsafe impl Sync for SharedWait {}
static AER_BOOT_WAIT: SharedWait = SharedWait(Opaque::uninit());

#[unsafe(no_mangle)]
pub(crate) extern "C" fn nv_rs_pci_notify_boot_ended() {
    unsafe {
        bindings::__wake_up(
            AER_BOOT_WAIT.0.get(),
            bindings::TASK_INTERRUPTIBLE | bindings::TASK_UNINTERRUPTIBLE,
            0,
            ptr::null_mut(),
        );
    }
}

#[cfg(nv_rs_unified)]
use crate::{adapter_start::nv_rs_gpu_pm_verify_alive, gpu_owner_native::ProbeInfo};
#[cfg(not(nv_rs_unified))]
#[repr(C)]
struct ProbeInfo {
    vendor: u16,
    device: u16,
    subvendor: u16,
    subdevice: u16,
    boot0: u32,
    boot1: u32,
    boot42: u32,
}
const _: () = assert!(size_of::<ProbeInfo>() == 20);

type RegisterRead = unsafe extern "C" fn(*mut c_void, u64, *mut u32) -> i32;
type Release = unsafe extern "C" fn(*mut c_void);

#[cfg(nv_rs_unified)]
type VramRemoval = crate::dmabuf_vram_abi::Removal;
#[cfg(not(nv_rs_unified))]
#[repr(C)]
struct VramRemoval {
    device: *mut bindings::pci_dev,
    next: *mut VramRemoval,
}

unsafe extern "C" {
    fn nv_rs_vram_export_remove(device: *mut bindings::pci_dev, removal: *mut VramRemoval);
    fn nv_rs_vram_export_remove_done(removal: *mut VramRemoval);
    fn nv_rs_gpu_is_diagnostic_only(storage: *const c_void) -> bool;
    fn nv_rs_pci_admitted(
        class: u8,
        subclass: u32,
        vendor: u16,
        device: u16,
        subvendor: u16,
        subdevice: u16,
        named: bool,
    ) -> bool;
    #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
    fn nv_rs_pci_init_retained();


    fn nv_rs_pci_read32(lease: *mut c_void, offset: u64, value: *mut u32) -> i32;











    fn nv_rs_gpu_owner_runtime_stop(owner: *mut c_void);
    fn nv_rs_gpu_owner_runtime_stop_bounded(owner: *mut c_void, timeout_ms: u32) -> bool;
    fn nv_rs_gpu_owner_set_aer_recovering(owner: *mut c_void, recovering: bool);
    fn nv_rs_gpu_owner_trylock_diagnostic_open(owner: *mut c_void) -> bool;
    fn nv_rs_gpu_owner_unlock_diagnostic_open(owner: *mut c_void);
    fn nv_rs_gpu_owner_wait_diagnostic_open(owner: *mut c_void, timeout_ms: u32) -> bool;
    fn nv_rs_gpu_pm_quarantine_state(gpu_id: u32) -> u32;
    fn nv_rs_gpu_pm_retry_retained_cleanup(gpu_id: u32) -> i32;
    fn nv_rs_gpu_pm_mark_suspend_teardown_skipped(gpu_id: u32);
    #[cfg(not(nv_rs_unified))]
    fn nv_rs_gpu_pm_verify_alive(gpu: *mut c_void) -> i32;
    fn nv_rs_pci_revoke_bus_master_for_suspend(lease: *mut c_void);
    fn nv_rs_pci_is_suspend_dma_revoked(lease: *mut c_void) -> bool;
    fn nv_rs_pci_clear_suspend_dma_revoked(lease: *mut c_void) -> bool;
    fn nv_rs_pci_bus_master(lease: *mut c_void, enable: bool) -> i32;
    fn nv_rs_rmapi_engine_events_later();



    fn nv_rs_rmapi_node_gpu_add(dev: *mut c_void, boot0: u32) -> i32;
    fn nv_rs_rmapi_node_gpu_reader(
        dev: *mut c_void,
        read: RegisterRead,
        release: Release,
        cookie: *mut c_void,
    ) -> i32;
    fn nv_rs_rmapi_node_gpu_runtime(dev: *mut c_void, owner: *mut c_void) -> i32;
    #[cfg(not(nv_rs_unified))]
    fn nv_rs_rmapi_node_gpu_remove(dev: *mut c_void);
    fn nv_rs_hwmon_register_dev(dev: *mut c_void, gpu_id: u32) -> i32;
    fn nv_rs_hwmon_unregister_dev(dev: *mut c_void);
}

static mut PCI_TARGET: *const c_char = c"*".as_ptr().cast();

#[used(compiler)]
#[link_section = "__param"]
static TARGET_PARAM: KernelParam = KernelParam::new(bindings::kernel_param {
    name: c"pci_target".as_ptr().cast(),
    mod_: &raw mut bindings::__this_module,
    ops: &raw const bindings::param_ops_charp,
    perm: 0o400,
    level: -1,
    flags: 0,
    __bindgen_anon_1: bindings::kernel_param__bindgen_ty_1 {
        arg: (&raw mut PCI_TARGET).cast(),
    },
});

macro_rules! modinfo {
    ($id:ident, $entry:literal) => {
        #[used(compiler)]
        #[link_section = ".modinfo"]
        static $id: [u8; concat!($entry, "\0").len()] =
            unsafe { *concat!($entry, "\0").as_bytes().as_ptr().cast() };
    };
}

modinfo!(TARGET_TYPE, "parmtype=pci_target:charp");
modinfo!(TARGET_DESC, "parm=pci_target:Explicit BDF (or comma-separated BDF list, or * [default]) for ownership/bring-up; empty acquires no GPUs");

struct Device(*mut bindings::pci_dev);

impl Device {
    fn dev(&self) -> *mut bindings::device {
        unsafe { &raw mut (*self.0).dev }
    }

    fn owner(&self) -> *mut c_void {
        unsafe { bindings::dev_get_drvdata(self.dev()) }
    }

    fn gpu_id(&self) -> u32 {
        let owner = self.owner();
        if owner.is_null() { return 0; }
        let lease = unsafe { nv_rs_gpu_owner_pci_get(owner.cast()) };
        if lease.is_null() { return 0; }
        let id = unsafe { nv_rs_pci_gpu_id(lease) };
        unsafe { nv_rs_pci_put(lease) };
        id
    }

    fn targeted(&self) -> bool {
        let name = unsafe { bindings::dev_name(self.dev()) };
        // The load-time parameter is immutable once PCI registration starts.
        let target = unsafe { PCI_TARGET };
        if target.is_null() || name.is_null() {
            return false;
        }
        let target = unsafe { CStr::from_ptr(target.cast()) }.to_bytes();
        let name = unsafe { CStr::from_ptr(name.cast()) }.to_bytes();
        if target.is_empty() {
            return false;
        }
        target == b"*"
            || target.split(|byte| *byte == b',').any(|bdf| {
                bdf.len() == name.len()
                    && unsafe {
                        bindings::strncmp(bdf.as_ptr().cast(), name.as_ptr().cast(), name.len())
                    } == 0
            })
    }

    fn probe_info(&self) -> ProbeInfo {
        let dev = self.0;
        unsafe {
            ProbeInfo {
                vendor: (*dev).vendor,
                device: (*dev).device,
                subvendor: (*dev).subsystem_vendor,
                subdevice: (*dev).subsystem_device,
                boot0: 0,
                boot1: 0,
                boot42: 0,
            }
        }
    }
}

// Only the lease that still belongs to probe is marked removed on failure.
// Successful owner creation transfers it to the GPU owner.
struct ProbeLease(*mut c_void);

impl ProbeLease {
    fn open(dev: &Device) -> Result<Self, i32> {
        let mut lease = ptr::null_mut();
        let error = unsafe { nv_rs_pci_open(dev.0.cast(), &mut lease) };
        status(error)?;
        Ok(Self(lease))
    }

    fn read(&self, offset: u64) -> Result<u32, i32> {
        let mut value = 0;
        status(unsafe { nv_rs_pci_read32(self.0, offset, &mut value) })?;
        Ok(value)
    }

    fn create_owner(self, info: &ProbeInfo) -> Result<(*mut c_void, *mut c_void), i32> {
        let mut owner = ptr::null_mut();
        // SAFETY: this probe holds the live lease and the output slot.
        if let Err(error) = status(unsafe { nv_rs_gpu_owner_create(self.0, info, &mut owner) }) {
            kernel::pr_warn!(
                "nvdriver: GPU {:04x}:{:04x} (subsystem {:04x}:{:04x}, boot0 0x{:08x}) not bound: error {}\n",
                info.vendor, info.device, info.subvendor, info.subdevice, info.boot0, error
            );
            return Err(error);
        }
        let lease = self.0;
        core::mem::forget(self);
        Ok((owner.cast(), lease))
    }
}

impl Drop for ProbeLease {
    fn drop(&mut self) {
        unsafe {
            nv_rs_pci_mark_removed(self.0);
            nv_rs_pci_put(self.0);
        }
    }
}

fn status(error: i32) -> Result<(), i32> {
    if error == 0 {
        Ok(())
    } else {
        Err(error)
    }
}

unsafe extern "C" fn rmapi_read(cookie: *mut c_void, offset: u64, value: *mut u32) -> i32 {
    unsafe { nv_rs_pci_read32(cookie, offset, value) }
}

unsafe extern "C" fn rmapi_put(cookie: *mut c_void) {
    unsafe { nv_rs_pci_put(cookie) };
}

fn probe_device(dev: &Device) -> Result<(), i32> {
    #[cfg(nv_rs_unified)]
    if crate::retained_native::blocked(dev.dev()) { return Err(ENODEV); }
    if !dev.targeted() {
        return Err(ENODEV);
    }
    let mut info = dev.probe_info();
    let class = unsafe { (*dev.0).class };
    let subclass = (class >> 8) & 0xff;
    if !unsafe {
        nv_rs_pci_admitted(
            (class >> 16) as u8,
            subclass,
            info.vendor,
            info.device,
            info.subvendor,
            info.subdevice,
            CStr::from_ptr(PCI_TARGET.cast()).to_bytes() != b"*",
        )
    } {
        unsafe {
            bindings::_dev_info(
                dev.dev(),
                c"nvdriver: pci_admitted rejected class=0x%02x subclass=0x%02x vendor=0x%04x device=0x%04x subsys=0x%04x:0x%04x\n".as_ptr().cast(),
                (class >> 16) & 0xff, subclass, u32::from(info.vendor),
                u32::from(info.device), u32::from(info.subvendor), u32::from(info.subdevice),
            );
        }
        return Err(ENODEV);
    }

    let lease = ProbeLease::open(dev)?;
    info.boot0 = lease.read(0)?;
    info.boot1 = lease.read(4)?;
    info.boot42 = lease.read(0xa00)?;
    if [info.boot0, info.boot42].into_iter().any(|v| v == u32::MAX || v >> 20 == 0xbad) {
        return Err(ENODEV);
    }
    #[cfg(nv_rs_unified)]
    dmabuf::register_block_pdev(dev.0)?;
    let (owner, lease) = lease.create_owner(&info).map_err(|error| {
        #[cfg(nv_rs_unified)]
        dmabuf::unregister_block_pdev(dev.0);
        error
    })?;
    #[cfg(CONFIG_PM)]
    unsafe { (*dev.dev()).power.driver_flags |= 1 << 1 };
    if unsafe { crate::acpi_power_native::register(dev.0, nv_rs_pci_gpu_id(lease)) } < 0 {
        unsafe { bindings::_dev_warn(dev.dev(), c"failed to register ACPI power notifier\n".as_ptr().cast()) };
    }
    #[cfg(nv_rs_unified)]
    if let Err(error) = unsafe { crate::pci_adapter_native::rtd3::register(dev.0, lease.cast()) } {
        unsafe { crate::acpi_power_native::unregister(dev.0); nv_rs_gpu_owner_remove(owner.cast()); dmabuf::unregister_block_pdev(dev.0); }
        return Err(error);
    }
    let error = unsafe { nv_rs_gpu_owner_register_open(owner.cast()) };
    if error != 0 {
        #[cfg(nv_rs_unified)]
        crate::pci_adapter_native::rtd3::retire(dev.0);
        unsafe { crate::acpi_power_native::unregister(dev.0) };
        unsafe { nv_rs_gpu_owner_remove(owner.cast()) };
        #[cfg(nv_rs_unified)]
        dmabuf::unregister_block_pdev(dev.0);
        return Err(error);
    }

    unsafe {
        bindings::dev_set_drvdata(dev.dev(), owner);
        #[cfg(nv_rs_unified)]
        crate::modeset_exports::note_gpu_probe(dev.0, nv_rs_pci_gpu_id(lease),
            (*owner.cast::<crate::gpu_owner_native::Owner>()).session_id());
        // GV100 first-open can reach worker readiness as soon as RM publishes.
        #[cfg(nv_rs_unified)]
        let early = binding::has_vram_publisher(info.vendor, info.device);
        #[cfg(not(nv_rs_unified))]
        let early = false;
        let mut hwmon = if early { nv_rs_hwmon_register_dev(dev.dev().cast(), nv_rs_pci_gpu_id(lease)) } else { 0 };
        #[cfg(nv_rs_unified)]
        let rc = crate::rmapi_ioctl_native::rmapi_pci_node::add_owned(dev.0, info.boot0, owner);
        #[cfg(not(nv_rs_unified))]
        let rc = nv_rs_rmapi_node_gpu_add(dev.0.cast(), info.boot0);
        if rc < 0 {
            bindings::_dev_warn(
                dev.dev(),
                c"not listed on the RM API control node (%d)\n"
                    .as_ptr()
                    .cast(),
                rc,
            );
        } else {
            #[cfg(nv_rs_unified)]
            (*owner.cast::<crate::gpu_owner_native::Owner>()).set_rm_minor(rc);
            // On success the RMAPI node owns its own PCI reference.
            if nv_rs_pci_get(lease)
                && nv_rs_rmapi_node_gpu_reader(dev.0.cast(), Some(rmapi_read), Some(rmapi_put), lease) != 0
            {
                nv_rs_pci_put(lease);
            }
            #[cfg(not(nv_rs_unified))]
            nv_rs_rmapi_node_gpu_runtime(dev.0.cast(), owner);
        }
        if !early { hwmon = nv_rs_hwmon_register_dev(dev.dev().cast(), nv_rs_pci_gpu_id(lease)); }
        #[cfg(nv_rs_unified)]
        if hwmon == 0 { crate::rmapi_node::nv_rs_rmapi_hwmon_registered(nv_rs_pci_gpu_id(lease)); }
        if hwmon < 0 {
            bindings::_dev_warn(
                dev.dev(),
                c"failed to register /sys/class/hwmon sensor node\n"
                    .as_ptr()
                    .cast(),
            );
        }
        #[cfg(nv_rs_unified)]
        crate::pci_adapter_native::rtd3::arm(dev.dev());
        bindings::_dev_info(
            dev.dev(),
            c"Rust PCI/DMA preparation complete; engine initialization and CUDA unavailable\n"
                .as_ptr()
                .cast(),
        );
    }
    Ok(())
}

unsafe extern "C" fn probe(pdev: *mut bindings::pci_dev, _: *const bindings::pci_device_id) -> i32 {
    // The GPU identifier omits the function, so a VF could alias its PF.
    // SAFETY: PCI core holds pdev alive throughout probe.
    if unsafe { (*pdev).is_virtfn() != 0 } {
        return -(bindings::ENODEV as i32);
    }
    probe_device(&Device(pdev)).err().unwrap_or(0)
}

unsafe extern "C" fn remove(pdev: *mut bindings::pci_dev) {
    let dev = Device(pdev);
    #[cfg(nv_rs_unified)]
    crate::entry_gate::open(dev.dev());
    let owner = dev.owner();
    if owner.is_null() {
        return;
    }
    unsafe {
        #[cfg(nv_rs_unified)]
        crate::pci_adapter_native::rtd3::disarm(dev.dev());
        crate::acpi_power_native::unregister(pdev);
        let mut removal = MaybeUninit::<VramRemoval>::uninit();
        nv_rs_vram_export_remove(pdev, removal.as_mut_ptr());
        nv_rs_hwmon_unregister_dev(dev.dev().cast());
        #[cfg(nv_rs_unified)]
        if crate::ga10x::asleep(dev.gpu_id()) {
            // Unpublish the image and expose the GPU to ordinary teardown.
            let _ = crate::ga10x::sleep_restore(dev.gpu_id(), false);
        }
        #[cfg(nv_rs_unified)]
        crate::ga10x::sleep_reserve(dev.gpu_id(), false);
        #[cfg(nv_rs_unified)]
        let unpublished = crate::rmapi_ioctl_native::rmapi_pci_node::remove_pci_node(pdev);
        #[cfg(not(nv_rs_unified))]
        nv_rs_rmapi_node_gpu_remove(pdev.cast());
        #[cfg(all(nv_rs_unified, not(nv_rs_edu_guest)))]
        {
            // A failed runtime join or firmware teardown leaves its ctxdmas live.
            // Record the verdict before dropping the PCI owner or returning memory.
            let binding = &*owner.cast::<crate::gpu_owner_native::Owner>();
            let gpu_id = dev.gpu_id();
            let stop = crate::gpu_owner_native::runtime::drain_before_remove(binding);
            let cleanup = crate::gsp_bringup::nv_rs_gpu_pm_suspend_cleanup(gpu_id, true);
            if !crate::modeset_exports::note_gpu_quiescence(gpu_id, binding.session_id(), stop == 0 && cleanup == 0) {
                bindings::_dev_warn(dev.dev(), c"modeset quiescence table full, GPU 0x%x\n".as_ptr().cast(), gpu_id);
            }
            let pci = crate::gpu_owner_native::nv_rs_gpu_owner_pci_get(owner.cast());
            if pci.is_null() || !crate::rmapi_node::defer_pci_dma_unmap(pci) {
                crate::rmapi_ioctl_native::rmapi_pci_node::unmap_device_dma(dev.dev());
            }
            if !pci.is_null() {
                crate::pci_adapter_native::nv_rs_pci_put(pci);
            }
        }
        #[cfg(nv_rs_unified)]
        crate::pci_adapter_native::rtd3::retire(pdev);
        #[cfg(nv_rs_unified)]
        {
            dmabuf::block_pdev_reason(pdev, dmabuf::BLOCK_ALL, false);
            dmabuf::unregister_block_pdev(pdev);
            (*owner.cast::<crate::gpu_owner_native::Owner>()).take_modeset_resume();
        }
        bindings::dev_set_drvdata(dev.dev(), ptr::null_mut());
        nv_rs_gpu_owner_remove(owner.cast());
        #[cfg(nv_rs_unified)]
        if let Some(gpu_id) = unpublished {
            // Without a minor, only owner removal joins the runtime worker.
            crate::rmapi_ioctl_native::rmapi_pci_node::release_unpublished_telemetry(gpu_id);
        }
        nv_rs_vram_export_remove_done(removal.as_mut_ptr());
    }
    // Both published and unpublished owners have joined their runtime.
    // Finish deferred pagemap teardown before sysfs unbind returns.
    #[cfg(nv_rs_unified)]
    crate::uvm_device_native::workers::flush_hmm_reclaim();
}

#[cfg(CONFIG_PM)]
mod power {
    use super::*;
    use core::mem::offset_of;

    const EIO: i32 = -(bindings::EIO as i32);
    const EAGAIN: i32 = -(bindings::EAGAIN as i32);
    const EBUSY: i32 = -(bindings::EBUSY as i32);
    const HIBERNATE: u32 = 0;
    const STANDBY: u32 = 1;
    const RESTART_RUNTIME: u32 = 1 << 1;
    const FROM_SYSTEM: u32 = 1 << 2;
    const QUARANTINE_NONE: u32 = 0;
    const QUARANTINE_BOOT_IN_PROGRESS: u32 = 3;
    const QUARANTINE_PERMANENT: u32 = 2;
    // Cast macros in linux/pci.h, which are not emitted by bindgen.
    const PCI_D0: bindings::pci_power_t = 0;
    const PCI_D3HOT: bindings::pci_power_t = 3;

    #[cfg(nv_rs_unified)]
    use crate::{gpu::nv_rs_gpu_pm_is_suspended, gpu_owner_native::runtime::nv_rs_gpu_owner_runtime_active};

    unsafe extern "C" {
        #[cfg(not(nv_rs_unified))]
        fn nv_rs_gpu_owner_runtime_active(owner: *mut c_void) -> bool;
        fn nv_rs_runtime_engines() -> bool;
        fn nv_rs_gpu_owner_runtime_start(owner: *mut c_void) -> i32;



fn nv_rs_gpu_pm_suspend_begin(
            gpu: *mut c_void,
            action: u32,
            runtime_active: bool,
            out_gpu_id: *mut u32,
        ) -> i32;
        fn nv_rs_gpu_pm_suspend_rollback(gpu: *mut c_void);
        fn nv_rs_gpu_pm_resume_begin(
            gpu: *mut c_void,
            flags: *mut u32,
            out_gpu_id: *mut u32,
        ) -> i32;
        fn nv_rs_gpu_pm_resume_finish(gpu: *mut c_void);
        fn nv_rs_gpu_pm_resume_fail(gpu: *mut c_void);
        fn nv_rs_gpu_pm_runtime_resume_begin(gpu: *mut c_void, flags: *mut u32) -> i32;
        fn nv_rs_gpu_pm_runtime_resume_finish(gpu: *mut c_void);
        fn nv_rs_gpu_pm_quarantine_state(gpu_id: u32) -> u32;
        fn nv_rs_gpu_pm_retry_retained_cleanup(gpu_id: u32) -> i32;
        fn nv_rs_gpu_pm_suspend_cleanup(gpu_id: u32, removing: bool) -> i32;
        fn nv_rs_gpu_pm_mark_suspend_teardown_skipped(gpu_id: u32);
        fn nv_rs_gpu_pm_has_resume_failed(gpu: *mut c_void) -> bool;
        #[cfg(not(nv_rs_unified))]
        fn nv_rs_gpu_pm_is_suspended(gpu: *mut c_void) -> bool;
        fn nv_rs_gpu_pm_is_runtime_suspended(gpu: *mut c_void) -> bool;
        fn nv_rs_rmapi_engine_events_later();
        fn nv_rs_gpu_owner_trylock_diagnostic_open(owner: *mut c_void) -> bool;
        fn nv_rs_gpu_owner_unlock_diagnostic_open(owner: *mut c_void);
        fn nv_rs_gpu_owner_pci_get(owner: *mut c_void) -> *mut c_void;
        fn nv_rs_pci_gpu_id(lease: *mut c_void) -> u32;
        fn nv_rs_pci_advance_suspend_dma_gen(lease: *mut c_void);
        fn nv_rs_pci_revoke_bus_master_for_suspend(lease: *mut c_void);
        fn nv_rs_pci_clear_suspend_dma_revoked(lease: *mut c_void) -> bool;
        fn nv_rs_pci_is_suspend_dma_revoked(lease: *mut c_void) -> bool;
        fn nv_rs_pci_bus_master(lease: *mut c_void, enable: bool) -> i32;
        fn nv_rs_pci_save_state_master_disabled(pdev: *mut bindings::pci_dev) -> i32;
        fn nv_rs_pci_pm_runtime_err_schedule(
            lease: *mut c_void,
            can_retry: Option<unsafe extern "C" fn(*mut bindings::pci_dev) -> bool>,
        );
        fn nv_rs_pci_pm_runtime_err_flush(lease: *mut c_void);
        fn nv_rs_gpu_pm_runtime_suspend(gpu: *mut c_void, runtime_active: bool, parked: &core::sync::atomic::AtomicBool) -> i32;
        fn nv_rs_gpu_pm_runtime_resume(gpu: *mut c_void, flags: *mut u32) -> i32;
        fn nv_rs_modeset_notify_suspend(gpu_id: u32);
        fn nv_rs_modeset_notify_resume(gpu_id: u32);
        #[cfg(not(nv_rs_unified))]
        #[link_name = "nv_rs_rmapi_revoke_runtime_userd"]
        fn fixture_revoke_runtime_userd(gpu_id: u32, pm_lost: bool);
        #[cfg(not(nv_rs_unified))]
        #[link_name = "nv_rs_rmapi_runtime_userd_ready"]
        fn fixture_runtime_userd_ready(gpu_id: u32, verified_pm_resume: bool);
    }

    struct BoundGpu {
        pci: Device,
        owner: *mut c_void,
        state: *mut c_void,
    }

    impl BoundGpu {
        unsafe fn from_device(dev: *mut bindings::device) -> Option<Self> {
            // Linux invokes these dev_pm_ops on a PCI device with removal
            // serialized against the callback.
            let pdev = unsafe { dev.cast::<u8>().sub(offset_of!(bindings::pci_dev, dev)) };
            let pci = Device(pdev.cast());
            let owner = pci.owner();
            if owner.is_null() {
                return None;
            }
            let state = unsafe { nv_rs_gpu_owner_state(owner.cast()) };
            Some(Self { pci, owner, state })
        }

        fn runtime_active(&self) -> bool {
            unsafe { nv_rs_gpu_owner_runtime_active(self.owner.cast()) }
        }

        fn gpu_id(&self) -> u32 {
            let lease = unsafe { nv_rs_gpu_owner_pci_get(self.owner.cast()) };
            if lease.is_null() { return 0; }
            let id = unsafe { nv_rs_pci_gpu_id(lease) };
            unsafe { nv_rs_pci_put(lease) };
            id
        }

        fn power_down(&self, runtime: bool) -> i32 {
            unsafe {
                bindings::pci_clear_master(self.pci.0);
                let error = nv_rs_pci_save_state_master_disabled(self.pci.0);
                bindings::pci_disable_device(self.pci.0);
                if error != 0 { return error; }
                if runtime {
                    // PCI core chooses D3hot or D3cold from the platform policy.
                    (*self.pci.0).set_state_saved(0);
                    return 0;
                }
                bindings::pci_set_power_state(self.pci.0, PCI_D3HOT)
            }
        }

        fn rollback_power(&self, disable_device: bool) {
            unsafe {
                bindings::pci_clear_master(self.pci.0);
                let _ = nv_rs_pci_save_state_master_disabled(self.pci.0);
                if disable_device { bindings::pci_disable_device(self.pci.0) };
                let _ = bindings::pci_set_power_state(self.pci.0, PCI_D3HOT);
            }
        }

        fn restore_pci(&self, gpu_id: u32) -> Result<bool, ResumeError> {
            let quarantine = unsafe { nv_rs_gpu_pm_quarantine_state(gpu_id) };
            if quarantine == QUARANTINE_PERMANENT {
                unsafe { nv_rs_gpu_pm_retry_retained_cleanup(gpu_id) };
                self.rollback_power(false);
                return Err(ResumeError::Quarantine);
            }
            if quarantine == QUARANTINE_BOOT_IN_PROGRESS {
                self.rollback_power(false);
                return Err(ResumeError::Quarantine);
            }
            unsafe {
                bindings::pci_set_power_state(self.pci.0, PCI_D0);
                bindings::pci_restore_state(self.pci.0);
                if let Err(error) = status(bindings::pci_enable_device_mem(self.pci.0)) {
                    self.rollback_power(false);
                    return Err(ResumeError::Enable(error));
                }
                bindings::pci_clear_master(self.pci.0);
                if let Err(error) = status(nv_rs_gpu_pm_verify_alive(self.state.cast())) {
                    self.rollback_power(true);
                    return Err(ResumeError::Presence(error));
                }
                if nv_rs_gpu_pm_quarantine_state(gpu_id) != QUARANTINE_NONE {
                    self.rollback_power(true);
                    return Err(ResumeError::Quarantine);
                }
                let lease = nv_rs_gpu_owner_pci_get(self.owner.cast());
                if lease.is_null() {
                    self.rollback_power(true);
                    return Err(ResumeError::Lease);
                }
                if nv_rs_pci_is_suspend_dma_revoked(lease)
                    && !nv_rs_gpu_owner_runtime_stop_bounded(self.owner.cast(), 0) {
                    nv_rs_pci_put(lease);
                    self.rollback_power(true);
                    return Err(ResumeError::Worker);
                }
                if nv_rs_gpu_pm_quarantine_state(gpu_id) != QUARANTINE_NONE {
                    nv_rs_pci_put(lease);
                    self.rollback_power(true);
                    return Err(ResumeError::Quarantine);
                }
                // Diagnostic devices must stay isolated even after resume.
                if super::nv_rs_gpu_is_diagnostic_only(self.state.cast()) {
                    nv_rs_pci_put(lease);
                    return Ok(false);
                }
                let was_revoked = nv_rs_pci_clear_suspend_dma_revoked(lease);
                let error = nv_rs_pci_bus_master(lease, true);
                if error != 0 {
                    if was_revoked { nv_rs_pci_revoke_bus_master_for_suspend(lease) };
                    nv_rs_pci_put(lease);
                    self.rollback_power(true);
                    return Err(ResumeError::BusMaster(error));
                }
                nv_rs_pci_put(lease);
                Ok(was_revoked)
            }
        }

        fn restart_runtime(&self, flags: u32, was_revoked: bool) -> Result<(), ResumeError> {
            if flags & RESTART_RUNTIME == 0 || !unsafe { nv_rs_runtime_engines() } {
                return Ok(());
            }
            let rc = unsafe {
                let lease = nv_rs_gpu_owner_pci_get(self.owner.cast());
                if !lease.is_null() {
                    nv_rs_pci_pm_resume_enter(lease);
                }
                let rc = nv_rs_gpu_owner_runtime_start(self.owner.cast());
                if !lease.is_null() {
                    if rc != 0 && was_revoked { nv_rs_pci_revoke_bus_master_for_suspend(lease) };
                    nv_rs_pci_pm_resume_leave(lease);
                    nv_rs_pci_put(lease);
                }
                rc
            };
            status(rc).map_err(ResumeError::Runtime)
        }
    }

    enum ResumeError {
        Enable(i32),
        Presence(i32),
        Runtime(i32),
        Quarantine,
        Lease,
        Worker,
        BusMaster(i32),
    }

    impl ResumeError {
        fn log(self, dev: *mut bindings::device) {
            let (message, error) = match self {
                Self::Enable(error) => (c"pci_enable_device_mem failed on PM resume (%d)\n", error),
                Self::Presence(error) => (
                    c"GPU BAR0 PMC_BOOT_0 verification failed on PM resume (%d)\n",
                    error,
                ),
                Self::Runtime(error) => {
                    (c"runtime engine bring-up failed on PM resume (%d)\n", error)
                },
                Self::Quarantine => (c"PM resume refused DMA-quarantined GPU (%d)\n", EIO),
                Self::Lease => (c"PM resume missing PCI lease (%d)\n", EIO),
                Self::Worker => (c"PM resume has active runtime worker (%d)\n", EBUSY),
                Self::BusMaster(error) => (c"PM resume could not restore Bus Master (%d)\n", error),
            };
            unsafe { bindings::_dev_err(dev, message.as_ptr().cast(), error) };
        }
    }

    unsafe extern "C" fn runtime_can_retry(pdev: *mut bindings::pci_dev) -> bool {
        if pdev.is_null() { return false; }
        let dev = Device(pdev);
        if unsafe { nv_rs_gpu_pm_quarantine_state(dev.gpu_id()) } == QUARANTINE_PERMANENT { return false; }
        let Some(gpu) = (unsafe { BoundGpu::from_device(dev.dev()) }) else { return false; };
        unsafe { nv_rs_gpu_pm_is_runtime_suspended(gpu.state.cast()) || nv_rs_gpu_pm_is_suspended(gpu.state.cast()) }
    }

    fn flush_runtime_error(gpu: &BoundGpu) {
        let lease = unsafe { nv_rs_gpu_owner_pci_get(gpu.owner.cast()) };
        if !lease.is_null() {
            unsafe { nv_rs_pci_pm_runtime_err_flush(lease); nv_rs_pci_put(lease) };
        }
    }

    fn schedule_runtime_error(gpu: &BoundGpu, gpu_id: u32) {
        if unsafe { nv_rs_gpu_pm_quarantine_state(gpu_id) } == QUARANTINE_PERMANENT { return; }
        let lease = unsafe { nv_rs_gpu_owner_pci_get(gpu.owner.cast()) };
        if !lease.is_null() {
            unsafe { nv_rs_pci_pm_runtime_err_schedule(lease, Some(runtime_can_retry)); nv_rs_pci_put(lease) };
        }
    }

    fn reconcile_runtime_status(dev: *mut bindings::device, suspended: bool) {
        unsafe {
            bindings::__pm_runtime_disable(dev, true);
            let status = if suspended { bindings::rpm_status_RPM_SUSPENDED } else { bindings::rpm_status_RPM_ACTIVE };
            let _ = bindings::__pm_runtime_set_status(dev, status as u32);
            bindings::pm_runtime_enable(dev);
        }
    }

    #[cfg(nv_rs_unified)]
    fn prepare_peer_suspend(gpu: &BoundGpu, gpu_id: u32, lost: bool) -> Result<(), i32> {
        // SAFETY: the PM callback pins the device and its owner across both drains.
        unsafe {
            if lost {
                if bar1::revoke_runtime_userd(gpu_id, true) != 0 {
                    let lease = nv_rs_gpu_owner_pci_get(gpu.owner.cast());
                    if !lease.is_null() {
                        nv_rs_pci_revoke_bus_master_for_suspend(lease);
                        nv_rs_pci_put(lease);
                    }
                    nv_rs_gpu_pm_mark_suspend_teardown_skipped(gpu_id);
                    return Err(EBUSY);
                }
                return Ok(());
            }
            let pdev = gpu.pci.0;
            let deadline = drain_deadline();
            let generation = dmabuf::block_pdev_pm(pdev);
            let (pm_gen, sequence) = bar1::pm_bar1_begin(gpu_id);
            if bar1::revoke_runtime_userd_bounded(gpu_id, false, deadline) != 0
                || dmabuf::quiesce_pdev_bounded(pdev, deadline, false).is_err()
                || dmabuf::commit_pdev_suspend_bounded(pdev, deadline).is_err() {
                dmabuf::restore_pdev_bounded(pdev, deadline, generation);
                bar1::rollback_pm_bar1_bounded(gpu_id, deadline, gpu.runtime_active(), pm_gen, sequence);
                return Err(EBUSY);
            }
            bar1::commit_pm_bar1_suspend(gpu_id);
            Ok(())
        }
    }

    fn verified_ready(gpu_id: u32) {
        #[cfg(nv_rs_unified)]
        bar1::runtime_userd_ready(gpu_id, true);
        #[cfg(not(nv_rs_unified))]
        unsafe { fixture_runtime_userd_ready(gpu_id, true) };
    }

    fn prepare_system_suspend(gpu: &BoundGpu, action: u32) -> Result<(), i32> {
        let mut gpu_id = 0;
        let decision = unsafe {
            nv_rs_gpu_pm_suspend_begin(gpu.state.cast(), action, gpu.runtime_active(), &mut gpu_id)
        };
        if decision < 0 {
            return Err(EIO);
        }
        if decision == 0 {
            crate::gsp_bringup::nv_rs_gpu_pm_forget_heap_zero(gpu_id);
            if action == STANDBY {
                if unsafe { nv_rs_pci_save_state_master_disabled(gpu.pci.0) } != 0 { return Err(EIO) }
            }
            return Ok(());
        }

        let diagnostic_locked = unsafe { nv_rs_gpu_owner_trylock_diagnostic_open(gpu.owner.cast()) };
        if !diagnostic_locked && unsafe { nv_rs_gpu_pm_verify_alive(gpu.state.cast()) } == 0 {
            unsafe { nv_rs_gpu_pm_suspend_rollback(gpu.state.cast()) };
            return Err(EBUSY);
        }
        unsafe {
            nv_rs_modeset_notify_suspend(gpu_id);
            let lost = !diagnostic_locked || nv_rs_gpu_pm_verify_alive(gpu.state.cast()) != 0;
            #[cfg(nv_rs_unified)]
            if let Err(error) = prepare_peer_suspend(gpu, gpu_id, lost) {
                nv_rs_gpu_pm_suspend_rollback(gpu.state.cast());
                #[cfg(CONFIG_PM_SLEEP)]
                {
                    (*gpu.owner.cast::<crate::gpu_owner_native::Owner>()).queue_modeset_resume();
                    sleep_work::schedule_resume();
                }
                if diagnostic_locked { nv_rs_gpu_owner_unlock_diagnostic_open(gpu.owner.cast()) };
                return Err(error);
            }
            #[cfg(not(nv_rs_unified))]
            fixture_revoke_runtime_userd(gpu_id, lost);
            if lost {
                bindings::_dev_warn(
                    gpu.pci.dev(),
                    c"GPU appears lost during PM suspend; skipping engine teardown\n"
                        .as_ptr()
                        .cast(),
                );
                let lease = nv_rs_gpu_owner_pci_get(gpu.owner.cast());
                if !lease.is_null() {
                    nv_rs_pci_revoke_bus_master_for_suspend(lease);
                    nv_rs_pci_put(lease);
                }
                nv_rs_gpu_pm_mark_suspend_teardown_skipped(gpu_id);
                if !nv_rs_gpu_owner_runtime_stop_bounded(gpu.owner.cast(), 10000) {
                    bindings::_dev_warn(gpu.pci.dev(), c"runtime worker did not retire during lost-GPU PM suspend\n".as_ptr().cast());
                }
            } else {
                // Only a committed, healthy full shutdown discards the
                // display firmware session. Its FE still runs here.
                #[cfg(nv_rs_unified)]
                bar1::suspend_display(gpu_id);
                nv_rs_gpu_owner_runtime_stop(gpu.owner.cast());
                let _ = nv_rs_gpu_pm_suspend_cleanup(gpu_id, false);
                let lease = nv_rs_gpu_owner_pci_get(gpu.owner.cast());
                if !lease.is_null() {
                    nv_rs_pci_advance_suspend_dma_gen(lease);
                    nv_rs_pci_put(lease);
                }
            }
            if diagnostic_locked { nv_rs_gpu_owner_unlock_diagnostic_open(gpu.owner.cast()) };
        }
        status(gpu.power_down(false))
    }

    // PM_SUSPEND_ON during hibernation, PM_SUSPEND_TO_IDLE == 1.
    #[cfg(nv_rs_unified)]
    fn suspend_target() -> i32 {
        #[cfg(CONFIG_SUSPEND)]
        {
            unsafe extern "C" { static pm_suspend_target_state: i32; }
            // SAFETY: Linux keeps the target stable throughout the PM callbacks.
            unsafe { ptr::read_volatile(&raw const pm_suspend_target_state) }
        }
        #[cfg(not(CONFIG_SUSPEND))]
        0
    }

    #[cfg(nv_rs_unified)]
    fn running(gpu: &BoundGpu) -> bool {
        // SAFETY: PCI holds the bound GPU through the PM callback.
        !unsafe { nv_rs_gpu_pm_is_suspended(gpu.state.cast()) }
            && gpu.runtime_active() && !crate::ga10x::asleep(gpu.gpu_id())
    }

    #[cfg(nv_rs_unified)]
    fn session_alive(gpu: &BoundGpu) -> bool {
        // Check GSP first. The non-GSP runtime holds the operation mutex
        // until shutdown, so verifying BAR0 first could deadlock the suspend.
        crate::ga10x::gsp_alive(gpu.gpu_id())
            // SAFETY: the owner holds the GPU state during this callback.
            && unsafe { nv_rs_gpu_pm_verify_alive(gpu.state.cast()) == 0 }
    }

    // The Linux power supply core treats desktops without an AC adapter
    // device as supplied. Without it, only explicit mode 2 keeps the GPU on.
    #[cfg(nv_rs_unified)]
    fn system_supplied() -> bool {
        #[cfg(any(CONFIG_POWER_SUPPLY, CONFIG_POWER_SUPPLY_MODULE))]
        {
            unsafe extern "C" {
                fn power_supply_is_system_supplied() -> i32;
            }
            // SAFETY: this PM callback is sleepable.
            unsafe { power_supply_is_system_supplied() > 0 }
        }
        #[cfg(not(any(CONFIG_POWER_SUPPLY, CONFIG_POWER_SUPPLY_MODULE)))]
        false
    }

    #[cfg(nv_rs_unified)]
    fn stays_on(gpu: &BoundGpu) -> bool {
        let keep = crate::gpu_owner_native::params::s2idle_keep_gpu();
        keep != 0 && suspend_target() == 1 && running(gpu)
            && (keep == 2 || (system_supplied() && crate::uvm_device_native::gpu_in_use(gpu.gpu_id())))
            && session_alive(gpu)
    }

    #[cfg(nv_rs_unified)]
    fn save_config(gpu: &BoundGpu, preflight: bool) -> i32 {
        // SAFETY: Linux serializes these PM phases. PCI sets state_saved
        // before the fallible part. A failed or speculative save must not
        // replay MSI state under a running GPU.
        unsafe {
            let rc = bindings::pci_save_state(gpu.pci.0);
            if preflight || rc != 0 { (*gpu.pci.0).set_state_saved(0); }
            rc
        }
    }

    #[cfg(nv_rs_unified)]
    unsafe extern "C" fn suspend_noirq(dev: *mut bindings::device) -> i32 {
        // SAFETY: PCI retains this device until the noirq phase completes.
        unsafe { BoundGpu::from_device(dev) }.filter(running)
            .map_or(0, |gpu| save_config(&gpu, false))
    }

    #[cfg(nv_rs_unified)]
    unsafe extern "C" fn resume_noirq(dev: *mut bindings::device) -> i32 {
        // SAFETY: PCI retains this device until the noirq phase completes.
        if let Some(gpu) = unsafe { BoundGpu::from_device(dev) }.filter(running) {
            // SAFETY: suppress PCI config replay only for the GPU that stayed on.
            unsafe { (*gpu.pci.0).set_state_saved(0) };
        }
        0
    }

    #[cfg(nv_rs_unified)]
    fn can_save(gpu: &BoundGpu) -> bool {
        use crate::gpu_owner_native::params::{sleep_save_vram, SleepSave};
        let save = sleep_save_vram();
        save != SleepSave::Off
            && !crate::dmabuf_native::any_live()
            && running(gpu)
            && (save == SleepSave::All || crate::uvm_device_native::gpu_in_use(gpu.gpu_id()))
            && session_alive(gpu)
            && crate::ga10x::sleep_supported(gpu.gpu_id())
    }

    #[cfg(nv_rs_unified)]
    fn save_session(gpu: &BoundGpu, hibernate: bool) -> bool {
        if !can_save(gpu) { return false; }
        let id = gpu.gpu_id();
        // SAFETY: the gate is drained, the bound owner remains live.
        unsafe { nv_rs_modeset_notify_suspend(id) };
        if let Err(error) = crate::ga10x::sleep_save(id, hibernate) {
            // SAFETY: balance the notification before normal teardown or rollback.
            unsafe { nv_rs_modeset_notify_resume(id) };
            kernel::pr_warn!("video memory save failed ({}), falling back to teardown\n", error);
            return false;
        }
        true
    }

    #[cfg(nv_rs_unified)]
    fn restore_saved(gpu: &BoundGpu) -> i32 {
        let id = gpu.gpu_id();
        if crate::ga10x::sleep_restore(id, true) == Ok(true) {
            // SAFETY: the restored GPU's modeset state is still registered.
            unsafe { nv_rs_modeset_notify_resume(id) };
            return 0;
        }
        kernel::pr_err!("saved GPU state lost, restarting without its programs\n");
        flush_runtime_error(gpu);
        if prepare_system_suspend(gpu, STANDBY).is_err() { return EIO; }
        resume_system(gpu)
    }

    #[cfg(nv_rs_unified)]
    fn resume_saved(gpu: &BoundGpu) -> i32 {
        if let Err(error) = gpu.restore_pci(gpu.gpu_id()) {
            error.log(gpu.pci.dev());
            return EIO; // Leave the session asleep for the second try in complete().
        }
        let rc = restore_saved(gpu);
        if rc == 0 { crate::entry_gate::open(gpu.pci.dev()); }
        rc
    }

    #[cfg(nv_rs_unified)]
    static IMAGE_MADE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

    // This is the second try, before user tasks can wait on the gate.
    #[cfg(nv_rs_unified)]
    fn resume_last(gpu: &BoundGpu) {
        let id = gpu.gpu_id();
        if resume_saved(gpu) != 0 && crate::ga10x::asleep(id) {
            kernel::pr_err!("GPU did not power on, discarding the image and scheduling recovery\n");
            crate::ga10x::sleep_discard(id);
            crate::rmapi_ioctl_native::fail_user_mappings(id);
            restart_later();
        }
    }

    #[cfg(nv_rs_unified)]
    unsafe extern "C" fn complete(dev: *mut bindings::device) {
        // SAFETY: PM still owns the device and user tasks are frozen.
        let Some(gpu) = (unsafe { BoundGpu::from_device(dev) }) else { return };
        if crate::ga10x::asleep(gpu.gpu_id()) {
            // Leave the GPU off and the gate closed while writing the snapshot.
            if IMAGE_MADE.load(core::sync::atomic::Ordering::Acquire) { return; }
            resume_last(&gpu);
        }
        crate::entry_gate::open(dev);
    }

    #[cfg(nv_rs_unified)]
    fn restart_blocked(gpu: &BoundGpu, wait: bool) -> bool {
        if crate::ga10x::sleep_end(gpu.gpu_id()) { return true; }
        // SAFETY: the caller holds the device lock and owner through this wait.
        if wait && !unsafe { nv_rs_gpu_owner_wait_diagnostic_open(gpu.owner.cast(), 5000) } {
            return false;
        }
        if crate::entry_gate::close(gpu.pci.dev()).is_err() { return false; }
        flush_runtime_error(gpu);
        if prepare_system_suspend(gpu, STANDBY).is_err() { return false; }
        if resume_system(gpu) != 0 {
            kernel::pr_err!("GPU did not restart after sleep\n");
        }
        true
    }

    #[cfg(nv_rs_unified)]
    fn restart_asleep(gpu: &BoundGpu) -> bool {
        if let Err(error) = gpu.restore_pci(gpu.gpu_id()) {
            error.log(gpu.pci.dev());
            return false;
        }
        if crate::entry_gate::close(gpu.pci.dev()).is_err() {
            gpu.rollback_power(true);
            return false;
        }
        restore_saved(gpu) == 0
    }

    #[cfg(all(nv_rs_unified, CONFIG_PM_SLEEP))]
    use sleep_work::restart_later;
    #[cfg(all(nv_rs_unified, not(CONFIG_PM_SLEEP)))]
    fn restart_later() {}

    #[cfg(all(nv_rs_unified, CONFIG_PM_SLEEP))]
    mod sleep_work {
        use super::*;
        use kernel::bindings as b;

        // SAFETY: these objects are initialized in register() before publication.
        static mut RESUME: b::work_struct = unsafe { MaybeUninit::zeroed().assume_init() };

        static STOPPING: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(true);
        static SCHEDULERS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

        // Unregistration must wait out publishers before cancel_work_sync.
        // SeqCst orders admission against the stop flag in both directions.
        fn schedule(action: impl FnOnce()) {
            use core::sync::atomic::Ordering::SeqCst;
            SCHEDULERS.fetch_add(1, SeqCst);
            if !STOPPING.load(SeqCst) { action(); }
            SCHEDULERS.fetch_sub(1, SeqCst);
        }

        pub(super) fn schedule_resume() {
            // SAFETY: initialized with the notifier and joined on unregister.
            schedule(|| unsafe {
                b::queue_work_on(b::wq_misc_consts_WORK_CPU_UNBOUND as i32,
                    b::system_freezable_wq, &raw mut RESUME);
            });
        }

        unsafe extern "C" fn resume_one(dev: *mut b::device, _: *mut c_void) -> i32 {
            // SAFETY: driver_for_each_device pins dev. Consume the flag under
            // the device lock, but notify KMS only after releasing that lock.
            unsafe {
                b::mutex_lock(&raw mut (*dev).mutex);
                let gpu_id = BoundGpu::from_device(dev).and_then(|gpu| {
                    (*gpu.owner.cast::<crate::gpu_owner_native::Owner>()).take_modeset_resume()
                        .then(|| gpu.gpu_id())
                });
                b::mutex_unlock(&raw mut (*dev).mutex);
                if let Some(id) = gpu_id { nv_rs_modeset_notify_resume(id); }
            }
            0
        }

        unsafe extern "C" fn resume_work(_: *mut b::work_struct) {
            // SAFETY: removal joins this worker before releasing the driver.
            unsafe { b::driver_for_each_device(&raw mut DRIVER.driver, ptr::null_mut(),
                ptr::null_mut(), Some(resume_one)) };
        }

        static mut RETRY: b::delayed_work = unsafe { MaybeUninit::zeroed().assume_init() };
        static mut NOTIFIER: b::notifier_block = b::notifier_block {
            notifier_call: Some(notify), next: ptr::null_mut(), priority: 0,
        };

        pub(super) fn restart_later() {
            // SAFETY: unregister() joins retries before removing the driver.
            schedule(|| unsafe {
                b::queue_delayed_work_on(b::wq_misc_consts_WORK_CPU_UNBOUND as i32,
                    b::system_freezable_wq, &raw mut RETRY, b::__msecs_to_jiffies(5000));
            });
        }

        // Only one GPU can reserve the system image. Visit CUDA users first.
        // Remember those actually visited, since a process may start or stop
        // using a GPU between passes. Additional GPUs go in the second pass.
        #[derive(Default)]
        struct Passes {
            second: bool,
            taken: usize,
            ids: [u32; 32],
        }

        impl Passes {
            fn turn(&mut self, id: u32) -> bool {
                if self.second {
                    return !self.ids[..self.taken].contains(&id);
                }
                if self.taken == self.ids.len() || !crate::uvm_device_native::gpu_in_use(id) {
                    return false;
                }
                self.ids[self.taken] = id;
                self.taken += 1;
                true
            }
        }

        enum Phase {
            Prepare(Passes),
            Post,
            Retry { blocked: bool },
        }

        unsafe extern "C" fn visit(dev: *mut b::device, data: *mut c_void) -> i32 {
            // SAFETY: driver_for_each_device holds a device reference and
            // passes the exclusive Phase borrow synchronously to each callback.
            let phase = unsafe { &mut *data.cast::<Phase>() };
            // SAFETY: with device_lock held removal cannot race owner access.
            unsafe { b::mutex_lock(&raw mut (*dev).mutex) };
            // SAFETY: the PCI device is still referenced and locked.
            if let Some(gpu) = unsafe { BoundGpu::from_device(dev) } {
                let id = gpu.gpu_id();
                match phase {
                    Phase::Prepare(passes) => {
                        use crate::gpu_owner_native::params::{sleep_save_vram, SleepSave};
                        if sleep_save_vram() == SleepSave::Off || !passes.turn(id) {
                            // Disabled, or handled on the other pass.
                        } else if can_save(&gpu) {
                            crate::ga10x::sleep_reserve(id, true);
                            if !crate::ga10x::sleep_quiesce(id) {
                                crate::ga10x::sleep_reserve(id, false);
                                kernel::pr_warn!("GPU did not idle before the suspend freeze\n");
                            }
                        } else if running(&gpu) {
                            kernel::pr_info!("sleep_save_vram: GPU {} skipped (dma-buf exports {}, CUDA user {}, supported {})\n",
                                id, crate::dmabuf_native::any_live(), crate::uvm_device_native::gpu_in_use(id),
                                crate::ga10x::sleep_supported(id));
                        }
                    }
                    Phase::Post => {
                        if crate::ga10x::asleep(id) {
                            if !IMAGE_MADE.load(core::sync::atomic::Ordering::Acquire) {
                                restart_later();
                            } else if resume_saved(&gpu) != 0 && crate::ga10x::asleep(id) {
                                // No restore callback ran after taking this snapshot.
                                resume_last(&gpu);
                            }
                        }
                        crate::ga10x::sleep_reserve(id, false);
                        if !crate::ga10x::asleep(id) && !restart_blocked(&gpu, true) {
                            restart_later();
                        }
                    }
                    Phase::Retry { blocked } => {
                        let ready = if crate::ga10x::asleep(id) {
                            restart_asleep(&gpu)
                        } else {
                            restart_blocked(&gpu, false)
                        };
                        *blocked |= !ready;
                    }
                }
            }
            if !matches!(phase, Phase::Prepare(_)) { crate::entry_gate::open(dev); }
            // SAFETY: paired with device_lock above.
            unsafe { b::mutex_unlock(&raw mut (*dev).mutex) };
            0
        }

        fn visit_devices(phase: &mut Phase) -> i32 {
            // SAFETY: DRIVER remains registered and the iterator does not
            // retain the pointer to the local phase after the call.
            unsafe {
                b::driver_for_each_device(&raw mut DRIVER.driver, ptr::null_mut(),
                    ptr::from_mut(phase).cast(), Some(visit))
            }
        }

        unsafe extern "C" fn retry(_: *mut b::work_struct) {
            let mut phase = Phase::Retry { blocked: false };
            if visit_devices(&mut phase) != 0 || matches!(phase, Phase::Retry { blocked: true }) {
                restart_later();
            }
        }

        unsafe extern "C" fn notify(_: *mut b::notifier_block, event: kernel::ffi::c_ulong, _: *mut c_void) -> i32 {
            let event = event as u32;
            if matches!(event, b::PM_SUSPEND_PREPARE | b::PM_HIBERNATION_PREPARE) {
                // SAFETY: RETRY was initialized before the notifier was registered.
                unsafe {
                    b::cancel_delayed_work_sync(&raw mut RETRY);
                    b::cancel_work_sync(&raw mut RESUME);
                }
            }
            let mut phase = match event {
                b::PM_SUSPEND_PREPARE | b::PM_HIBERNATION_PREPARE => Phase::Prepare(Passes::default()),
                b::PM_POST_HIBERNATION | b::PM_POST_SUSPEND => Phase::Post,
                _ => return 0, // NOTIFY_DONE
            };
            // notifier_from_errno() in linux/notifier.h.
            let mut rc = visit_devices(&mut phase);
            if rc == 0 {
                if let Phase::Prepare(passes) = &mut phase {
                    passes.second = true;
                    rc = visit_devices(&mut phase);
                }
            }
            IMAGE_MADE.store(false, core::sync::atomic::Ordering::Release);
            if matches!(phase, Phase::Post) { schedule_resume(); }
            if rc == 0 { 1 } else { 0x8000 | (1 - rc) }
        }

        pub(crate) unsafe fn register() -> i32 {
            let name = c"nv_rs_pm_restart".as_ptr().cast();
            // SAFETY: the PCI driver is registered, with module-lifetime
            // storage for the timer, work and notifier.
            unsafe {
                b::init_work_with_key(&raw mut RESUME, Some(resume_work), false,
                    c"nv_rs_pm_resume".as_ptr().cast(), static_lock_class!().as_ptr());
                b::init_work_with_key(&raw mut RETRY.work, Some(retry), false, name,
                    static_lock_class!().as_ptr());
                b::timer_init_key(&raw mut RETRY.timer, Some(b::delayed_work_timer_fn),
                    b::TIMER_IRQSAFE, name, static_lock_class!().as_ptr());
                let result = b::register_pm_notifier(&raw mut NOTIFIER);
                if result == 0 { STOPPING.store(false, core::sync::atomic::Ordering::SeqCst); }
                result
            }
        }

        pub(crate) unsafe fn unregister() {
            // SAFETY: called exactly once, before unregistering the driver.
            unsafe {
                STOPPING.store(true, core::sync::atomic::Ordering::SeqCst);
                b::unregister_pm_notifier(&raw mut NOTIFIER);
                while SCHEDULERS.load(core::sync::atomic::Ordering::SeqCst) != 0 { b::msleep(1); }
                b::cancel_delayed_work_sync(&raw mut RETRY);
                b::cancel_work_sync(&raw mut RESUME);
            }
        }
    }

    #[cfg(all(nv_rs_unified, CONFIG_PM_SLEEP))]
    pub(super) use sleep_work::{register, unregister};

    #[cfg(nv_rs_unified)]
    fn recover_idle_session(gpu: &BoundGpu) -> Result<(), i32> {
        // SAFETY: The device stays bound throughout resume. Do not recheck
        // the parameter or AC power here. Either can change while asleep.
        if !running(gpu) { return Ok(()); }
        if session_alive(gpu) {
            crate::ga10x::sleep_perf_boosts(gpu.gpu_id(), false);
        } else {
            kernel::pr_err!("GPU lost its session during suspend-to-idle\n");
            // The entry gate is still held. Run normal teardown exactly once,
            // without allowing another s2idle shortcut on the failed session.
            flush_runtime_error(gpu);
            prepare_system_suspend(gpu, STANDBY).map_err(|_| EIO)?;
        }
        Ok(())
    }

    fn suspend_system(dev: *mut bindings::device, action: u32) -> i32 {
        let Some(gpu) = (unsafe { BoundGpu::from_device(dev) }) else {
            return 0;
        };
        #[cfg(nv_rs_unified)]
        if let Err(error) = crate::entry_gate::close(dev) {
            return error;
        }
        flush_runtime_error(&gpu);
        #[cfg(nv_rs_unified)]
        {
            if crate::ga10x::asleep(gpu.gpu_id()) {
                // SAFETY: PCI still holds the powered-down device. Keep bus mastering off.
                if unsafe { nv_rs_pci_save_state_master_disabled(gpu.pci.0) } != 0 {
                    kernel::pr_warn!("could not save the PCI state of an unpowered GPU\n");
                }
                return 0;
            }
            if action == STANDBY && stays_on(&gpu) {
                kernel::pr_info!("GPU stays powered during suspend-to-idle\n");
                crate::ga10x::sleep_perf_boosts(gpu.gpu_id(), true);
                return 0;
            }
            if save_session(&gpu, action == HIBERNATE) {
                let error = gpu.power_down(false);
                if error != 0 { resume_saved(&gpu); }
                return error;
            }
        }
        if let Err(error) = prepare_system_suspend(&gpu, action) {
            if error != EBUSY { resume_system(&gpu); }
            #[cfg(nv_rs_unified)]
            crate::entry_gate::open(dev);
            return error;
        }
        0
    }

    fn resume_system(gpu: &BoundGpu) -> i32 {
        flush_runtime_error(gpu);
        let mut gpu_id = 0;
        let mut flags = 0;
        let decision = unsafe { nv_rs_gpu_pm_resume_begin(gpu.state.cast(), &mut flags, &mut gpu_id) };
        if decision < 0 {
            return EIO;
        }
        if decision == 0 {
            return 0;
        }

        let result = gpu.restore_pci(gpu_id).and_then(|was_revoked| {
            verified_ready(gpu_id);
            gpu.restart_runtime(flags, was_revoked)?;
            if was_revoked { unsafe { nv_rs_rmapi_engine_events_later() } };
            Ok(())
        });
        if let Err(error) = result {
            let runtime_error = matches!(error, ResumeError::Runtime(_));
            error.log(gpu.pci.dev());
            if runtime_error {
                #[cfg(nv_rs_unified)]
                bar1::block_pm_bar1_admission(gpu_id);
                gpu.rollback_power(true);
            }
            unsafe { nv_rs_gpu_pm_resume_fail(gpu.state.cast()) };
            if unsafe { nv_rs_gpu_pm_quarantine_state(gpu_id) } != QUARANTINE_PERMANENT {
                reconcile_runtime_status(gpu.pci.dev(), true);
            }
            return EIO;
        }
        unsafe {
            nv_rs_gpu_pm_resume_finish(gpu.state.cast());
            reconcile_runtime_status(gpu.pci.dev(), false);
            #[cfg(nv_rs_unified)]
            {
                bar1::resume_display(gpu_id);
                bar1::restore_bar1_suspend(gpu_id);
                dmabuf::restore_pdev(gpu.pci.0);
                (*gpu.owner.cast::<crate::gpu_owner_native::Owner>()).take_modeset_resume();
            }
            nv_rs_modeset_notify_resume(gpu_id);
        }
        0
    }

    unsafe extern "C" fn suspend(dev: *mut bindings::device) -> i32 {
        suspend_system(dev, STANDBY)
    }

    unsafe extern "C" fn freeze(dev: *mut bindings::device) -> i32 {
        suspend_system(dev, HIBERNATE)
    }

    unsafe extern "C" fn resume(dev: *mut bindings::device) -> i32 {
        resume_after_sleep(dev, STANDBY)
    }

    unsafe extern "C" fn restore(dev: *mut bindings::device) -> i32 {
        resume_after_sleep(dev, HIBERNATE)
    }

    fn resume_after_sleep(dev: *mut bindings::device, action: u32) -> i32 {
        // SAFETY: PCI retains the device for the entire PM callback.
        let bound = unsafe { BoundGpu::from_device(dev) };
        #[cfg(nv_rs_unified)]
        if let Some(gpu) = bound.as_ref().filter(|gpu| crate::ga10x::asleep(gpu.gpu_id())) {
            return resume_saved(gpu);
        }
        let result = bound.as_ref()
            .map_or(0, |gpu| {
                #[cfg(nv_rs_unified)]
                {
                    if action == STANDBY && recover_idle_session(gpu).is_err() {
                        return EIO;
                    }
                    // SAFETY: The bound device retains this state across S3/S4 resume.
                    // Failed suspend rollback calls resume_system directly and never rearms POST.
                    unsafe { crate::gpu::nv_rs_gpu_pm_system_slept(gpu.state.cast()) };
                }
                resume_system(gpu)
            });
        #[cfg(nv_rs_unified)]
        crate::entry_gate::open(dev);
        result
    }

    unsafe extern "C" fn thaw(dev: *mut bindings::device) -> i32 {
        #[cfg(nv_rs_unified)]
        {
            // SAFETY: PM still holds the device for this callback.
            if unsafe { BoundGpu::from_device(dev) }.is_some_and(|gpu| crate::ga10x::asleep(gpu.gpu_id())) {
                // The snapshot itself retains false. A canceled hibernation
                // gets no further resume callback before user tasks run.
                IMAGE_MADE.store(true, core::sync::atomic::Ordering::Release);
            } else {
                crate::entry_gate::open(dev);
            }
        }
        0
    }

    unsafe extern "C" fn noop(_: *mut bindings::device) -> i32 {
        0
    }

    unsafe extern "C" fn runtime_suspend(dev: *mut bindings::device) -> i32 {
        let Some(gpu) = (unsafe { BoundGpu::from_device(dev) }) else {
            return 0;
        };
        #[cfg(nv_rs_unified)]
        if crate::ga10x::asleep(gpu.gpu_id()) { return EBUSY; }
        if !unsafe { nv_rs_gpu_owner_trylock_diagnostic_open(gpu.owner.cast()) } { return EBUSY; }
        #[cfg(nv_rs_unified)]
        let parked = unsafe { crate::gpu_owner_native::pm_parked(&*gpu.owner.cast()) };
        #[cfg(not(nv_rs_unified))]
        let parked = &core::sync::atomic::AtomicBool::new(false);
        let decision = unsafe { nv_rs_gpu_pm_runtime_suspend(gpu.state.cast(), gpu.runtime_active(), parked) };
        let result = match decision {
            EAGAIN => EAGAIN,
            ..=-1 => EIO,
            1 => {
                let gpu_id = gpu.gpu_id();
                let lost = unsafe { nv_rs_gpu_pm_verify_alive(gpu.state.cast()) } != 0;
                unsafe {
                    #[cfg(nv_rs_unified)]
                    if let Err(error) = prepare_peer_suspend(&gpu, gpu_id, lost) {
                        nv_rs_gpu_pm_runtime_resume_finish(gpu.state.cast());
                        nv_rs_gpu_owner_unlock_diagnostic_open(gpu.owner.cast());
                        return error;
                    }
                    if lost {
                        #[cfg(not(nv_rs_unified))]
                        fixture_revoke_runtime_userd(gpu_id, true);
                        let lease = nv_rs_gpu_owner_pci_get(gpu.owner.cast());
                        if !lease.is_null() { nv_rs_pci_revoke_bus_master_for_suspend(lease); nv_rs_pci_put(lease) };
                        nv_rs_gpu_pm_mark_suspend_teardown_skipped(gpu_id);
                        let _ = nv_rs_gpu_owner_runtime_stop_bounded(gpu.owner.cast(), 10000);
                    } else {
                        nv_rs_gpu_owner_runtime_stop(gpu.owner.cast());
                        let _ = nv_rs_gpu_pm_suspend_cleanup(gpu_id, false);
                        let lease = nv_rs_gpu_owner_pci_get(gpu.owner.cast());
                        if !lease.is_null() { nv_rs_pci_advance_suspend_dma_gen(lease); nv_rs_pci_put(lease) };
                    }
                }
                gpu.power_down(true)
            }
            _ => 0,
        };
        unsafe { nv_rs_gpu_owner_unlock_diagnostic_open(gpu.owner.cast()) };
        if decision == 1 && result != 0 {
            return if unsafe { runtime_resume(dev) } == 0 { EBUSY } else { EIO };
        }
        result
    }

    unsafe extern "C" fn runtime_resume(dev: *mut bindings::device) -> i32 {
        let Some(gpu) = (unsafe { BoundGpu::from_device(dev) }) else {
            return 0;
        };
        let mut flags = 0;
        let gpu_id = gpu.gpu_id();
        if unsafe { nv_rs_gpu_pm_quarantine_state(gpu_id) } == QUARANTINE_PERMANENT {
            unsafe { nv_rs_gpu_pm_retry_retained_cleanup(gpu_id) };
            gpu.rollback_power(false);
            return EIO;
        }
        let decision = unsafe { nv_rs_gpu_pm_runtime_resume_begin(gpu.state.cast(), &mut flags) };
        if decision < 0 {
            return EIO;
        }
        if decision == 1 {
            let result = gpu.restore_pci(gpu_id).and_then(|was_revoked| {
                verified_ready(gpu_id);
                gpu.restart_runtime(flags, was_revoked)?;
                if was_revoked { unsafe { nv_rs_rmapi_engine_events_later() } };
                Ok(())
            });
            if let Err(error) = result {
                let runtime_error = matches!(error, ResumeError::Runtime(_));
                error.log(gpu.pci.dev());
                if runtime_error {
                    #[cfg(nv_rs_unified)]
                    bar1::block_pm_bar1_admission(gpu_id);
                    gpu.rollback_power(true);
                }
                schedule_runtime_error(&gpu, gpu_id);
                return EIO;
            }
            unsafe { nv_rs_gpu_pm_runtime_resume_finish(gpu.state.cast()) };
            #[cfg(nv_rs_unified)]
            {
                bar1::restore_bar1_suspend(gpu_id);
                dmabuf::restore_pdev(gpu.pci.0);
            }
            if flags & FROM_SYSTEM != 0 { unsafe { nv_rs_modeset_notify_resume(gpu_id) } };
        }
        0
    }

    unsafe extern "C" fn prepare(dev: *mut bindings::device) -> i32 {
        #[cfg(nv_rs_unified)]
        crate::entry_gate::prepare();
        let Some(gpu) = (unsafe { BoundGpu::from_device(dev) }) else { return 1; };
        #[cfg(nv_rs_unified)]
        {
            let keep = crate::gpu_owner_native::params::s2idle_keep_gpu();
            // With mode 1, AC can disappear before suspend. Only unconditional
            // s2idle retention guarantees the image will not be needed.
            if can_save(&gpu) && !(keep == 2 && suspend_target() == 1)
                && crate::ga10x::sleep_outgrown(gpu.gpu_id())
            {
                kernel::pr_warn!("sleep_save_vram: video memory grew beyond the reservation, retry sleep\n");
                return EBUSY;
            }
            if keep != 0 && running(&gpu) {
                if keep == 2 && suspend_target() > 1 && session_alive(&gpu) {
                    kernel::pr_warn!("s2idle_keep_gpu=2 requires suspend-to-idle, refusing deeper sleep\n");
                    return EBUSY;
                }
                let rc = save_config(&gpu, true);
                if rc != 0 { return rc; }
            }
        }
        // SAFETY: the device is bound until the prepare callback returns.
        if unsafe { nv_rs_gpu_pm_has_resume_failed(gpu.state.cast()) || nv_rs_gpu_pm_is_suspended(gpu.state.cast()) } { 0 } else { 1 }
    }

    pub(super) static PM_OPS: bindings::dev_pm_ops = bindings::dev_pm_ops {
        prepare: Some(prepare),
        #[cfg(nv_rs_unified)]
        complete: Some(complete),
        #[cfg(nv_rs_unified)]
        suspend_noirq: Some(suspend_noirq),
        #[cfg(nv_rs_unified)]
        resume_noirq: Some(resume_noirq),
        suspend: Some(suspend),
        resume: Some(resume),
        freeze: Some(freeze),
        thaw: Some(thaw),
        poweroff: Some(noop),
        restore: Some(restore),
        runtime_suspend: Some(runtime_suspend),
        runtime_resume: Some(runtime_resume),
        ..unsafe { MaybeUninit::zeroed().assume_init() }
    };
}

unsafe extern "C" fn shutdown(pdev: *mut bindings::pci_dev) {
    let device = Device(pdev);
    let owner = device.owner();
    unsafe {
        if !owner.is_null() {
            #[cfg(nv_rs_unified)]
            crate::modeset_ffi::nv_rs_modeset_unregister_gpu(device.gpu_id());
            nv_rs_gpu_owner_runtime_stop_bounded(owner.cast(), 3000);
        }
        // Quiesce DMA before kexec or reboot can hand off the PCI device.
        bindings::pci_clear_master(pdev);
        bindings::udelay(1);
    }
}

unsafe extern "C" fn aer_error_detected(
    pdev: *mut bindings::pci_dev,
    state: bindings::pci_channel_state_t,
) -> bindings::pci_ers_result_t {
    let dev = Device(pdev);
    let owner = dev.owner();
    #[cfg(nv_rs_unified)]
    let gpu_id = if owner.is_null() { 0 } else { dev.gpu_id() };
    let mut worker_stopped = true;
    unsafe {
        bindings::_dev_err(
            dev.dev(),
            c"nvidia_rs: PCIe AER error detected (state=%d)\n"
                .as_ptr()
                .cast(),
            state as i32,
        );
        bindings::pci_clear_master(pdev);
        if !owner.is_null() {
            #[cfg(nv_rs_unified)]
            (*owner.cast::<crate::gpu_owner_native::Owner>()).set_aer_drained(false);
            nv_rs_gpu_owner_set_aer_recovering(owner.cast(), true);
        }
        #[cfg(nv_rs_unified)]
        {
            dmabuf::block_pdev_reason(pdev, dmabuf::BLOCK_AER, true);
            if gpu_id != 0 { bar1::block_pm_bar1_admission(gpu_id); }
        }
        if !owner.is_null() {
            if nv_rs_gpu_owner_trylock_diagnostic_open(owner.cast()) {
                nv_rs_gpu_owner_unlock_diagnostic_open(owner.cast());
            } else {
                let lease = nv_rs_gpu_owner_pci_get(owner.cast());
                if !lease.is_null() {
                    nv_rs_pci_revoke_bus_master_for_suspend(lease);
                    nv_rs_pci_put(lease);
                }
                nv_rs_gpu_pm_mark_suspend_teardown_skipped(dev.gpu_id());
            }
            worker_stopped = nv_rs_gpu_owner_runtime_stop_bounded(owner.cast(), 10000);
            #[cfg(nv_rs_unified)]
            if !worker_stopped { (*owner.cast::<crate::gpu_owner_native::Owner>()).close_access(); }
        }
        bindings::pci_clear_master(pdev);
    }
    #[cfg(nv_rs_unified)]
    // SAFETY: PCI serializes all phases of this recovery with driver removal.
    unsafe {
        let disconnect = bindings::pci_ers_result_PCI_ERS_RESULT_DISCONNECT;
        if !worker_stopped || (gpu_id != 0 && bar1::runtime_retirement_pending(gpu_id)) {
            return aer_disconnect(pdev, gpu_id);
        }
        let deadline = drain_deadline();
        if state == bindings::pci_channel_io_perm_failure {
            if gpu_id != 0 && bar1::revoke_runtime_userd_bounded(gpu_id, true, deadline) != 0 {
                bar1::schedule_revoke_lost(gpu_id);
            }
            dmabuf::invalidate_pdev_nowait(pdev);
            return disconnect;
        }
        let failed = gpu_id != 0 && bar1::revoke_runtime_userd_bounded(gpu_id, false, deadline) != 0;
        let native = dmabuf::quiesce_pdev_bounded(pdev, deadline, false);
        if failed || native.is_err()
            || (gpu_id != 0 && bar1::commit_pm_bar1_suspend_bounded(gpu_id, deadline) != 0)
            || dmabuf::commit_pdev_suspend_bounded(pdev, deadline).is_err() {
            return aer_disconnect(pdev, gpu_id);
        }
        if let Some(owner) = owner.cast::<crate::gpu_owner_native::Owner>().as_ref() {
            owner.set_aer_drained(true);
        }
        bindings::pci_ers_result_PCI_ERS_RESULT_NEED_RESET
    }
    #[cfg(not(nv_rs_unified))]
    if state == bindings::pci_channel_io_perm_failure || !worker_stopped {
        bindings::pci_ers_result_PCI_ERS_RESULT_DISCONNECT
    } else {
        bindings::pci_ers_result_PCI_ERS_RESULT_NEED_RESET
    }
}

#[cfg(nv_rs_unified)]
unsafe fn aer_disconnect(pdev: *mut bindings::pci_dev, gpu_id: u32) -> bindings::pci_ers_result_t {
    if gpu_id != 0 { bar1::schedule_revoke_lost(gpu_id); }
    // SAFETY: the PCI callback holds the device until disconnect returns.
    dmabuf::invalidate_pdev_nowait(pdev);
    bindings::pci_ers_result_PCI_ERS_RESULT_DISCONNECT
}

fn wait_aer_boot(gpu_id: u32) -> bool {
    let queue = AER_BOOT_WAIT.0.get();
    let mut entry = MaybeUninit::<bindings::wait_queue_entry>::uninit();
    let entry = entry.as_mut_ptr();
    let mut remaining = unsafe { bindings::__msecs_to_jiffies(10000) } as kernel::ffi::c_long;
    unsafe {
        bindings::init_wait_entry(entry, 0);
        loop {
            bindings::prepare_to_wait_event(queue, entry, bindings::TASK_UNINTERRUPTIBLE as i32);
            if nv_rs_gpu_pm_quarantine_state(gpu_id) != 3 || remaining == 0 { break; }
            remaining = bindings::schedule_timeout(remaining);
        }
        bindings::finish_wait(queue, entry);
        nv_rs_gpu_pm_quarantine_state(gpu_id) != 3
    }
}

unsafe extern "C" fn aer_slot_reset(pdev: *mut bindings::pci_dev) -> bindings::pci_ers_result_t {
    let dev = Device(pdev);
    #[cfg(nv_rs_unified)]
    // SAFETY: this callback runs with driver data stable. No Bus Master
    // restoration is allowed without a successful drain for this AER.
    unsafe {
        if !dev.owner().cast::<crate::gpu_owner_native::Owner>().as_ref().is_some_and(|o| o.aer_drained() && !o.access_closed()) {
            bindings::pci_clear_master(pdev);
            return aer_disconnect(pdev, dev.gpu_id());
        }
    }
    let result = unsafe { reset_after_drain(pdev) };
    #[cfg(nv_rs_unified)]
    if result == bindings::pci_ers_result_PCI_ERS_RESULT_DISCONNECT {
        return unsafe { aer_disconnect(pdev, dev.gpu_id()) };
    } else {
        bar1::runtime_userd_ready(dev.gpu_id(), true);
    }
    result
}

unsafe fn reset_after_drain(pdev: *mut bindings::pci_dev) -> bindings::pci_ers_result_t {
    let dev = Device(pdev);
    let owner = dev.owner();
    let disconnect = bindings::pci_ers_result_PCI_ERS_RESULT_DISCONNECT;
    if owner.is_null() || !unsafe { nv_rs_gpu_owner_wait_diagnostic_open(owner.cast(), 10000) } {
        unsafe { bindings::pci_clear_master(pdev) };
        return disconnect;
    }
    let gpu_id = dev.gpu_id();
    let mut quarantine = unsafe { nv_rs_gpu_pm_quarantine_state(gpu_id) };
    if quarantine == 3 {
        unsafe { bindings::pci_clear_master(pdev) };
        if !wait_aer_boot(gpu_id) { return disconnect; }
        quarantine = unsafe { nv_rs_gpu_pm_quarantine_state(gpu_id) };
    }
    if quarantine == 2 {
        unsafe { bindings::pci_clear_master(pdev) };
        let mut command = 0u16;
        if unsafe { bindings::pci_read_config_word(pdev, bindings::PCI_COMMAND as i32, &mut command) } != 0
            || command == u16::MAX || command & bindings::PCI_COMMAND_MASTER as u16 != 0 {
            return disconnect;
        }
        unsafe { nv_rs_gpu_pm_retry_retained_cleanup(gpu_id) };
        return disconnect;
    }
    if unsafe { bindings::pci_enable_device_mem(pdev) } != 0 {
        unsafe { bindings::pci_clear_master(pdev) };
        return disconnect;
    }
    unsafe { bindings::pci_clear_master(pdev) };
    if unsafe { nv_rs_gpu_pm_quarantine_state(gpu_id) } != 0 {
        unsafe { bindings::pci_disable_device(pdev) };
        return disconnect;
    }
    let gpu = unsafe { nv_rs_gpu_owner_state(owner.cast()) };
    if unsafe { nv_rs_gpu_pm_verify_alive(gpu.cast()) } != 0 {
        unsafe { bindings::pci_clear_master(pdev); bindings::pci_disable_device(pdev) };
        return disconnect;
    }
    let lease = unsafe { nv_rs_gpu_owner_pci_get(owner.cast()) };
    if lease.is_null() {
        unsafe { bindings::pci_clear_master(pdev); bindings::pci_disable_device(pdev) };
        return disconnect;
    }
    let revoked = unsafe { nv_rs_pci_is_suspend_dma_revoked(lease) };
    #[cfg(nv_rs_unified)]
    let retiring = bar1::runtime_retirement_pending(gpu_id);
    #[cfg(not(nv_rs_unified))]
    let retiring = false;
    if revoked && (retiring || !unsafe { nv_rs_gpu_owner_runtime_stop_bounded(owner.cast(), 0) }
        || unsafe { nv_rs_gpu_pm_quarantine_state(gpu_id) } != 0) {
        unsafe { nv_rs_pci_put(lease); bindings::pci_clear_master(pdev); bindings::pci_disable_device(pdev) };
        return disconnect;
    }
    if unsafe { nv_rs_gpu_is_diagnostic_only(gpu.cast()) } {
        unsafe { nv_rs_pci_put(lease) };
        return bindings::pci_ers_result_PCI_ERS_RESULT_RECOVERED;
    }
    let was_revoked = if revoked { unsafe { nv_rs_pci_clear_suspend_dma_revoked(lease) } } else { false };
    #[cfg(nv_rs_unified)]
    // SAFETY: error_detected drained all DMA and the slot now verified alive.
    let error = unsafe { crate::pci_adapter_native::restore_bus_master(lease) };
    #[cfg(not(nv_rs_unified))]
    let error = unsafe { nv_rs_pci_bus_master(lease, true) };
    if error != 0 {
        unsafe {
            if was_revoked { nv_rs_pci_revoke_bus_master_for_suspend(lease) };
            nv_rs_pci_put(lease);
            bindings::pci_clear_master(pdev);
            bindings::pci_disable_device(pdev);
        }
        return disconnect;
    }
    unsafe { nv_rs_pci_put(lease) };
    if was_revoked { unsafe { nv_rs_rmapi_engine_events_later() } };
    bindings::pci_ers_result_PCI_ERS_RESULT_RECOVERED
}

unsafe extern "C" fn aer_resume(pdev: *mut bindings::pci_dev) {
    let dev = Device(pdev);
    let owner = dev.owner();
    unsafe {
        if !owner.is_null() {
            let stopped = nv_rs_gpu_owner_runtime_stop_bounded(owner.cast(), 10000);
            #[cfg(nv_rs_unified)]
            {
                let binding = &*owner.cast::<crate::gpu_owner_native::Owner>();
                if !stopped { binding.close_access(); }
                if binding.access_closed() {
                    bindings::pci_clear_master(pdev);
                    let _ = aer_disconnect(pdev, dev.gpu_id());
                    return;
                }
                dmabuf::restore_aer_pdev(pdev);
                let gpu_id = dev.gpu_id();
                if gpu_id != 0 { bar1::restore_bar1_suspend(gpu_id); }
                (*owner.cast::<crate::gpu_owner_native::Owner>()).set_aer_drained(false);
            }
            nv_rs_gpu_owner_set_aer_recovering(owner.cast(), false);
        } else {
            #[cfg(nv_rs_unified)]
            dmabuf::restore_aer_pdev(pdev);
        }
        bindings::_dev_info(
            dev.dev(),
            c"nvidia_rs: PCIe AER resume complete\n".as_ptr().cast(),
        );
    }
}

static AER_HANDLERS: bindings::pci_error_handlers = bindings::pci_error_handlers {
    error_detected: Some(aer_error_detected),
    slot_reset: Some(aer_slot_reset),
    resume: Some(aer_resume),
    ..unsafe { MaybeUninit::zeroed().assume_init() }
};

// Keep the PCI match table private so it does not generate autoload aliases.
static IDS: [bindings::pci_device_id; 2] = [
    bindings::pci_device_id {
        vendor: 0x10de,
        device: bindings::PCI_ANY_ID as u32,
        subvendor: bindings::PCI_ANY_ID as u32,
        subdevice: bindings::PCI_ANY_ID as u32,
        class: bindings::PCI_BASE_CLASS_DISPLAY << 16,
        class_mask: 0xff0000,
        ..unsafe { MaybeUninit::zeroed().assume_init() }
    },
    unsafe { MaybeUninit::zeroed().assume_init() },
];

#[cfg(nv_rs_unified)]
#[path = "pci_binding.rs"]
mod binding;

static mut DRIVER: bindings::pci_driver = bindings::pci_driver {
    #[cfg(nv_rs_unified)]
    groups: (&raw mut binding::DRIVERS).cast(),
    #[cfg(nv_rs_unified)]
    dev_groups: (&raw mut binding::DEVICES).cast(),
    name: c"nvidia_rs".as_ptr().cast(),
    id_table: IDS.as_ptr(),
    probe: Some(probe),
    remove: Some(remove),
    shutdown: Some(shutdown),
    err_handler: &raw const AER_HANDLERS,
    #[cfg(CONFIG_PM)]
    driver: bindings::device_driver {
        pm: &raw const power::PM_OPS,
        ..unsafe { MaybeUninit::zeroed().assume_init() }
    },
    ..unsafe { MaybeUninit::zeroed().assume_init() }
};

#[cfg(all(CONFIG_COMMON_CLK, CONFIG_RESET_CONTROLLER, CONFIG_PM))]
unsafe extern "C" {
    fn nv_rs_platform_driver_register() -> i32;
    fn nv_rs_platform_driver_unregister();
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_pci_driver_register() -> i32 {
    unsafe {
        bindings::__init_waitqueue_head(
            AER_BOOT_WAIT.0.get(),
            c"nv_rs_aer_boot_wait".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
    }
    #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
    unsafe { nv_rs_pci_init_retained() };
    let rc = unsafe { nv_rs_gpu_owner_queue_init() };
    if rc != 0 {
        return rc;
    }
    unsafe { crate::acpi_power_native::init() };
    #[cfg(nv_rs_unified)]
    unsafe { crate::retained_native::init(); crate::pci_adapter_native::rtd3::init(); };

    let rc = unsafe {
        bindings::__pci_register_driver(
            &raw mut DRIVER,
            &raw mut bindings::__this_module,
            c"nvidia_rs".as_ptr().cast(),
        )
    };
    if rc != 0 {
        unsafe { crate::acpi_power_native::exit() };
        unsafe { nv_rs_gpu_owner_queue_destroy() };
        return rc;
    }
    #[cfg(all(CONFIG_COMMON_CLK, CONFIG_RESET_CONTROLLER, CONFIG_PM))]
    unsafe {
        let rc = nv_rs_platform_driver_register();
        if rc != 0 {
            bindings::pci_unregister_driver(&raw mut DRIVER);
            crate::acpi_power_native::exit();
            nv_rs_gpu_owner_queue_destroy();
            return rc;
        }
    }
    #[cfg(nv_rs_unified)]
    unsafe {
        let rc = crate::retained_native::register(&raw mut DRIVER.driver);
        if rc != 0 {
            #[cfg(all(CONFIG_COMMON_CLK, CONFIG_RESET_CONTROLLER, CONFIG_PM))]
            nv_rs_platform_driver_unregister();
            bindings::pci_unregister_driver(&raw mut DRIVER);
            crate::acpi_power_native::exit();
            nv_rs_gpu_owner_queue_destroy();
            return rc;
        }
    }
    #[cfg(all(nv_rs_unified, CONFIG_PM_SLEEP))]
    // SAFETY: all device registration is complete. On failure unwind in reverse order.
    unsafe {
        let rc = power::register();
        if rc != 0 {
            crate::retained_native::unregister(&raw mut DRIVER.driver);
            #[cfg(all(CONFIG_COMMON_CLK, CONFIG_RESET_CONTROLLER, CONFIG_PM))]
            nv_rs_platform_driver_unregister();
            bindings::pci_unregister_driver(&raw mut DRIVER);
            crate::acpi_power_native::exit();
            nv_rs_gpu_owner_queue_destroy();
            return rc;
        }
    }
    0
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_pci_driver_unregister() {
    #[cfg(all(nv_rs_unified, CONFIG_PM_SLEEP))]
    // SAFETY: PCI and the PM notifier are registered through this point.
    unsafe { power::unregister() };
    #[cfg(all(nv_rs_unified, not(nv_rs_edu_guest)))]
    crate::uvm_device_native::workers::stop_backing_reclaim();
    unsafe {
        #[cfg(all(CONFIG_COMMON_CLK, CONFIG_RESET_CONTROLLER, CONFIG_PM))]
        nv_rs_platform_driver_unregister();
        #[cfg(nv_rs_unified)]
        crate::retained_native::unregister(&raw mut DRIVER.driver);
        bindings::pci_unregister_driver(&raw mut DRIVER);
        crate::acpi_power_native::exit();
        // Retained teardown owners can still have pending timers after unbind.
        nv_rs_gpu_owner_queue_destroy();
        #[cfg(nv_rs_unified)]
        crate::pci_adapter_native::ordering::drain();
    }
}

// Direct same-crate calls to native Rust modules.
#[cfg(nv_rs_unified)]
use crate::gpu_owner_native::nv_rs_gpu_owner_pci_get;
#[cfg(nv_rs_unified)]
use crate::gpu_owner_native::nv_rs_gpu_owner_queue_destroy;
#[cfg(nv_rs_unified)]
use crate::gpu_owner_native::nv_rs_gpu_owner_register_open;
#[cfg(nv_rs_unified)]
use crate::gpu_owner_native::nv_rs_gpu_owner_state;
#[cfg(nv_rs_unified)]
use crate::gpu_owner_native::nv_rs_pci_gpu_id;
#[cfg(nv_rs_unified)]
use crate::pci_adapter_native::nv_rs_pci_pm_resume_leave;
#[cfg(nv_rs_unified)]
use crate::pci_adapter_native::nv_rs_pci_put;

// Direct same-crate calls to native Rust modules.
#[cfg(nv_rs_unified)]
use crate::gpu_owner_native::nv_rs_gpu_owner_create;
#[cfg(nv_rs_unified)]
use crate::gpu_owner_native::nv_rs_gpu_owner_queue_init;
#[cfg(nv_rs_unified)]
use crate::gpu_owner_native::nv_rs_gpu_owner_remove;
#[cfg(nv_rs_unified)]
use crate::pci_adapter_native::nv_rs_pci_get;
#[cfg(nv_rs_unified)]
use crate::pci_adapter_native::nv_rs_pci_mark_removed;
#[cfg(nv_rs_unified)]
use crate::pci_adapter_native::nv_rs_pci_open;
#[cfg(nv_rs_unified)]
use crate::pci_adapter_native::nv_rs_pci_pm_resume_enter;

// Standalone FFI declarations for individually compiled oracle and guest modules.
#[cfg(not(nv_rs_unified))]
unsafe extern "C" {
    fn nv_rs_gpu_owner_pci_get(owner: *mut c_void) -> *mut c_void;
    fn nv_rs_gpu_owner_queue_destroy();
    fn nv_rs_gpu_owner_register_open(owner: *mut c_void) -> i32;
    fn nv_rs_gpu_owner_state(owner: *mut c_void) -> *mut c_void;
    fn nv_rs_pci_pm_resume_leave(lease: *mut c_void);
    fn nv_rs_pci_put(lease: *mut c_void);
    fn nv_rs_gpu_owner_create(
            lease: *mut c_void,
            info: *const ProbeInfo,
            out: *mut *mut c_void,
        ) -> i32;
    fn nv_rs_gpu_owner_queue_init() -> i32;
    fn nv_rs_gpu_owner_remove(owner: *mut c_void);
    fn nv_rs_pci_get(lease: *mut c_void) -> bool;
    fn nv_rs_pci_mark_removed(lease: *mut c_void);
    fn nv_rs_pci_open(pdev: *mut c_void, out: *mut *mut c_void) -> i32;
    fn nv_rs_pci_pm_resume_enter(lease: *mut c_void);
}
