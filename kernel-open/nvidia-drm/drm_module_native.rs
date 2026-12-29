// SPDX-License-Identifier: MIT

//! Standalone DRM module parameters, device discovery, and callback retirement.

mod drm_ext {
    #![allow(
        dead_code,
        improper_ctypes,
        missing_docs,
        non_camel_case_types,
        non_snake_case,
        non_upper_case_globals,
        unreachable_pub,
        unnecessary_transmutes,
        unused_imports
    )]
    use kernel::bindings::*;
    include!(env!("NV_RS_DRM_BINDINGS"));
}

#[allow(dead_code)]
#[path = "../../src/nvidia/src/drm/mod.rs"]
mod policy;

#[path = "../common/trace.rs"]
mod trace;

#[path = "drm_atomic_native.rs"]
mod atomic;

#[path = "drm_registry_native.rs"]
mod registry;

#[path = "drm_master_native.rs"]
mod master;

#[path = "drm_file_native.rs"]
mod file;

#[path = "drm_ioctls_native.rs"]
mod ioctls;

#[path = "drm_fence_native.rs"]
mod fence;

#[path = "drm_sync_native.rs"]
mod sync;

#[path = "drm_gem_native.rs"]
mod gem;

use core::{
    ffi::c_void,
    ptr,
    sync::atomic::{AtomicPtr, Ordering},
};
use kernel::{bindings, module_param::KernelParam, prelude::*};

#[repr(C)]
struct Callbacks {
    gpu_probe: Option<unsafe extern "C" fn(u32)>,
    gpu_remove: Option<unsafe extern "C" fn(u32)>,
    gpu_suspend: Option<unsafe extern "C" fn(u32)>,
    gpu_resume: Option<unsafe extern "C" fn(u32)>,
    hotplug: Option<unsafe extern "C" fn(u32, u32)>,
    vblank: Option<unsafe extern "C" fn(u32, u32)>,
}

// NVKMS fills this table once during module initialization.
#[repr(C)]
struct KmsOps {
    enumerate_gpus: Option<unsafe extern "C" fn(*mut u32, u32) -> u32>,
    set_drm_callbacks: Option<unsafe extern "C" fn(*const Callbacks) -> i32>,
    open_device: unsafe extern "C" fn(u32, *mut *mut c_void) -> i32,
    close_device: unsafe extern "C" fn(*mut c_void),
    get_gpu_caps: unsafe extern "C" fn(*mut c_void, *mut drm_ext::nv_rs_kms_gpu_caps) -> i32,
    query_connectors: unsafe extern "C" fn(
        *mut c_void,
        *mut drm_ext::nv_rs_kms_connector_info,
        u32,
        *mut u32,
    ) -> i32,
    get_edid: unsafe extern "C" fn(*mut c_void, u32, *mut u8, u32, *mut u32) -> i32,
    alloc_memory: unsafe extern "C" fn(*mut c_void, u64, u8, u8, u32) -> *mut gem::Memory,
    import_memory: unsafe extern "C" fn(*mut c_void, u64, u64) -> *mut gem::Memory,
    import_memory_fd: Option<unsafe extern "C" fn(*mut c_void, u32, u64, u8) -> *mut gem::Memory>,
    export_memory: unsafe extern "C" fn(*mut c_void, *mut gem::Memory, *mut u64) -> i32,
    export_memory_fd: Option<unsafe extern "C" fn(*mut c_void, *mut gem::Memory, u32) -> i32>,
    export_dmabuf_sgt_fd: Option<unsafe extern "C" fn(
        *mut c_void, *const bindings::sg_table, u64, u32,
        Option<unsafe extern "C" fn(*mut c_void)>, *mut c_void, *mut bindings::module,
    ) -> i32>,
    free_memory: unsafe extern "C" fn(*mut c_void, *mut gem::Memory),
    disown_memory: unsafe extern "C" fn(*mut c_void, *mut gem::Memory),
    commit_head: unsafe extern "C" fn(*mut c_void, *const drm_ext::nv_rs_kms_head_commit) -> i32,
    enable_vblank: unsafe extern "C" fn(*mut c_void, u32) -> i32,
    disable_vblank: unsafe extern "C" fn(*mut c_void, u32),
    get_crc32: unsafe extern "C" fn(*mut c_void, u32, *mut u32, *mut u32, *mut u32) -> i32,
    semsurf_create: unsafe extern "C" fn(*mut c_void, u64) -> *mut c_void,
    semsurf_import: unsafe extern "C" fn(*mut c_void, u32, u32, u64) -> *mut c_void,
    semsurf_destroy: unsafe extern "C" fn(*mut c_void, *mut c_void),
    semsurf_read: unsafe extern "C" fn(*mut c_void, u64, *mut u64) -> i32,
    semsurf_signal: unsafe extern "C" fn(*mut c_void, u64, u64) -> i32,
    semsurf_register_waiter: unsafe extern "C" fn(
        *mut c_void,
        u64,
        u64,
        Option<unsafe extern "C" fn(*mut c_void, i32)>,
        *mut c_void,
        *mut *mut c_void,
    ) -> i32,
    semsurf_cancel_waiter: unsafe extern "C" fn(*mut c_void, *mut c_void) -> bool,
    grant_permissions: unsafe extern "C" fn(*mut c_void, u64, i32, u32, u32) -> i32,
    revoke_permissions: unsafe extern "C" fn(*mut c_void, u64, u32, u32) -> i32,
    release_issuer_permissions: unsafe extern "C" fn(u64),
    query_bound_gpu: fn(u32, &mut drm_ext::nv_rs_kms_gpu_caps) -> i32,
}

const _: () = assert!(core::mem::size_of::<KmsOps>() == 30 * core::mem::size_of::<usize>());

static mut KMS_OPS: core::mem::MaybeUninit<KmsOps> = core::mem::MaybeUninit::zeroed();

module! {
    type: NvDrm,
    name: "nvidia_rs_drm",
    authors: ["nvdriver contributors"],
    description: "nvdriver standalone DRM Atomic KMS/GEM/PRIME/Syncobj/Explicit-Sync module",
    license: "Dual MIT/GPL",
}

#[used(compiler)]
#[link_section = ".modinfo"]
static IMPORT_DMA_BUF: [u8; 18] = *b"import_ns=DMA_BUF\0";

static mut MODESET: bool = true;
static mut FBDEV: bool = false;
static mut COMPAT_DRM_NAME: bool = true;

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

param!(
    MODESET_PARAM,
    "modeset",
    MODESET,
    param_ops_bool,
    0o444,
    "bool",
    "Enable atomic kernel modesetting (default 1)"
);
param!(
    FBDEV_PARAM,
    "fbdev",
    FBDEV,
    param_ops_bool,
    0o444,
    "bool",
    "Enable DRM fbdev console emulation & boot simpledrm/efifb handoff (default 0)"
);
param!(
    COMPAT_NAME_PARAM,
    "compat_drm_name",
    COMPAT_DRM_NAME,
    param_ops_bool,
    0o444,
    "bool",
    "Report DRM driver name \"nvidia-drm\" for Mesa GBM/EGL auto-discovery (default 1; 0=\"nvidia-rs-drm\")"
);

fn nv_rs_drm_modeset_enabled() -> bool {
    unsafe { ptr::read(&raw const MODESET) }
}

fn nv_rs_drm_fbdev_enabled() -> bool {
    unsafe { ptr::read(&raw const FBDEV) }
}

static FENCE_WORKQUEUE: AtomicPtr<bindings::workqueue_struct> = AtomicPtr::new(ptr::null_mut());

fn nv_rs_drm_fence_workqueue() -> *mut bindings::workqueue_struct {
    FENCE_WORKQUEUE.load(Ordering::Acquire)
}

// The generated kernel structs contain opaque Linux types reached through pointers.
#[allow(improper_ctypes)]
unsafe extern "C" {
    fn nv_rs_kms_get_ops_v2(
        output: *mut core::ffi::c_void, version: u32, ops_size: usize, commit_size: usize,
    ) -> i32;
}

unsafe extern "Rust" {
    safe fn nv_rs_kms_register_bar1_zap(callback: Option<fn(u32)>);
}

fn setup_driver() {
    let driver = &raw mut DRM_DRIVER;
    if !unsafe { ptr::read(&raw const COMPAT_DRM_NAME) } {
        unsafe { (*driver).name = c"nvidia-rs-drm".as_ptr().cast_mut().cast() };
    }
    if nv_rs_drm_modeset_enabled() {
        unsafe {
            (*driver).driver_features |= bindings::drm_driver_feature_DRIVER_MODESET
                | bindings::drm_driver_feature_DRIVER_ATOMIC;
        }
    }
}

fn fallback_pci() -> *mut bindings::pci_dev {
    let mut cursor = ptr::null_mut();
    loop {
        cursor = unsafe {
            bindings::pci_get_device(
                bindings::PCI_VENDOR_ID_NVIDIA,
                bindings::PCI_ANY_ID as u32,
                cursor,
            )
        };
        if cursor.is_null()
            || (unsafe { (*cursor).class } >> 16) == bindings::PCI_BASE_CLASS_DISPLAY
        {
            return cursor;
        }
    }
}

fn ops() -> &'static KmsOps {
    // Initialization fills the table before publishing any callbacks.
    unsafe { &*(&raw const KMS_OPS).cast::<KmsOps>() }
}

fn destroy_queue() {
    let queue = nv_rs_drm_fence_workqueue();
    if !queue.is_null() {
        unsafe { bindings::destroy_workqueue(queue) };
        FENCE_WORKQUEUE.store(ptr::null_mut(), Ordering::Release);
    }
}

struct NvDrm;

impl kernel::Module for NvDrm {
    fn init(_module: &'static ThisModule) -> Result<Self> {
        registry::init();
        fence::init();
        // SAFETY: the KMS module checks the ABI and both sizes before writing the table.
        let rc = unsafe {
            nv_rs_kms_get_ops_v2(
                (&raw mut KMS_OPS).cast(), 9, core::mem::size_of::<KmsOps>(),
                core::mem::size_of::<drm_ext::nv_rs_kms_head_commit>(),
            )
        };
        if rc != 0 {
            return Err(kernel::error::Error::from_errno(rc));
        }
        let Some(set_callbacks) = ops().set_drm_callbacks else {
            return Err(EINVAL);
        };
        let Some(enumerate) = ops().enumerate_gpus else {
            return Err(EINVAL);
        };
        let queue = unsafe {
            bindings::alloc_workqueue_noprof(
                c"nv_rs_drm_fence".as_ptr().cast(),
                bindings::wq_flags_WQ_UNBOUND,
                0,
            )
        };
        if queue.is_null() {
            return Err(ENOMEM);
        }
        FENCE_WORKQUEUE.store(queue, Ordering::Release);
        let installed = Self;
        setup_driver();
        nv_rs_kms_register_bar1_zap(Some(gem::zap_bar1));
        let rc = unsafe { set_callbacks(&raw const registry::CALLBACKS) };
        if rc != 0 {
            return Err(kernel::error::Error::from_errno(rc));
        }

        let mut handles = [0u32; 32];
        let count = unsafe { enumerate(handles.as_mut_ptr(), handles.len() as u32) };
        for &gpu in handles.iter().take(count as usize) {
            let rc = registry::register_gpu(gpu, ptr::null_mut());
            if rc != 0 {
                pr_warn!(
                    "nvidia_rs_drm: failed to register gpu_id=0x{:x}: {}\n",
                    gpu,
                    rc
                );
            }
        }
        if count == 0 {
            let fallback = fallback_pci();
            let rc = registry::register_gpu(unsafe { registry::fallback_id(fallback) }, fallback);
            if !fallback.is_null() {
                unsafe { bindings::pci_dev_put(fallback) };
            }
            if rc != 0 {
                return Err(kernel::error::Error::from_errno(rc));
            }
        }

        Ok(installed)
    }
}

impl Drop for NvDrm {
    fn drop(&mut self) {
        unsafe {
            registry::begin_shutdown();
            if nv_rs_drm_modeset_enabled() {
                registry::shutdown_heads();
            }
            if let Some(set_callbacks) = ops().set_drm_callbacks {
                set_callbacks(ptr::null());
            }
            registry::destroy_devices();
            nv_rs_kms_register_bar1_zap(None);
            fence::drain();
        }
        destroy_queue();
        unsafe { bindings::rcu_barrier() };
        pr_info!("nvidia_rs_drm: unloaded\n");
    }
}

struct FileOps(bindings::file_operations);

// Linux only reads the callback table and owns the module reference.
unsafe impl Sync for FileOps {}

static DRM_FOPS: FileOps = FileOps(bindings::file_operations {
    owner: &raw mut bindings::__this_module,
    open: Some(bindings::drm_open),
    release: Some(bindings::drm_release),
    unlocked_ioctl: Some(bindings::drm_ioctl),
    #[cfg(CONFIG_COMPAT)]
    compat_ioctl: Some(bindings::drm_compat_ioctl),
    poll: Some(bindings::drm_poll),
    read: Some(bindings::drm_read),
    llseek: Some(bindings::noop_llseek),
    get_unmapped_area: Some(bindings::drm_gem_get_unmapped_area),
    mmap: Some(bindings::drm_gem_mmap),
    fop_flags: bindings::FOP_UNSIGNED_OFFSET,
    ..unsafe { core::mem::zeroed() }
});

// Populated before any drm_dev_alloc call and then immutable until unload.
static mut DRM_DRIVER: bindings::drm_driver = bindings::drm_driver {
    driver_features: bindings::drm_driver_feature_DRIVER_GEM
        | bindings::drm_driver_feature_DRIVER_RENDER
        | bindings::drm_driver_feature_DRIVER_SYNCOBJ
        | bindings::drm_driver_feature_DRIVER_SYNCOBJ_TIMELINE,
    open: Some(file::nv_rs_drm_open),
    postclose: Some(file::nv_rs_drm_postclose),
    master_set: Some(file::nv_rs_drm_master_set),
    master_drop: Some(file::nv_rs_drm_master_drop),
    fops: &raw const DRM_FOPS.0,
    ioctls: (&raw const ioctls::DRM_IOCTLS.0).cast(),
    num_ioctls: ioctls::DRM_IOCTLS.0.len() as i32,
    prime_handle_to_fd: Some(bindings::drm_gem_prime_handle_to_fd),
    prime_fd_to_handle: Some(bindings::drm_gem_prime_fd_to_handle),
    gem_prime_import: Some(gem::gem_prime_import),
    gem_prime_import_sg_table: Some(gem::nv_rs_gem_prime_import_sg_table),
    dumb_create: Some(gem::nv_rs_dumb_create),
    name: c"nvidia-drm".as_ptr().cast_mut().cast(),
    desc: c"nvdriver clean-room Rust standalone DRM/KMS/GEM/Syncobj driver"
        .as_ptr()
        .cast_mut()
        .cast(),
    major: 1,
    #[cfg(CONFIG_DRM_FBDEV_EMULATION)]
    fbdev_probe: Some(drm_ext::drm_fbdev_ttm_driver_fbdev_probe),
    ..unsafe { core::mem::zeroed() }
};
