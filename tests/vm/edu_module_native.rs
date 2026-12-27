// SPDX-License-Identifier: MIT

//! Module registration and lifecycle for the EDU validation guest.

// Use the same module paths as the native driver. These adapters share
// typed PCI leases, runtime locks, registry parameters, and RMAPI state.
#[cfg(nv_rs_edu_gate)]
#[path = "entry_gate.rs"]
mod entry_gate;
#[cfg(nv_rs_vm_insert_pages)]
mod edu_page_batch;
mod gp100_profile;
#[path = "hwmon_native.rs"]
mod hwmon_native;
#[path = "pci_adapter_native.rs"]
mod pci_adapter_native;
#[path = "gsp_native.rs"]
mod gsp_native;
#[path = "p2p_native.rs"]
mod p2p_native;
#[path = "thread_state_native.rs"]
mod thread_state_native;
#[path = "gpu_owner_native.rs"]
mod gpu_owner_native;
#[path = "registry_native.rs"]
mod registry_native;
#[path = "dmabuf_native.rs"]
mod dmabuf_native;
#[path = "rmapi_task_native.rs"]
mod rmapi_task_native;
#[path = "rmapi_ioctl_native.rs"]
mod rmapi_ioctl_native;
#[cfg(CONFIG_PROC_FS)]
#[path = "rmapi_proc_native.rs"]
mod rmapi_proc_native;

use core::{
    mem::MaybeUninit,
    sync::atomic::{AtomicBool, AtomicU32, Ordering},
};
use kernel::{bindings as b, module_param::KernelParam, prelude::*};

module! {
    type: EduModule,
    name: "nv_rs_edu_test",
    description: "Guest-only PCI/DMA/IRQ adapter validation on QEMU EDU",
    license: "Dual MIT/GPL",
}

// The freestanding EDU backing object uses the same task and capability
// services as the unified driver, through Rust ABI at the crate boundary.
#[no_mangle]
pub extern "Rust" fn edu_caller_ns_pid(pid: u32) -> u32 {
    rmapi_task_native::namespace_pid(pid)
}

#[no_mangle]
pub extern "Rust" fn edu_in_init_pid_namespace() -> bool {
    rmapi_task_native::in_init_pid_namespace()
}

#[no_mangle]
pub extern "Rust" fn edu_acquire_capability(minor: u32, fd: i32) -> core::result::Result<u64, u32> {
    #[cfg(CONFIG_PROC_FS)]
    return rmapi_proc_native::acquire_capability(minor, fd);
    #[cfg(not(CONFIG_PROC_FS))]
    {
        let _ = (minor, fd);
        Err(0x56) // NOT_SUPPORTED
    }
}

/// # Safety
/// The caller transfers ownership of a token from edu_acquire_capability.
#[no_mangle]
pub unsafe extern "Rust" fn edu_release_capability(token: u64) {
    #[cfg(CONFIG_PROC_FS)]
    unsafe { rmapi_proc_native::release_capability(token) };
    #[cfg(not(CONFIG_PROC_FS))]
    let _ = token;
}

// Only the EDU module exposes a gate control. Refuse writes from the module
// loader, which parses parameters before the gate and its wait queues exist.
#[cfg(nv_rs_edu_gate)]
mod gate_control {
    use super::{b, entry_gate, AtomicBool, KernelParam, Ordering, DRIVER};

    pub(super) static READY: AtomicBool = AtomicBool::new(false);

    // The gate uses the stable address solely as the owner key, never as a
    // device to dereference. The EDU fixture has a single PCI driver.
    fn owner() -> *mut b::device {
        (&raw mut DRIVER).cast()
    }

    pub(super) fn stop() {
        READY.store(false, Ordering::Release);
        entry_gate::open(owner());
    }

    unsafe extern "C" fn set(value: *const kernel::ffi::c_char, _: *const b::kernel_param) -> i32 {
        if !READY.load(Ordering::Acquire) {
            return -(b::ENODEV as i32);
        }
        let mut closed = 0;
        // SAFETY: Linux passes a terminated string to this parameter setter.
        let err = unsafe { b::kstrtoint(value, 10, &mut closed) };
        if err != 0 {
            return err;
        }
        match closed {
            0 => entry_gate::open(owner()),
            1 => {
                entry_gate::prepare();
                if let Err(err) = entry_gate::close(owner()) {
                    return err;
                }
            }
            _ => return -(b::EINVAL as i32),
        }
        0
    }

    static OPS: b::kernel_param_ops = b::kernel_param_ops {
        flags: 0,
        set: Some(set),
        get: None,
        free: None,
    };

    #[used(compiler)]
    #[link_section = "__param"]
    static CLOSED: KernelParam = KernelParam::new(b::kernel_param {
        name: c"entry_gate_closed".as_ptr().cast(),
        mod_: &raw mut b::__this_module,
        ops: &OPS,
        perm: 0o200,
        level: -1,
        flags: 0,
        __bindgen_anon_1: b::kernel_param__bindgen_ty_1 { arg: core::ptr::null_mut() },
    });
}

static PASSED: AtomicBool = AtomicBool::new(false);
static mut IRQ_ALLOWED: u32 = 2; // NV_RS_IRQ_MSI

#[used(compiler)]
#[link_section = "__param"]
static IRQ_ALLOWED_PARAM: KernelParam = KernelParam::new(b::kernel_param {
    name: c"irq_allowed".as_ptr().cast(),
    mod_: &raw mut b::__this_module,
    ops: &raw const b::param_ops_uint,
    perm: 0o400,
    level: -1,
    flags: 0,
    __bindgen_anon_1: b::kernel_param__bindgen_ty_1 {
        arg: (&raw mut IRQ_ALLOWED).cast(),
    },
});

#[used(compiler)]
#[link_section = ".modinfo"]
static IRQ_ALLOWED_TYPE: [u8; b"parmtype=irq_allowed:uint\0".len()] =
    *b"parmtype=irq_allowed:uint\0";

#[no_mangle]
extern "C" fn vm_edu_irq_allowed() -> u32 {
    // The Linux uint parameter setter initializes this before module startup.
    unsafe { AtomicU32::from_ptr(&raw mut IRQ_ALLOWED) }.load(Ordering::Relaxed)
}

/// The second module load (INTx) gives RM a 64 KiB video heap to force GTT spill.
#[no_mangle]
pub extern "Rust" fn vm_small_video_heap() -> bool {
    vm_edu_irq_allowed() == 4
}

#[no_mangle]
extern "C" fn vm_edu_probe_passed() {
    PASSED.store(true, Ordering::Release);
}

unsafe extern "C" {
    fn vm_edu_probe(pdev: *mut b::pci_dev, id: *const b::pci_device_id) -> i32;
    fn vm_edu_host_checks();
    fn nv_rs_gpu_owner_init_globals();
    fn nv_rs_event_workqueue_init() -> i32;
    fn nv_rs_event_workqueue_destroy();
    fn nv_rs_software_manager_lock_init();
    fn vm_software_manager_init() -> i32;
    fn vm_software_manager_shutdown() -> i32;
    fn nv_rs_uvm_dma_lock_init();
    fn nv_rs_uvm_drain_cpu_dma_ht();
    fn vm_rmapi_start() -> i32;
    fn vm_rmapi_stop();
}

static IDS: [b::pci_device_id; 2] = [
    b::pci_device_id {
        vendor: 0x1234,
        device: 0x11e8,
        subvendor: b::PCI_ANY_ID as u32,
        subdevice: b::PCI_ANY_ID as u32,
        ..unsafe { MaybeUninit::zeroed().assume_init() }
    },
    unsafe { MaybeUninit::zeroed().assume_init() },
];

unsafe extern "C" fn probe(pdev: *mut b::pci_dev, id: *const b::pci_device_id) -> i32 {
    // SAFETY: PCI owns the matched device and identity throughout probe.
    if gp100_profile::enabled() {
        unsafe { gp100_profile::run(pdev) };
        vm_edu_probe_passed();
        0
    } else {
        unsafe { vm_edu_probe(pdev, id) }
    }
}

static mut DRIVER: b::pci_driver = b::pci_driver {
    name: c"nvidia_rs".as_ptr().cast(),
    id_table: IDS.as_ptr(),
    probe: Some(probe),
    ..unsafe { MaybeUninit::zeroed().assume_init() }
};

struct EduModule {
    pci_registered: bool,
    drain_dma: bool,
    rmapi_ready: bool,
}

impl kernel::Module for EduModule {
    fn init(_: &'static ThisModule) -> Result<Self> {
        unsafe {
            // Initialize once, before publishing PCI or RM file operations.
            #[cfg(nv_rs_edu_gate)]
            entry_gate::init();
            #[cfg(nv_rs_vm_insert_pages)]
            edu_page_batch::init();
            gp100_profile::init();
            nv_rs_gpu_owner_init_globals();
            kernel::error::to_result(nv_rs_event_workqueue_init())?;
            let mut module = Self {
                pci_registered: false,
                drain_dma: false,
                rmapi_ready: false,
            };

            nv_rs_software_manager_lock_init();
            nv_rs_uvm_dma_lock_init();
            kernel::error::to_result(vm_software_manager_init())?;
            if !gp100_profile::enabled() {
                vm_edu_host_checks();
            }
            kernel::error::to_result(b::__pci_register_driver(
                &raw mut DRIVER,
                &raw mut b::__this_module,
                c"nv_rs_edu_test".as_ptr().cast(),
            ))?;
            module.pci_registered = true;
            if !PASSED.load(Ordering::Acquire) {
                return Err(ENODEV);
            }

            if gp100_profile::enabled() {
                return Ok(module);
            }
            module.drain_dma = true;
            kernel::error::to_result(vm_rmapi_start())?;
            module.rmapi_ready = true;
            #[cfg(nv_rs_edu_gate)]
            gate_control::READY.store(true, Ordering::Release);
            Ok(module)
        }
    }
}

impl Drop for EduModule {
    fn drop(&mut self) {
        unsafe {
            if self.rmapi_ready {
                #[cfg(nv_rs_edu_gate)]
                gate_control::stop();
                vm_rmapi_stop();
            }
            if self.drain_dma {
                nv_rs_uvm_drain_cpu_dma_ht();
            }
            if self.pci_registered {
                b::pci_unregister_driver(&raw mut DRIVER);
            }
            if self.rmapi_ready {
                nv_rs_event_workqueue_destroy();
            }
            let status = vm_software_manager_shutdown();
            if status != 0 {
                pr_warn!("software manager shutdown returned {}\n", status);
            }
            if !self.rmapi_ready {
                nv_rs_event_workqueue_destroy();
            }
        }
    }
}
