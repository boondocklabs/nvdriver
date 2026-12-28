// SPDX-License-Identifier: MIT

//! Registry of live DRM devices and their Linux parent lifetime.

use core::{
    ffi::c_void,
    mem, ptr,
    sync::atomic::{AtomicBool, Ordering},
};
use kernel::bindings as b;
use kernel::prelude::*;
#[allow(unused_imports)]
use kernel::sync::Mutex;

use crate::{
    atomic::{self, Device},
    drm_ext as d, nv_rs_drm_fbdev_enabled, nv_rs_drm_modeset_enabled, ops, Callbacks,
};

const ENODEV: i32 = -(b::ENODEV as i32);
const ENOMEM: i32 = -(b::ENOMEM as i32);

static EXITING: AtomicBool = AtomicBool::new(false);

pub(super) fn nv_rs_drm_is_exiting() -> bool {
    EXITING.load(Ordering::Acquire)
}

kernel::sync::global_lock! {
    // SAFETY: Module init initializes both mutexes before exposing callbacks.
    unsafe(uninit) static REGISTER: Mutex<()> = ();
}

kernel::sync::global_lock! {
    unsafe(uninit) static DEVICES: Mutex<DeviceList> = DeviceList::new();
}

pub(super) fn init() {
    unsafe {
        super::gem::init_tracking();
        REGISTER.init();
        DEVICES.init();
    }
}

struct DeviceList {
    head: *mut Device,
    tail: *mut Device,
}

// All links are owned by the list's DRM references, under the registry mutex.
unsafe impl Send for DeviceList {}

impl DeviceList {
    const fn new() -> Self {
        Self {
            head: ptr::null_mut(),
            tail: ptr::null_mut(),
        }
    }

    fn find(&self, gpu: u32) -> *mut Device {
        let mut device = self.head;
        unsafe {
            while !device.is_null() {
                if (*device).gpu_id == gpu {
                    return device;
                }
                device = (*device).link.next.cast();
            }
        }
        ptr::null_mut()
    }

    unsafe fn insert(&mut self, device: *mut Device) {
        unsafe {
            (*device).link.prev = self.tail.cast();
            (*device).link.next = ptr::null_mut();
            if self.tail.is_null() {
                self.head = device;
            } else {
                (*self.tail).link.next = device.cast();
            }
            self.tail = device;
        }
    }

    unsafe fn remove(&mut self, device: *mut Device) {
        unsafe {
            let previous = (*device).link.prev.cast::<Device>();
            let next = (*device).link.next.cast::<Device>();
            if previous.is_null() {
                self.head = next;
            } else {
                (*previous).link.next = next.cast();
            }
            if next.is_null() {
                self.tail = previous;
            } else {
                (*next).link.prev = previous.cast();
            }
            (*device).link.next = ptr::null_mut();
            (*device).link.prev = ptr::null_mut();
        }
    }
}

struct Unregistered(*mut Device);

impl Drop for Unregistered {
    fn drop(&mut self) {
        unsafe { free_device(self.0) };
    }
}

struct DeviceReference(*mut b::drm_device);

impl Drop for DeviceReference {
    fn drop(&mut self) {
        unsafe { b::drm_dev_put(self.0) };
    }
}

unsafe fn free_device(device: *mut Device) {
    unsafe {
        if !(*device).platform.is_null() {
            b::platform_device_unregister((*device).platform);
        }
        if !(*device).pci.is_null() {
            b::pci_dev_put((*device).pci);
        }
        if !(*device).kms.is_null() {
            (ops().close_device)((*device).kms);
        }
        ptr::drop_in_place(&raw mut (*device).master);
        b::kfree(device.cast());
    }
}

unsafe extern "C" fn destroy_managed(dev: *mut b::drm_device, data: *mut c_void) {
    unsafe {
        (*dev).dev_private = ptr::null_mut();
        free_device(data.cast());
    }
}

fn result_pointer<T>(value: *mut T) -> Result<*mut T, i32> {
    let status = value.addr() as isize;
    if (-4095..0).contains(&status) {
        Err(status as i32)
    } else {
        Ok(value)
    }
}

unsafe fn create_parent(
    device: *mut Device,
    fallback: *mut b::pci_dev,
) -> Result<*mut b::device, i32> {
    unsafe {
        let reported = (*device).caps.os_device_ptr.cast::<b::device>();
        if !reported.is_null() {
            if (*reported).bus == &raw const b::pci_bus_type {
                let pci = reported
                    .byte_sub(mem::offset_of!(b::pci_dev, dev))
                    .cast::<b::pci_dev>();
                (*device).pci = b::pci_dev_get(pci);
            }
            return Ok(reported);
        }
        if !fallback.is_null() {
            (*device).pci = b::pci_dev_get(fallback);
            return Ok(&raw mut (*(*device).pci).dev);
        }
        let info = b::platform_device_info {
            name: c"nvidia-rs-drm".as_ptr().cast(),
            id: -1,
            ..mem::zeroed()
        };
        (*device).platform = result_pointer(b::platform_device_register_full(&info))?;
        Ok(&raw mut (*(*device).platform).dev)
    }
}

// REGISTER holds off gpu_remove until the new device is on the list.
fn open_kms(device: &mut Device) -> Result<(), i32> {
    let gpu = device.gpu_id;
    // SAFETY: Both output fields belong to this unpublished, zeroed device.
    let ret = unsafe { (ops().open_device)(gpu, &mut device.kms) };
    if ret != 0 {
        device.kms = ptr::null_mut();
        // Stock also supports render nodes without NVKMS when modeset=0.
        // Even ENODEV from open_device need not mean the GPU went away.
        if nv_rs_drm_modeset_enabled() || (ops().query_bound_gpu)(gpu, &mut device.caps) != 0 {
            return Err(ret);
        }
        kernel::pr_warn!(
            "nvidia_rs_drm: no KMS device for gpu_id={:#x} ({}), registering render node only\n",
            gpu, ret
        );
        return Ok(());
    }
    // SAFETY: The successful open pins kms through free_device.
    let ret = unsafe { (ops().get_gpu_caps)(device.kms, &mut device.caps) };
    if ret != 0 {
        return Err(ret);
    }
    Ok(())
}

pub(super) fn register_gpu(gpu: u32, fallback: *mut b::pci_dev) -> i32 {
    fn status(result: Result<(), i32>) -> i32 {
        match result {
            Ok(()) => 0,
            Err(ret) => ret,
        }
    }
    status((|| unsafe {
        let _register = REGISTER.lock();
        if nv_rs_drm_is_exiting() {
            return Err(ENODEV);
        }
        if !DEVICES.lock().find(gpu).is_null() {
            return Ok(());
        }

        let device = b::__kmalloc_noprof(mem::size_of::<Device>(), b::GFP_KERNEL | b::__GFP_ZERO)
            .cast::<Device>();
        if device.is_null() {
            return Err(ENOMEM);
        }
        super::master::Master::init(&raw mut (*device).master, gpu);
        let private = Unregistered(device);
        (*device).gpu_id = gpu;
        open_kms(&mut *device)?;
        let parent = create_parent(device, fallback)?;
        let driver = &raw const super::DRM_DRIVER;
        let dev = result_pointer(b::drm_dev_alloc(driver, parent))?;
        let reference = DeviceReference(dev);
        (*device).dev = dev;
        (*dev).dev_private = device.cast();
        // The managed action owns private storage. Register it before mode
        // config so Linux cleans up all embedded KMS objects before freeing it.
        mem::forget(private);
        let ret = d::__drmm_add_action_or_reset(
            dev,
            Some(destroy_managed),
            device.cast(),
            c"nv_rs_drm_device".as_ptr().cast(),
        );
        if ret != 0 {
            return Err(ret);
        }

        if nv_rs_drm_modeset_enabled() {
            let ret = atomic::setup_kms_objects(device);
            if ret != 0 {
                return Err(ret);
            }
            // Keep firmware scanout until there is an output for the console.
            if !(*device).pci.is_null() && (*device).caps.display_present != 0
                && (*device).connectors != 0
            {
                d::aperture_remove_conflicting_pci_devices((*device).pci, (*driver).name);
            }
        }
        let ret = b::drm_dev_register(dev, 0);
        if ret != 0 {
            return Err(ret);
        }
        DEVICES.lock().insert(device);
        mem::forget(reference);
        // REGISTER keeps the published device alive while fbdev starts using vblank.
        #[cfg(CONFIG_DRM_CLIENT_SETUP)]
        if nv_rs_drm_modeset_enabled() && nv_rs_drm_fbdev_enabled() {
            d::drm_client_setup(dev, ptr::null());
        }
        let name = CStr::from_ptr((*driver).name.cast())
            .to_str()
            .unwrap_or("nvidia-rs-drm");
        pr_info!(
            "nvidia_rs_drm: registered DRM device (name={} gpu_id=0x{:x} heads={} conns={} modeset={} fbdev={})\n",
            name, gpu, (*device).heads, (*device).connectors,
            u8::from(nv_rs_drm_modeset_enabled()), u8::from(nv_rs_drm_fbdev_enabled()),
        );
        Ok(())
    })())
}

unsafe fn disconnect_device(device: *mut Device) {
    unsafe {
        let dev = (*device).dev;
        let _base = DeviceReference(dev);
        if nv_rs_drm_modeset_enabled() {
            d::drm_kms_helper_poll_disable(dev);
        }
        (*device).master.retire();
        b::drm_dev_unplug(dev);
        if nv_rs_drm_modeset_enabled() {
            d::drm_atomic_helper_shutdown(dev);
        }
        super::atomic::KmsAccess::drain(device);
        super::gem::detach_device(device);
    }
}

unsafe extern "C" fn gpu_probe(gpu: u32) {
    let ret = register_gpu(gpu, ptr::null_mut());
    if ret != 0 && ret != ENODEV {
        pr_warn!(
            "nvidia_rs_drm: failed to register probed gpu_id=0x{:x}: {}\n",
            gpu,
            ret
        );
    }
}

unsafe extern "C" fn gpu_remove(gpu: u32) {
    let _register = REGISTER.lock();
    let device = DEVICES.lock().find(gpu);
    if device.is_null() {
        return;
    }
    // Keep the device available to vblank callbacks throughout shutdown.
    // The temporary reference also keeps the list node alive until removal.
    unsafe {
        let dev = (*device).dev;
        b::drm_dev_get(dev);
        let _reference = DeviceReference(dev);
        disconnect_device(device);
        DEVICES.lock().remove(device);
    }
}

// Modesetting may wait for vblank, whose callback also takes DEVICES.
fn modeset_device(gpu: u32) -> Option<DeviceReference> {
    let registry = DEVICES.lock();
    let device = registry.find(gpu);
    if device.is_null() || !nv_rs_drm_modeset_enabled() {
        return None;
    }
    // SAFETY: Publication under DEVICES holds the original DRM reference.
    unsafe {
        let dev = (*device).dev;
        if dev.is_null() { return None; }
        b::drm_dev_get(dev);
        Some(DeviceReference(dev))
    }
}

fn send_hotplug(dev: &DeviceReference) {
    let mut index = 0;
    // SAFETY: Unplug waits for every successful enter to exit.
    unsafe {
        if b::drm_dev_enter(dev.0, &mut index) {
            d::drm_kms_helper_hotplug_event(dev.0);
            b::drm_dev_exit(index);
        }
    }
}

unsafe extern "C" fn gpu_suspend(gpu: u32) {
    if let Some(dev) = modeset_device(gpu) {
        unsafe { d::drm_kms_helper_poll_disable(dev.0) };
    }
}

unsafe extern "C" fn gpu_resume(gpu: u32) {
    if let Some(dev) = modeset_device(gpu) {
        unsafe { d::drm_kms_helper_poll_enable(dev.0) };
        send_hotplug(&dev);
    }
}

unsafe extern "C" fn hotplug(gpu: u32, _mask: u32) {
    if let Some(dev) = modeset_device(gpu) {
        send_hotplug(&dev);
    }
}

unsafe extern "C" fn vblank(gpu: u32, head: u32) {
    let registry = DEVICES.lock();
    let device = registry.find(gpu);
    if !device.is_null() && head < unsafe { (*device).heads } {
        unsafe { d::drm_crtc_handle_vblank(&raw mut (*device).crtcs[head as usize].base) };
    }
}

pub(super) static CALLBACKS: Callbacks = Callbacks {
    gpu_probe: Some(gpu_probe),
    gpu_remove: Some(gpu_remove),
    gpu_suspend: Some(gpu_suspend),
    gpu_resume: Some(gpu_resume),
    hotplug: Some(hotplug),
    vblank: Some(vblank),
};

pub(super) fn begin_shutdown() {
    let _register = REGISTER.lock();
    EXITING.store(true, Ordering::Release);
}

/// Quiesce active heads while the NVKMS vblank callback is still installed.
/// The registry lock must be dropped before DRM waits for a vblank.
pub(super) fn shutdown_heads() {
    let mut refs = [ptr::null_mut(); 32];
    let mut count = 0;
    {
        let list = DEVICES.lock();
        let mut device = list.head;
        unsafe {
            while !device.is_null() && count < refs.len() {
                let dev = (*device).dev;
                if !dev.is_null() {
                    b::drm_dev_get(dev);
                    refs[count] = dev;
                    count += 1;
                }
                device = (*device).link.next.cast();
            }
        }
    }
    for dev in refs.into_iter().take(count) {
        unsafe {
            (*atomic::device(dev)).master.retire();
            d::drm_atomic_helper_shutdown(dev);
            b::drm_dev_put(dev);
        }
    }
}

pub(super) fn destroy_devices() {
    let mut list = mem::replace(&mut *DEVICES.lock(), DeviceList::new());
    while !list.head.is_null() {
        let device = list.head;
        unsafe {
            list.remove(device);
            disconnect_device(device);
        }
    }
}

pub(super) unsafe fn fallback_id(device: *const b::pci_dev) -> u32 {
    unsafe {
        if device.is_null() {
            return 0;
        }
        let bus = (*device).bus;
        #[cfg(CONFIG_PCI_DOMAINS_GENERIC)]
        let domain = (*bus).domain_nr as u32;
        #[cfg(all(
            CONFIG_PCI_DOMAINS,
            not(CONFIG_PCI_DOMAINS_GENERIC),
            target_arch = "x86_64"
        ))]
        let domain = (*(*bus).sysdata.cast::<b::pci_sysdata>()).domain as u32;
        #[cfg(not(any(
            CONFIG_PCI_DOMAINS_GENERIC,
            all(CONFIG_PCI_DOMAINS, target_arch = "x86_64")
        )))]
        let domain = 0;
        ((domain & 0xffff) << 16) | (u32::from((*bus).number) << 8) | ((*device).devfn >> 3)
    }
}
