// SPDX-License-Identifier: MIT

//! RMAPI module state, control device, and optional NVIDIA major-195 aliases.

use core::{
    ffi::{c_void, CStr},
    mem, ptr,
};
use kernel::{bindings as b, ffi::c_char};

use super::{
    nv_rs_rmapi_gpu_operations, nv_rs_rmapi_operations, nv_rs_rmapi_state,
    rmapi_pages::allocate_zeroed, rmapi_pins::nv_rs_rmapi_alloc_destroy,
    rmapi_system_view::Allocation, MAX_GPUS,
};

const EINVAL: i32 = -(b::EINVAL as i32);
const ENOMEM: i32 = -(b::ENOMEM as i32);
const COMPAT_GPU: b::dev_t = 195 << b::MINORBITS;
const COMPAT_CTL: b::dev_t = COMPAT_GPU | 255;

#[allow(improper_ctypes)]
unsafe extern "C" {
    static mut nv_rs_compat_class: *mut b::class;
    static mut nv_rs_compat_gpu_registered: bool;
    static nv_rs_rmapi_compat_chardev: bool;
    static nv_rs_rmapi_nice_auto: i32;
    static nv_rs_rmapi_desktop_boost: i32;
    static nv_rs_rmapi_force_p2p: u32;
    static nv_rs_rmapi_gsp_abi: u32;
    static nv_rs_rmapi_strict_version: bool;
    static nv_rs_rmapi_driver_version: *const c_char;
    fn nv_rs_rmapi_state_size() -> usize;
    fn nv_rs_rmapi_state_align() -> usize;
    fn nv_rs_rmapi_init(state: *mut c_void) -> i32;
    fn nv_rs_rmapi_close(state: *mut c_void, owner: u64) -> i32;
    fn nv_rs_rmapi_set_host_bridge(state: *mut c_void, vendor: u16, device: u16) -> i32;
    fn nv_rs_rmapi_probe_cpu_info(state: *mut c_void);
    fn nv_rs_rmapi_set_force_p2p(state: *mut c_void, mask: u32) -> i32;
    fn nv_rs_rmapi_set_gsp_abi(version: u32) -> bool;
    fn nv_rs_rmapi_set_strict_version_check(strict: bool);
    fn nv_rs_rmapi_set_driver_version(version: *const c_char, len: usize);
    fn nv_rs_gpu_nice_init();
    fn nv_rs_gpu_nice_set_policy(
        state: *mut c_void,
        auto: i32,
        desktop: i32,
        preempt: i32,
        drain: bool,
    ) -> i32;
    fn nv_rs_gpu_nice_stop_scheduling();
    fn nv_rs_gpu_nice_join();
    #[cfg(not(nv_rs_rmapi_edu))]
    fn nv_rs_rmapi_events_init();
    #[cfg(not(nv_rs_rmapi_edu))]
    fn nv_rs_rmapi_events_stop();
    #[cfg(CONFIG_PROC_FS)]
    fn nv_rs_proc_init();
    #[cfg(CONFIG_PROC_FS)]
    fn nv_rs_proc_exit();
    fn nv_rs_rmapi_pool_exit();
    fn nv_rs_rmapi_kvalloc_count() -> i64;
}

pub(super) static mut PROFILE_VERSION: [u8; 32] = [0; 32];

static mut CONTROL: b::miscdevice = b::miscdevice {
    minor: b::MISC_DYNAMIC_MINOR as i32,
    name: c"nvidia-rs-rmapi-ctl".as_ptr().cast(),
    fops: &raw const nv_rs_rmapi_operations,
    mode: 0o666,
    ..unsafe { mem::MaybeUninit::zeroed().assume_init() }
};
static mut COMPAT_CONTROL_CDEV: b::cdev = unsafe { mem::MaybeUninit::zeroed().assume_init() };
static mut COMPAT_GPU_CDEV: b::cdev = unsafe { mem::MaybeUninit::zeroed().assume_init() };
static mut COMPAT_CONTROL_REGISTERED: bool = false;
static mut SYSFS_NVIDIA_LINKED: bool = false;

pub(crate) fn selected_profile() -> &'static core::ffi::CStr {
    // SAFETY: this NUL-terminated array is initialized before driver publication and immutable thereafter.
    let version = unsafe { &*(&raw const PROFILE_VERSION) };
    if version[0] == 0 {
        c"r580"
    } else {
        core::ffi::CStr::from_bytes_until_nul(version).unwrap_or(c"r580")
    }
}

pub(crate) fn owns_nvidia_procfs() -> bool {
    #[cfg(CONFIG_PROC_FS)]
    { super::rmapi_proc_gpu::owns_root() }
    #[cfg(not(CONFIG_PROC_FS))]
    { false }
}

/// Whether the Rust driver owns the standard NVIDIA control and GPU nodes.
#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_owns_standard_nodes() -> bool {
    unsafe {
        COMPAT_CONTROL_REGISTERED && ptr::read_volatile(&raw const nv_rs_compat_gpu_registered)
    }
}

fn error_pointer<T>(address: *mut T) -> bool {
    address.addr() >= usize::MAX.wrapping_sub(4094)
}

unsafe extern "C" fn compat_devnode(_: *const b::device, mode: *mut b::umode_t) -> *mut c_char {
    if !mode.is_null() {
        #[cfg(nv_rs_unified)]
        let initial = crate::gpu_owner_native::params::initial_mode();
        #[cfg(not(nv_rs_unified))]
        let initial = 0o666;
        unsafe { mode.write(initial) };
    }
    ptr::null_mut()
}

unsafe fn create_cdev(
    cdev: *mut b::cdev,
    ops: *const b::file_operations,
    dev: b::dev_t,
    count: u32,
) -> bool {
    unsafe {
        b::cdev_init(cdev, ops);
        (*cdev).owner = &raw mut b::__this_module;
        if b::cdev_add(cdev, dev, count) == 0 {
            return true;
        }
        b::unregister_chrdev_region(dev, count);
        false
    }
}

pub(super) unsafe fn devnode_class() -> *mut b::class {
    unsafe {
        let existing = ptr::read(&raw const nv_rs_compat_class);
        if !existing.is_null() {
            return existing;
        }
        let class = b::class_create(c"nvidia-rs-compat".as_ptr().cast());
        if error_pointer(class) {
            b::_printk(
                c"\x014nvidia_rs: compat class_create failed (%ld)\n"
                    .as_ptr()
                    .cast(),
                class.addr() as isize,
            );
            return ptr::null_mut();
        }
        (*class).devnode = Some(compat_devnode);
        ptr::write(&raw mut nv_rs_compat_class, class);
        class
    }
}

unsafe fn compat_init() {
    unsafe {
        let class = devnode_class();
        if class.is_null() {
            return;
        }

        if b::register_chrdev_region(COMPAT_CTL, 1, c"nvidia-ctl".as_ptr().cast()) != 0 {
            b::_printk(
                c"\x014nvidia_rs: major 195:255 already in use, skipping compat /dev/nvidiactl\n"
                    .as_ptr()
                    .cast(),
            );
        } else if create_cdev(
            &raw mut COMPAT_CONTROL_CDEV,
            &raw const nv_rs_rmapi_operations,
            COMPAT_CTL,
            1,
        ) {
            let control = b::device_create(
                class,
                ptr::null_mut(),
                COMPAT_CTL,
                ptr::null_mut(),
                c"nvidiactl".as_ptr().cast(),
            );
            if error_pointer(control) {
                b::cdev_del(&raw mut COMPAT_CONTROL_CDEV);
                b::unregister_chrdev_region(COMPAT_CTL, 1);
            } else {
                ptr::write(&raw mut COMPAT_CONTROL_REGISTERED, true);
            }
        }

        if b::register_chrdev_region(COMPAT_GPU, MAX_GPUS as u32, c"nvidia-gpu".as_ptr().cast())
            != 0
        {
            b::_printk(
                c"\x014nvidia_rs: major 195:0..%u already in use, skipping compat /dev/nvidia*\n"
                    .as_ptr()
                    .cast(),
                (MAX_GPUS - 1) as u32,
            );
        } else if create_cdev(
            &raw mut COMPAT_GPU_CDEV,
            &raw const nv_rs_rmapi_gpu_operations,
            COMPAT_GPU,
            MAX_GPUS as u32,
        ) {
            ptr::write(&raw mut nv_rs_compat_gpu_registered, true);
        }
    }
}

unsafe fn compat_exit() {
    unsafe {
        if SYSFS_NVIDIA_LINKED {
            let module = &raw mut b::__this_module.mkobj.kobj;
            b::sysfs_remove_link((*module).parent, c"nvidia".as_ptr().cast());
            SYSFS_NVIDIA_LINKED = false;
        }
        let class = ptr::replace(&raw mut nv_rs_compat_class, ptr::null_mut());
        if ptr::replace(&raw mut nv_rs_compat_gpu_registered, false) {
            b::cdev_del(&raw mut COMPAT_GPU_CDEV);
            b::unregister_chrdev_region(COMPAT_GPU, MAX_GPUS as u32);
        }
        if ptr::replace(&raw mut COMPAT_CONTROL_REGISTERED, false) {
            b::device_destroy(class, COMPAT_CTL);
            b::cdev_del(&raw mut COMPAT_CONTROL_CDEV);
            b::unregister_chrdev_region(COMPAT_CTL, 1);
        }
        if !class.is_null() {
            b::class_destroy(class);
        }
    }
}

unsafe fn configure(state: *mut c_void) {
    unsafe {
        nv_rs_gpu_nice_init();
        nv_rs_gpu_nice_set_policy(
            state.cast(),
            i32::from(ptr::read_volatile(&raw const nv_rs_rmapi_nice_auto) != 0),
            i32::from(ptr::read_volatile(&raw const nv_rs_rmapi_desktop_boost) != 0),
            1,
            false,
        );
        let bridge = b::pci_get_class(b::PCI_CLASS_BRIDGE_HOST << 8, ptr::null_mut());
        if !bridge.is_null() {
            nv_rs_rmapi_set_host_bridge(state.cast(), (*bridge).vendor, (*bridge).device);
            b::pci_dev_put(bridge);
        }
        nv_rs_rmapi_probe_cpu_info(state);
        nv_rs_rmapi_set_force_p2p(state.cast(), ptr::read(&raw const nv_rs_rmapi_force_p2p));
        let abi = ptr::read(&raw const nv_rs_rmapi_gsp_abi);
        if !nv_rs_rmapi_set_gsp_abi(abi) {
            b::_printk(
                c"\x014nvidia_rs: gsp_abi=%u is not 580 or 620, keeping the default GSP-RM ABI\n"
                    .as_ptr()
                    .cast(),
                abi,
            );
        }
        #[cfg(not(nv_rs_rmapi_edu))]
        {
            let want = crate::gsp_native::nv_rs_ga10x_gsp_rm();
            if let Some(selected) = crate::rmapi_node::nv_rs_profile_select(want.to_bytes()) {
                let version = &mut *(&raw mut PROFILE_VERSION);
                let len = selected.version.len().min(version.len() - 1);
                for (slot, &byte) in version.iter_mut().zip(selected.version.as_bytes()).take(len) {
                    ptr::write_volatile(slot, byte);
                }
                version[len] = 0;
                b::_printk(
                    c"\x016nvidia_rs: ga10x_gsp_rm=%s: driver profile %s\n"
                        .as_ptr()
                        .cast(),
                    want.as_ptr(),
                    (&raw const PROFILE_VERSION).cast::<c_char>(),
                );
                if !selected.ga10x_installed {
                    b::_printk(
                        c"\x014nvidia_rs: selected driver profile firmware is not installed\n"
                            .as_ptr()
                            .cast(),
                    );
                }
                if selected.gb20x_missing {
                    kernel::pr_warn!("selected driver profile lacks installed GB20x FMC and bootloader files in nvidia/gb202/gsp/\n");
                }
                if selected.open_items != 0 {
                    b::_printk(
                        c"\x014nvidia_rs: driver profile %s has %u open items including inherited items. See reports/driver-profiles or run tools/driver_profile.py report %s\n"
                            .as_ptr()
                            .cast(),
                        (&raw const PROFILE_VERSION).cast::<c_char>(),
                        selected.open_items,
                        (&raw const PROFILE_VERSION).cast::<c_char>(),
                    );
                }
            }
        }
        nv_rs_rmapi_set_strict_version_check(ptr::read(&raw const nv_rs_rmapi_strict_version));
        let version = ptr::read(&raw const nv_rs_rmapi_driver_version);
        let version = if version.is_null() {
            c""
        } else {
            CStr::from_ptr(version.cast())
        };
        nv_rs_rmapi_set_driver_version(version.as_ptr().cast(), version.to_bytes().len());
        #[cfg(all(nv_rs_unified, not(nv_rs_edu_guest)))]
        if !crate::rmapi_node::nv_rs_rmapi_driver_version_supported() {
            b::_printk(
                c"\x013nvidia_rs: driver_version=%s is unsupported by this GSP ABI; device opens will fail with -EPROTO\n".as_ptr().cast(),
                version.as_ptr(),
            );
        }
    }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_node_init() -> i32 {
    #[cfg(nv_rs_unified)]
    super::rmapi_host_dma::init();
    super::rmapi_platform_mmap::nv_rs_rmapi_platform_mappings_init();
    #[cfg(all(nv_rs_unified, not(nv_rs_rmapi_edu)))]
    super::rmapi_bar1_dynamic::init();
    unsafe {
        let size = nv_rs_rmapi_state_size();
        let align = nv_rs_rmapi_state_align();
        if align > b::ARCH_KMALLOC_MINALIGN || size > 8 * 1024 * 1024 {
            return EINVAL;
        }
        let state = allocate_zeroed(size, align);
        if state.is_null() {
            return ENOMEM;
        }
        let status = nv_rs_rmapi_init(state.cast());
        if status != 0 {
            b::kvfree(state);
            return status;
        }
        let status = super::rmapi_external::init();
        if status != 0 {
            b::kvfree(state);
            return status;
        }
        super::rmapi_globals::init();
        configure(state);
        #[cfg(not(nv_rs_rmapi_edu))]
        nv_rs_rmapi_events_init();
        ptr::write(&raw mut nv_rs_rmapi_state, state);
        #[cfg(nv_rs_unified)]
        { CONTROL.mode = crate::gpu_owner_native::params::initial_mode(); }
        let status = b::misc_register(&raw mut CONTROL);
        if status != 0 {
            ptr::write(&raw mut nv_rs_rmapi_state, ptr::null_mut());
            super::rmapi_external::drain();
            b::kvfree(state);
            return status;
        }
        if ptr::read(&raw const nv_rs_rmapi_compat_chardev) {
            compat_init();
        }
        let module = &raw mut b::__this_module.mkobj.kobj;
        if nv_rs_rmapi_owns_standard_nodes() && !(*module).parent.is_null() {
            SYSFS_NVIDIA_LINKED = b::sysfs_create_link_nowarn(
                (*module).parent, module, c"nvidia".as_ptr().cast(),
            ) == 0;
        }
        #[cfg(CONFIG_PROC_FS)]
        nv_rs_proc_init();
        #[cfg(all(nv_rs_unified, not(nv_rs_rmapi_edu)))]
        super::rmapi_pages::wb::init(nv_rs_rmapi_gsp_abi, &*(&raw const PROFILE_VERSION));
        0
    }
}

unsafe fn drain_allocations() {
    unsafe {
        let leaked = nv_rs_alloc_reg_total_pages();
        if leaked != 0 {
            b::_printk(
                c"\x013nvidia_rs: rmapi memory: %llu pages still allocated at node exit\n"
                    .as_ptr()
                    .cast(),
                leaked,
            );
        }
        loop {
            let mut charge = 0;
            let allocation = nv_rs_alloc_reg_pop_any(&mut charge);
            if allocation.is_null() {
                break;
            }
            nv_rs_rmapi_alloc_destroy(allocation.cast(), charge);
        }
        nv_rs_alloc_reg_release_storage();
    }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_node_exit() {
    unsafe {
        let state = ptr::read(&raw const nv_rs_rmapi_state);
        if state.is_null() {
            return;
        }
        #[cfg(not(nv_rs_rmapi_edu))]
        nv_rs_rmapi_events_stop();
        nv_rs_gpu_nice_stop_scheduling();
        super::rmapi_pci_node::retire_remaining();
        #[cfg(all(nv_rs_unified, not(nv_rs_rmapi_edu)))]
        super::rmapi_bar1_lifecycle::drain_workers();
        #[cfg(CONFIG_PROC_FS)]
        nv_rs_proc_exit();
        compat_exit();
        b::misc_deregister(&raw mut CONTROL);
        nv_rs_gpu_nice_join();
        let close = nv_rs_rmapi_close(state.cast(), u64::MAX);
        if close != 0 {
            b::_printk(c"\x013nvidia_rs: RMAPI shutdown retained unconfirmed GPU backing (%d)\n".as_ptr().cast(), close);
            return;
        }
        drain_allocations();
        super::rmapi_external::drain();
        nv_rs_rmapi_pool_exit();
        b::kvfree(state);
        ptr::write(&raw mut nv_rs_rmapi_state, ptr::null_mut());
        let leaked = nv_rs_rmapi_kvalloc_count();
        if leaked != 0 {
            b::_printk(
                c"\x013nvidia_rs: rmapi slab: %lld dynamic allocations still live at node exit\n"
                    .as_ptr()
                    .cast(),
                leaked,
            );
        }
    }
}

// Internal allocation registry calls use the Rust definition in this crate.
#[cfg(nv_rs_unified)]
use crate::rmapi_node::memory_os::{
    nv_rs_alloc_reg_pop_any, nv_rs_alloc_reg_release_storage, nv_rs_alloc_reg_total_pages,
};

// Standalone FFI declarations for individually compiled oracle and guest modules.
#[cfg(not(nv_rs_unified))]
unsafe extern "C" {
    fn nv_rs_alloc_reg_total_pages() -> u64;
    fn nv_rs_alloc_reg_pop_any(charge: *mut u64) -> *mut Allocation;
    fn nv_rs_alloc_reg_release_storage();
}
