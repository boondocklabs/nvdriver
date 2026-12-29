// SPDX-License-Identifier: MIT

//! Standalone NVKMS module setup and display callbacks.

use core::{
    ptr,
    sync::atomic::{AtomicPtr, Ordering},
};
use kernel::{bindings, module_param::KernelParam, prelude::*, types::Opaque};

use core::ffi::c_void;
use kernel::alloc::{flags::GFP_KERNEL, KBox};

// Layouts shared with nv_rs_kms_abi.h and the main module.
#[repr(C)]
#[derive(Clone, Copy)]
struct PciInfo {
    domain: u32,
    bus: u8,
    slot: u8,
    function: u8,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct GpuInfo {
    gpu_id: u32,
    pci_info: PciInfo,
    needs_numa_setup: u8,
    os_device_ptr: *mut c_void,
}

#[repr(C)]
struct RmCallbacks {
    suspend: Option<unsafe extern "C" fn(u32)>,
    resume: Option<unsafe extern "C" fn(u32)>,
    remove: Option<unsafe extern "C" fn(u32)>,
    probe: Option<unsafe extern "C" fn(*const GpuInfo)>,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct DrmCallbacks {
    gpu_probe: Option<unsafe extern "C" fn(u32)>,
    gpu_remove: Option<unsafe extern "C" fn(u32)>,
    gpu_suspend: Option<unsafe extern "C" fn(u32)>,
    gpu_resume: Option<unsafe extern "C" fn(u32)>,
    hotplug: Option<unsafe extern "C" fn(u32, u32)>,
    vblank: Option<unsafe extern "C" fn(u32, u32)>,
}

module! {
    type: Modeset,
    name: "nvidia_rs_modeset",
    authors: ["nvdriver contributors"],
    description: "nvdriver standalone modeset & KAPI module (/dev/nvidia-rs-modeset)",
    license: "Dual MIT/GPL",
}

#[used(compiler)]
#[link_section = ".modinfo"]
static IMPORT_DMA_BUF: [u8; 18] = *b"import_ns=DMA_BUF\0";

static mut VIRTUAL_DISPLAY: bool = true;
static mut VIRTUAL_HEADS: u32 = 1;
static mut MAX_ALLOC_MB: u32 = 512;

macro_rules! param {
    ($slot:ident, $name:literal, $storage:ident, $ops:ident, $permissions:expr,
     $type:literal, $desc:literal) => {
        #[used(compiler)]
        #[link_section = "__param"]
        static $slot: KernelParam = KernelParam::new(bindings::kernel_param {
            name: concat!($name, "\0").as_ptr().cast(),
            mod_: &raw mut bindings::__this_module,
            ops: &raw const bindings::$ops,
            perm: $permissions,
            level: -1,
            flags: 0,
            __bindgen_anon_1: bindings::kernel_param__bindgen_ty_1 {
                arg: (&raw mut $storage).cast(),
            },
        });
        const _: () = {
            #[used(compiler)]
            #[link_section = ".modinfo"]
            static TYPE: [u8; concat!("parmtype=", $name, ":", $type, "\0").len()] = unsafe {
                *concat!("parmtype=", $name, ":", $type, "\0")
                    .as_ptr()
                    .cast()
            };
            #[used(compiler)]
            #[link_section = ".modinfo"]
            static DESC: [u8; concat!("parm=", $name, ":", $desc, "\0").len()] =
                unsafe { *concat!("parm=", $name, ":", $desc, "\0").as_ptr().cast() };
        };
    };
}

static mut DETACH_PUSHBUF: bool = true;
param!(
    DETACH,
    "detach_pushbuf",
    DETACH_PUSHBUF,
    param_ops_bool,
    0o444,
    "bool",
    "Detach GSP display channels from their push buffers before RM teardown"
);

static mut CA_SST: bool = false;
static mut CA_MULTI: bool = false;
static mut CA_RGB8: bool = false;
param!(
    SST,
    "ca_sst",
    CA_SST,
    param_ops_bool,
    0o444,
    "bool",
    "CA7D firmware DisplayPort SST handover"
);
param!(
    MULTI,
    "ca_multi",
    CA_MULTI,
    param_ops_bool,
    0o444,
    "bool",
    "CA7D independent secondary tiles"
);
param!(
    RGB8,
    "ca_rgb8",
    CA_RGB8,
    param_ops_bool,
    0o444,
    "bool",
    "CA7D external SDR 8 bpc link"
);

// Compatibility with existing CA7D boot profiles.
param!(
    SST_ALIAS,
    "hp_sst_trial",
    CA_SST,
    param_ops_bool,
    0o444,
    "bool",
    "Alias of ca_sst"
);
param!(
    RGB8_ALIAS,
    "hp_x34_165",
    CA_RGB8,
    param_ops_bool,
    0o444,
    "bool",
    "Alias of ca_rgb8"
);

param!(
    VIRTUAL,
    "virtual_display",
    VIRTUAL_DISPLAY,
    param_ops_bool,
    0o444,
    "bool",
    "Expose a virtual DP connector when no physical display is attached (default 1)"
);
param!(
    HEADS,
    "virtual_heads",
    VIRTUAL_HEADS,
    param_ops_uint,
    0o444,
    "uint",
    "Number of DisplayPort outputs on the virtual platform device (1-4, default 1)"
);
param!(
    MAX_ALLOC,
    "max_alloc_mb",
    MAX_ALLOC_MB,
    param_ops_uint,
    0o644,
    "uint",
    "Maximum single KMS/GEM buffer allocation in MiB (default 512)"
);

#[no_mangle]
extern "C" fn nv_rs_modeset_virtual_display() -> bool {
    unsafe { ptr::read_volatile(&raw const VIRTUAL_DISPLAY) }
}

pub(crate) fn virtual_heads() -> u32 {
    unsafe { ptr::read_volatile(&raw const VIRTUAL_HEADS) }
}

#[no_mangle]
extern "C" fn nv_rs_modeset_max_alloc_mb() -> u32 {
    unsafe {
        bindings::kernel_param_lock(&raw mut bindings::__this_module);
        let value = ptr::read(&raw const MAX_ALLOC_MB);
        bindings::kernel_param_unlock(&raw mut bindings::__this_module);
        value
    }
}

static mut LIFECYCLE: Opaque<bindings::rw_semaphore> = Opaque::uninit();
static mut EVENTS: Opaque<bindings::rw_semaphore> = Opaque::uninit();

const NO_CALLBACKS: DrmCallbacks = DrmCallbacks {
    gpu_probe: None,
    gpu_remove: None,
    gpu_suspend: None,
    gpu_resume: None,
    hotplug: None,
    vblank: None,
};
static mut CALLBACKS: DrmCallbacks = NO_CALLBACKS;

static WORKQUEUE: AtomicPtr<bindings::workqueue_struct> = AtomicPtr::new(ptr::null_mut());

unsafe extern "C" {
    fn nv_rs_modeset_set_callbacks(callbacks: *const RmCallbacks) -> i32;
    fn nv_rs_modeset_enumerate_gpus(info: *mut GpuInfo) -> u32;
    fn kms_init_backend();
    fn nv_rs_modeset_nodes_init() -> i32;
    fn nv_rs_modeset_nodes_exit();
}

#[no_mangle]
extern "C" fn nv_rs_modeset_workqueue() -> *mut bindings::workqueue_struct {
    WORKQUEUE.load(Ordering::Acquire)
}

const MAX_GPUS: usize = 32;
const EMPTY_GPU: GpuInfo = GpuInfo {
    gpu_id: 0,
    pci_info: PciInfo {
        domain: 0,
        bus: 0,
        slot: 0,
        function: 0,
    },
    needs_numa_setup: 0,
    os_device_ptr: ptr::null_mut(),
};

fn with_gpus<T>(read: impl FnOnce(&[GpuInfo]) -> T) -> Option<T> {
    // The main module accepts an array of its fixed maximum GPU count.
    let mut info = KBox::new([EMPTY_GPU; MAX_GPUS], GFP_KERNEL).ok()?;
    let count = unsafe { nv_rs_modeset_enumerate_gpus(info.as_mut_ptr()) } as usize;
    info.get(..count.min(MAX_GPUS)).map(read)
}

#[no_mangle]
unsafe extern "C" fn kms_enumerate_gpus(output: *mut u32, max_gpus: u32) -> u32 {
    if output.is_null() || max_gpus == 0 {
        return 0;
    }
    with_gpus(|gpus| {
        let count = gpus.len().min(max_gpus as usize);
        for (index, gpu) in gpus.iter().take(count).enumerate() {
            unsafe { output.add(index).write(gpu.gpu_id) };
        }
        count as u32
    })
    .unwrap_or(0)
}

// Only software-only KMS devices without an RM client may use an
// enumeration key. Snapshot it once before publishing the session.
fn offline_instance(gpu_id: u32) -> Option<u32> {
    with_gpus(|gpus| {
        if gpus.is_empty() && gpu_id == 0 {
            Some(0)
        } else {
            gpus.iter().position(|gpu| gpu.gpu_id == gpu_id).map(|i| i as u32)
        }
    }).flatten()
}

fn lifecycle_lock() -> *mut bindings::rw_semaphore {
    Opaque::cast_into(&raw const LIFECYCLE)
}

fn events_lock() -> *mut bindings::rw_semaphore {
    Opaque::cast_into(&raw const EVENTS)
}

// Taking both write locks waits for in-flight lifecycle and event callbacks.
// The inner lock is separate so lifecycle removal can join vblank work.
#[no_mangle]
unsafe extern "C" fn kms_set_drm_callbacks(callbacks: *const DrmCallbacks) -> i32 {
    unsafe {
        bindings::down_write(lifecycle_lock());
        bindings::down_write(events_lock());
        CALLBACKS = callbacks.as_ref().copied().unwrap_or(NO_CALLBACKS);
        bindings::up_write(events_lock());
        bindings::up_write(lifecycle_lock());
    }
    let queue = nv_rs_modeset_workqueue();
    if callbacks.is_null() && !queue.is_null() {
        unsafe { bindings::__flush_workqueue(queue) };
    }
    0
}

fn with_callbacks(lock: *mut bindings::rw_semaphore, run: impl FnOnce(&DrmCallbacks)) {
    unsafe {
        bindings::down_read(lock);
        run(&*(&raw const CALLBACKS));
        bindings::up_read(lock);
    }
}

unsafe extern "C" fn probe(info: *const GpuInfo) {
    if let Some(info) = unsafe { info.as_ref() } {
        with_callbacks(lifecycle_lock(), |table| {
            if let Some(callback) = table.gpu_probe {
                unsafe { callback(info.gpu_id) };
            }
        });
    }
}

unsafe extern "C" fn remove(gpu: u32) {
    #[cfg(nv_rs_modeset_unified)]
    crate::nvkms_device_native::remove_gpu(gpu);
    with_callbacks(lifecycle_lock(), |table| {
        if let Some(callback) = table.gpu_remove {
            unsafe { callback(gpu) };
        }
    });
}

unsafe extern "C" fn suspend(gpu: u32) {
    with_callbacks(lifecycle_lock(), |table| {
        if let Some(callback) = table.gpu_suspend {
            unsafe { callback(gpu) };
        }
    });
}

unsafe extern "C" fn resume(gpu: u32) {
    with_callbacks(lifecycle_lock(), |table| {
        if let Some(callback) = table.gpu_resume {
            unsafe { callback(gpu) };
        }
    });
}

#[no_mangle]
extern "C" fn nv_rs_modeset_notify_vblank(gpu: u32, head: u32) {
    with_callbacks(events_lock(), |table| {
        if let Some(callback) = table.vblank {
            unsafe { callback(gpu, head) };
        }
    });
}

#[no_mangle]
extern "C" fn nv_rs_modeset_notify_hotplug(gpu: u32, mask: u32) {
    crate::nvkms_device_native::hotplug(gpu, mask);
    with_callbacks(events_lock(), |table| {
        if let Some(callback) = table.hotplug {
            unsafe { callback(gpu, mask) };
        }
    });
}

static RM_CALLBACKS: RmCallbacks = RmCallbacks {
    suspend: Some(suspend),
    resume: Some(resume),
    remove: Some(remove),
    probe: Some(probe),
};

#[cfg(nv_rs_modeset_unified)]
unsafe extern "Rust" {
    safe fn nv_rs_modeset_register_display_pm(
        callbacks: Option<(fn(u32) -> u32, fn(u32, u32) -> core::result::Result<(), i32>)>,
    );
    safe fn nv_rs_modeset_register_bar1_revoke(
        callback: Option<fn(u32, u32, Option<usize>) -> core::result::Result<(), i32>>,
    );
}

struct Modeset {
    owns_rm_callbacks: bool,
}

impl kernel::Module for Modeset {
    fn init(_module: &'static ThisModule) -> Result<Self> {
        if !(1..=4).contains(&unsafe { ptr::read_volatile(&raw const VIRTUAL_HEADS) }) {
            return Err(kernel::error::Error::from_errno(-(bindings::EINVAL as i32)));
        }
        unsafe {
            kms_init_backend();
            bindings::__init_rwsem(
                lifecycle_lock(),
                c"nv_rs_modeset_lifecycle".as_ptr().cast(),
                kernel::static_lock_class!().as_ptr(),
            );
            bindings::__init_rwsem(
                events_lock(),
                c"nv_rs_modeset_events".as_ptr().cast(),
                kernel::static_lock_class!().as_ptr(),
            );
        }
        let queue = unsafe {
            bindings::alloc_workqueue_noprof(
                c"nv_rs_kms_wq".as_ptr().cast(),
                bindings::wq_flags_WQ_HIGHPRI | bindings::wq_flags_WQ_UNBOUND,
                0,
            )
        };
        if queue.is_null() {
            return Err(ENOMEM);
        }
        WORKQUEUE.store(queue, Ordering::Release);
        #[cfg(nv_rs_modeset_unified)]
        crate::nvkms_device_native::init_files();
        let owns_rm_callbacks =
            unsafe { nv_rs_modeset_set_callbacks(&raw const RM_CALLBACKS) } == 0;
        let rc = unsafe { nv_rs_modeset_nodes_init() };
        if rc < 0 {
            unsafe {
                if owns_rm_callbacks {
                    nv_rs_modeset_set_callbacks(ptr::null());
                }
                bindings::destroy_workqueue(queue);
            }
            WORKQUEUE.store(ptr::null_mut(), Ordering::Release);
            return Err(kernel::error::Error::from_errno(rc));
        }
        let compat = if rc == 0 {
            c""
        } else {
            c" and /dev/nvidia-modeset"
        };
        unsafe {
            bindings::_printk(
                c"\x016nvidia_rs_modeset: registered /dev/nvidia-rs-modeset%s (standalone KAPI, virtual_display=%u)\n"
                    .as_ptr().cast(),
                compat.as_ptr().cast::<kernel::ffi::c_char>(),
                u32::from(nv_rs_modeset_virtual_display()),
            );
        }
        #[cfg(nv_rs_modeset_unified)]
        if owns_rm_callbacks {
            use crate::modeset_hw_commit_native::backend;
            nv_rs_modeset_register_bar1_revoke(Some(backend::bar1_op));
            nv_rs_modeset_register_display_pm(Some((backend::suspend_display, backend::resume_display)));
        }
        Ok(Self { owns_rm_callbacks })
    }
}

impl Drop for Modeset {
    fn drop(&mut self) {
        unsafe {
            if self.owns_rm_callbacks {
                #[cfg(nv_rs_modeset_unified)]
                nv_rs_modeset_register_display_pm(None);
                #[cfg(nv_rs_modeset_unified)]
                nv_rs_modeset_register_bar1_revoke(None);
                nv_rs_modeset_set_callbacks(ptr::null());
            }
            nv_rs_modeset_nodes_exit();
            crate::modeset_hw_commit_native::session::instance::retire_probe();
            bindings::destroy_workqueue(nv_rs_modeset_workqueue());
        }
        WORKQUEUE.store(ptr::null_mut(), Ordering::Release);
        pr_info!("nvidia_rs_modeset: unloaded\n");
    }
}
