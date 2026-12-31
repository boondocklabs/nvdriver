// SPDX-License-Identifier: MIT

//! RMAPI PCI and platform slot publication and teardown.

use core::{ffi::c_void, mem, ptr, sync::atomic::{AtomicU32, Ordering}};
use kernel::{bindings as b, task::Task};

use super::{
    gpu_node, nv_rs_rmapi_gpu_operations, rmapi_device_state::DeviceLock,
    GpuNode, NodeLock, MAX_GPUS,
};

#[cfg(CONFIG_PROC_FS)]
use super::rmapi_proc_gpu::nv_rs_rmapi_proc_gpu_register;

const ENODEV: i32 = -(b::ENODEV as i32);
const ENOENT: i32 = -(b::ENOENT as i32);
const EEXIST: i32 = -(b::EEXIST as i32);
const ENOSPC: i32 = -(b::ENOSPC as i32);
const COMPAT_MAJOR: u32 = 195;
type Reader = unsafe extern "C" fn(*mut c_void, u64, *mut u32) -> i32;
type Release = unsafe extern "C" fn(*mut c_void);

/// Read GP104's copy-engine configuration while the RMAPI caller holds its node lock.
/// # Safety
/// `value` must point to a writable word, and the caller must hold the RMAPI lock.
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_gp104_ce_config(gpu_id: u32, value: *mut u32) -> bool {
    for index in 0..MAX_GPUS {
        let node = unsafe { &*super::gpu_node(index) };
        if node.live && node.gpu_id == gpu_id {
            if let Some(read32) = node.read32 {
                return unsafe { read32(node.cookie, 0x104034, value) == 0 };
            }
        }
    }
    false
}

#[cfg(nv_rs_unified)]
type Gpu = crate::rmapi_node::RmapiGpu;
#[cfg(not(nv_rs_unified))]
#[repr(C)]
struct Gpu {
    domain: u32,
    bus: u8,
    slot: u8,
    function: u8,
    reserved: u8,
    vendor: u16,
    device: u16,
    irq: u32,
    bar0: u64,
    bar0_size: u64,
    bar1: u64,
    bar1_size: u64,
    bar2: u64,
    bar2_size: u64,
    subsystem_vendor: u16,
    subsystem: u16,
    revision: u8,
    boot0: u32,
    pci_class: u32,
}

#[allow(improper_ctypes)]
unsafe extern "C" {
    static mut nv_rs_compat_class: *mut b::class;
    static mut nv_rs_compat_gpu_registered: bool;
    static mut nv_rs_rmapi_owner_wq: b::wait_queue_head;
    fn nv_rs_rmapi_gpu_add(state: *mut c_void, gpu: *const Gpu) -> i32;
    fn nv_rs_rmapi_gpu_minor(state: *mut c_void, domain: u32, bus: u8, slot: u8) -> i32;
    fn nv_rs_rmapi_gpu_remove(state: *mut c_void, domain: u32, bus: u8, slot: u8) -> i32;
    fn nv_rs_gpu_slot_activate(minor: u32, gpu: u32, bar0: u64, len0: u64, bar1: u64, len1: u64) -> u32;
    fn nv_rs_gpu_slot_deactivate(minor: u32) -> u32;
    fn nv_rs_modeset_register_gpu(gpu: u32, domain: u32, bus: u8, slot: u8, function: u8, dev: *mut c_void) -> bool;
    fn nv_rs_modeset_unregister_gpu(gpu: u32) -> bool;
    fn nv_rs_modeset_retire_gpu(gpu: u32) -> bool;
    fn nv_rs_rmapi_revoke_gpu_userd(minor: i32, generation: u32);
    #[cfg(not(nv_rs_unified))]
    fn nv_rs_gpu_owner_runtime_join(owner: *mut c_void) -> i32;
    fn nv_rs_uvm_unmap_gpu_dev(device: *mut b::device);
    #[cfg(CONFIG_PROC_FS)]
    fn proc_remove(entry: *mut b::proc_dir_entry);
}

// A slot stays reserved while its miscdevice and callbacks are being retired.
// Changes to this mask are serialized by RMAPI.
static RESERVED: AtomicU32 = AtomicU32::new(0);

const PLATFORM_ADDRESS: Address = Address { domain: 0xffff, bus: 0, slot: 0, function: 0 };

#[cfg(all(CONFIG_HWMON, CONFIG_COMMON_CLK, CONFIG_RESET_CONTROLLER, CONFIG_PM))]
pub(crate) fn platform_gpu_id() -> u32 {
    PLATFORM_ADDRESS.id()
}

struct Registration {
    owner: *mut c_void,
    device: *mut b::device,
    pdev: *mut b::pci_dev,
    dma_bits: u8,
    reader: Option<Reader>,
    cookie: *mut c_void,
}

struct Address {
    domain: u32,
    bus: u8,
    slot: u8,
    function: u8,
}

impl Address {
    unsafe fn from_device(pdev: *mut b::pci_dev) -> Self {
        unsafe {
            let bus = (*pdev).bus;
            #[cfg(CONFIG_PCI_DOMAINS_GENERIC)]
            let domain = (*bus).domain_nr as u32;
            #[cfg(all(CONFIG_PCI_DOMAINS, not(CONFIG_PCI_DOMAINS_GENERIC), target_arch = "x86_64"))]
            let domain = (*(*bus).sysdata.cast::<b::pci_sysdata>()).domain as u32;
            #[cfg(not(any(CONFIG_PCI_DOMAINS_GENERIC, all(CONFIG_PCI_DOMAINS, target_arch = "x86_64"))))]
            let domain = 0;
            Self {
                domain,
                bus: (*bus).number,
                slot: ((*pdev).devfn >> 3) as u8,
                function: ((*pdev).devfn & 7) as u8,
            }
        }
    }

    fn id(&self) -> u32 {
        ((self.domain & 0xffff) << 16) | (u32::from(self.bus) << 8) | u32::from(self.slot)
    }

    fn minor(&self, lock: &NodeLock) -> u32 {
        unsafe { nv_rs_rmapi_gpu_minor(lock.state().cast(), self.domain, self.bus, self.slot) as u32 }
    }

    fn remove(&self, lock: &NodeLock) {
        unsafe { nv_rs_rmapi_gpu_remove(lock.state().cast(), self.domain, self.bus, self.slot) };
    }
}

unsafe fn resource(pdev: *mut b::pci_dev, index: usize) -> (u64, u64) {
    unsafe {
        let resource = (&raw const (*pdev).resource).cast::<b::resource>().add(index);
        let (start, end) = ((*resource).start, (*resource).end);
        let size = if start == 0 && end == 0 { 0 } else { end.wrapping_sub(start).wrapping_add(1) };
        (start, size)
    }
}

impl Gpu {
    unsafe fn from_device(pdev: *mut b::pci_dev, address: &Address, boot0: u32) -> Self {
        unsafe {
            let (bar0, bar0_size) = resource(pdev, 0);
            use crate::pci_adapter_native::GpuBar;
            let (bar1, bar1_size) = resource(pdev, GpuBar::Video.resource_index(pdev));
            let (bar2, bar2_size) = resource(pdev, GpuBar::Instance.resource_index(pdev));
            #[cfg(nv_rs_unified)]
            let primary = crate::pci_adapter_native::rom_shadowed(pdev)
                || crate::pci_adapter_native::firmware_console_size(pdev) != 0;
            #[cfg(not(nv_rs_unified))]
            let primary = false;
            #[cfg(CONFIG_IOMMU_API)]
            let translating = {
                let domain = b::iommu_get_domain_for_dev(&raw mut (*pdev).dev);
                !domain.is_null() && (*domain).type_ != b::IOMMU_DOMAIN_IDENTITY
            };
            #[cfg(not(CONFIG_IOMMU_API))]
            let translating = false;
            Self {
                domain: address.domain, bus: address.bus, slot: address.slot, function: address.function,
                reserved: u8::from(primary) | (u8::from(translating) << 1),
                vendor: (*pdev).vendor, device: (*pdev).device, irq: (*pdev).irq,
                bar0, bar0_size, bar1, bar1_size, bar2, bar2_size,
                subsystem_vendor: (*pdev).subsystem_vendor, subsystem: (*pdev).subsystem_device,
                revision: (*pdev).revision, boot0, pci_class: (*pdev).class,
            }
        }
    }
}

fn compat_device_number(minor: u32) -> b::dev_t {
    (COMPAT_MAJOR << b::MINORBITS) | minor
}

fn compat_class() -> Option<*mut b::class> {
    unsafe {
        let class = ptr::read(&raw const nv_rs_compat_class);
        (ptr::read(&raw const nv_rs_compat_gpu_registered) && !class.is_null()).then_some(class)
    }
}

unsafe fn publish(node: *mut GpuNode, minor: u32, registration: &Registration, gpu: &Gpu, gpu_id: u32) {
    unsafe {
        (*node).misc = mem::zeroed();
        let name = (&raw mut (*node).name).cast::<_>();
        b::snprintf(name, 32, c"nvidia-rs-rmapi-gpu%d".as_ptr().cast(), minor as i32);
        (*node).misc.minor = b::MISC_DYNAMIC_MINOR as i32;
        (*node).misc.name = name;
        (*node).misc.fops = &raw const nv_rs_rmapi_gpu_operations;
        (*node).misc.mode = 0o666;
        #[cfg(nv_rs_unified)]
        { (*node).misc.mode = crate::gpu_owner_native::params::initial_mode(); }
        (*node).read32 = registration.reader;
        (*node).release = None;
        (*node).cookie = registration.cookie;
        (*node).minor_index = minor as i32;
        (*node).generation = nv_rs_gpu_slot_activate(minor, gpu_id, gpu.bar0, gpu.bar0_size, gpu.bar1, gpu.bar1_size);
        // NodeLock serializes the teardown ledger. Read the DSN before taking DeviceLock.
        #[cfg(nv_rs_unified)]
        let restore = if registration.pdev.is_null() {
            None
        } else {
            crate::ga10x::pending_tgp_restore_for_probe(b::pci_get_dsn(registration.pdev))
        };
        let _device = DeviceLock::lock();
        #[cfg(nv_rs_unified)]
        {
            use crate::nv_rs_core::gpu::nvpcf::{TgpPublication, LAPTOP_TGP_STATUS_RESTORE_PENDING};
            (*node).tgp = restore.map_or_else(TgpPublication::default, |last_status| TgpPublication {
                state: LAPTOP_TGP_STATUS_RESTORE_PENDING, last_status, rollback_owned: true,
                ..TgpPublication::default()
            });
        }
        (*node).owner = registration.owner;
        (*node).pdev = registration.pdev;
        #[cfg(nv_rs_unified)]
        (*node).rtd3.store(!registration.pdev.is_null() && crate::pci_adapter_native::rtd3::delay().is_some(), Ordering::Release);
        (*node).device = registration.device;
        (*node).device_id = gpu.device;
        (*node).dma_bits = registration.dma_bits;
        (*node).irq = gpu.irq;
        (*node).gpu_id = gpu_id;
        (*node).boot0 = gpu.boot0;
        (*node).idle_pstate_mode.store(0, Ordering::Relaxed);
        (*node).idle_pstate_transitions.store(0, Ordering::Relaxed);
        (*node).idle_pstate_total_secs.store(0, Ordering::Relaxed);
        (*node).power_cap_mw.store(0, Ordering::Relaxed);
        (*node).tensor_fp32_rate.store(0, Ordering::Relaxed);
        (*node).pascal_userd_gpu = matches!((gpu.boot0 >> 20) & 0x1ff, 0x130 | 0x134);
        (*node).userd_runtime_live = false;
        #[cfg(nv_rs_unified)]
        {
            (*node).mapping_state = super::rmapi_sleep_io::State::Active;
            (*node).dyn_bar1_live = false;
            (*node).dyn_bar1_lost = false;
            (*node).static_bar1_end = None;
            #[cfg(not(nv_rs_rmapi_edu))]
            { (*node).bar1 = super::rmapi_bar1_lifecycle::Lifecycle::new((*node).generation); }
        }
        (*node).userd_pm_lost = false;
        #[cfg(nv_rs_unified)]
        super::rmapi_pgraph_rc::publish_chip(minor as usize, gpu_id, gpu.boot0);
        (*node).live = true;
    }
}

unsafe fn add_gpu(address: &Address, gpu: &Gpu, registration: &Registration) -> i32 {
    unsafe {
        let lock = NodeLock::uninterruptible();
        if lock.state().is_null() {
            return ENODEV;
        }
        if (address.minor(&lock) as usize) < MAX_GPUS {
            return EEXIST;
        }
        // Removed nodes leave the registry before their worker joins. The RM
        // telemetry slots and event records are keyed by GPU id, not minor.
        if reserved_gpu_id(&lock, address.id()) {
            return -(b::EBUSY as i32);
        }
        #[cfg(nv_rs_unified)]
        let minor = crate::rmapi_node::register_gpu(
            &mut *lock.state().cast::<crate::rmapi_node::Node>(), gpu, RESERVED.load(Ordering::Relaxed),
        );
        #[cfg(not(nv_rs_unified))]
        let minor = nv_rs_rmapi_gpu_add(lock.state().cast(), gpu);
        if minor < 0 {
            return minor;
        }
        if minor as usize >= MAX_GPUS || RESERVED.load(Ordering::Relaxed) & (1 << minor) != 0 {
            address.remove(&lock);
            return ENOSPC;
        }

        #[cfg(nv_rs_unified)]
        if !registration.pdev.is_null() {
            use crate::nv_rs_core::rmapi::gpu::{self, PciePort};
            let mut ports = [PciePort::default(); 2];
            let mut endpoint = registration.pdev;
            for port in &mut ports {
                // SAFETY: PCI probe pins the device and the upstream bridges.
                let Some(bus) = (*endpoint).bus.as_ref() else { break };
                endpoint = bus.self_;
                let Some(bridge) = endpoint.as_ref() else { break };
                *port = PciePort {
                    vendor: bridge.vendor, device: bridge.device,
                    id: Address::from_device(endpoint).id(),
                };
            }
            let multi = gpu::is_multi_gpu_board(
                u32::from(gpu.device) << 16 | u32::from(gpu.vendor),
                u32::from(gpu.subsystem) << 16 | u32::from(gpu.subsystem_vendor),
            );
            let state = &mut *lock.state().cast::<crate::rmapi_node::Node>();
            state.gpus.set_board_id(address.id(), gpu::board_id(address.id(), multi, ports));
        }
        RESERVED.fetch_or(1 << minor, Ordering::Relaxed);
        let node = gpu_node(minor as usize);
        publish(node, minor as u32, registration, gpu, address.id());
        #[cfg(all(nv_rs_unified, not(nv_rs_rmapi_edu)))]
        super::rmapi_pages::wb::observe(minor as u32, Some(gpu.boot0));
        drop(lock);

        // misc_open can enter RMAPI as soon as Linux publishes the device.
        let status = b::misc_register(&raw mut (*node).misc);
        if status != 0 {
            let lock = NodeLock::uninterruptible();
            let retiring = Retiring::take(minor as u32, &lock);
            address.remove(&lock);
            drop(lock);
            // A runtime start can race publication even when misc registration fails.
            // No misc device or proc entries were installed in this path.
            if let Some(retiring) = retiring {
                retiring.join_runtime(registration.device);
                retiring.release_minor();
            }
            return status;
        }
        let device = registration.device;
        if let Some(class) = compat_class() {
            let created = b::device_create(
                class, device, compat_device_number(minor as u32), ptr::null_mut(),
                c"nvidia%d".as_ptr().cast(), minor,
            );
            if created.addr() >= usize::MAX.wrapping_sub(4094) {
                b::_printk(
                    c"\x014nvidia_rs: compat /dev/nvidia%d device_create failed (%ld)\n".as_ptr().cast(),
                    minor, created.addr() as isize,
                );
            }
        }
        nv_rs_modeset_register_gpu(address.id(), address.domain, address.bus, address.slot, address.function, device.cast());
        #[cfg(CONFIG_PROC_FS)]
        nv_rs_rmapi_proc_gpu_register(node, address.domain, address.bus, address.slot, address.function);
        minor
    }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_node_gpu_add(pdev: *mut b::pci_dev, boot0: u32) -> i32 {
    unsafe { add_owned(pdev, boot0, ptr::null_mut()) }
}

pub(crate) unsafe fn add_owned(pdev: *mut b::pci_dev, boot0: u32, owner: *mut c_void) -> i32 {
    unsafe {
        let address = Address::from_device(pdev);
        let gpu = Gpu::from_device(pdev, &address, boot0);
        add_gpu(&address, &gpu, &Registration {
            owner, device: &raw mut (*pdev).dev, pdev, dma_bits: 0,
            reader: None, cookie: ptr::null_mut(),
        })
    }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_platform_add(
    device: *mut b::device, boot0: u32, chip: u16, irq: u32, dma_bits: u8,
    bars: *const [u64; 4], reader: Reader, cookie: *mut c_void,
) -> i32 {
    let [bar0, bar0_size, bar1, bar1_size] = unsafe { bars.read() };
    let gpu = Gpu {
        domain: PLATFORM_ADDRESS.domain, bus: PLATFORM_ADDRESS.bus, slot: PLATFORM_ADDRESS.slot,
        function: PLATFORM_ADDRESS.function, reserved: 0, vendor: 0x10de, device: chip, irq,
        bar0, bar0_size, bar1, bar1_size, bar2: 0, bar2_size: 0, subsystem_vendor: 0x10de,
        subsystem: chip, revision: boot0 as u8, boot0, pci_class: 0,
    };
    unsafe { add_gpu(&PLATFORM_ADDRESS, &gpu, &Registration {
        owner: ptr::null_mut(),
        device, pdev: ptr::null_mut(), dma_bits, reader: Some(reader), cookie,
    }) }
}

fn live_node(lock: &NodeLock, address: &Address) -> Result<*mut GpuNode, i32> {
    if lock.state().is_null() {
        return Err(ENODEV);
    }
    let minor = address.minor(lock) as usize;
    if minor >= MAX_GPUS {
        return Err(ENOENT);
    }
    let node = unsafe { gpu_node(minor) };
    if unsafe { !(*node).live } {
        return Err(ENOENT);
    }
    Ok(node)
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_node_gpu_reader(
    device: *mut b::pci_dev, read32: Option<Reader>, release: Option<Release>, cookie: *mut c_void,
) -> i32 {
    let lock = NodeLock::uninterruptible();
    let result = live_node(&lock, &unsafe { Address::from_device(device) });
    match result {
        Err(error) => error,
        Ok(node) => {
            unsafe {
                (*node).read32 = read32;
                (*node).release = release;
                (*node).cookie = cookie;
            }
            0
        }
    }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_node_gpu_runtime(device: *mut b::pci_dev, owner: *mut c_void) -> i32 {
    let lock = NodeLock::uninterruptible();
    let result = live_node(&lock, &unsafe { Address::from_device(device) });
    match result {
        Err(error) => error,
        Ok(node) => {
            let _device = DeviceLock::lock();
            unsafe { (*node).owner = owner };
            0
        }
    }
}

struct Retiring {
    #[cfg(nv_rs_unified)]
    function: u8,
    minor: u32,
    node: *mut GpuNode,
    generation: u32,
    owner: *mut c_void,
    release: Option<Release>,
    cookie: *mut c_void,
    #[cfg(CONFIG_PROC_FS)]
    proc_entries: [*mut b::proc_dir_entry; 2],
}

impl Retiring {
    unsafe fn take(minor: u32, _lock: &NodeLock) -> Option<Self> {
        if minor as usize >= MAX_GPUS {
            return None;
        }
        unsafe {
            let node = gpu_node(minor as usize);
            if !(*node).live {
                return None;
            }
            #[cfg(nv_rs_unified)]
            let function;
            let owner = {
                let _device = DeviceLock::lock();
                // Capture the function before detaching the PCI device. The RM
                // id alone cannot distinguish two functions at the same slot.
                #[cfg(nv_rs_unified)]
                {
                    function = (*node).pdev.as_ref().map_or(0, |dev| (dev.devfn & 7) as u8);
                }
                (*node).live = false;
                #[cfg(nv_rs_unified)]
                super::rmapi_pgraph_rc::publish_chip(minor as usize, 0, 0);
                (*node).pdev = ptr::null_mut();
                (*node).device = ptr::null_mut();
                mem::replace(&mut (*node).owner, ptr::null_mut())
            };
            #[cfg(all(nv_rs_unified, not(nv_rs_rmapi_edu)))]
            super::rmapi_pages::wb::observe(minor, None);
            let generation = mem::replace(&mut (*node).generation, nv_rs_gpu_slot_deactivate(minor));
            (*node).read32 = None;
            Some(Self {
                #[cfg(nv_rs_unified)]
                function,
                minor, node, generation, owner,
                release: (*node).release.take(),
                cookie: mem::replace(&mut (*node).cookie, ptr::null_mut()),
                #[cfg(CONFIG_PROC_FS)]
                proc_entries: [
                    mem::replace(&mut (*node).proc_dir, ptr::null_mut()),
                    mem::replace(&mut (*node).caps_dir, ptr::null_mut()),
                ],
            })
        }
    }

    unsafe fn join_runtime(&self, device: *mut b::device) {
        super::rmapi_platform_mmap::revoke(self.minor, self.generation);
        #[cfg(all(nv_rs_unified, not(nv_rs_rmapi_edu)))]
        super::rmapi_bar1_dynamic::revoke_minor(self.minor, self.generation);
        unsafe {
            nv_rs_rmapi_revoke_gpu_userd(self.minor as i32, self.generation);
            let mut entry = mem::MaybeUninit::<b::wait_queue_entry>::uninit();
            let queue = &raw mut nv_rs_rmapi_owner_wq;
            b::init_wait_entry(entry.as_mut_ptr(), 0);
            loop {
                b::prepare_to_wait_event(queue, entry.as_mut_ptr(), b::TASK_UNINTERRUPTIBLE as i32);
                if (*self.node).runtime_start_users.load(Ordering::Acquire) == 0 {
                    break;
                }
                b::schedule();
            }
            b::finish_wait(queue, entry.as_mut_ptr());
            #[cfg(nv_rs_unified)]
            let error = self.owner.cast::<crate::gpu_owner_native::Owner>().as_ref()
                .map_or(0, crate::gpu_owner_native::runtime::drain_before_remove);
            #[cfg(not(nv_rs_unified))]
            let error = nv_rs_gpu_owner_runtime_join(self.owner);
            if error != 0 && !device.is_null() {
                b::_dev_warn(device, c"runtime worker teardown reported error during remove (%d)\n".as_ptr().cast(), error);
            }
            #[cfg(nv_rs_unified)]
            {
                let lock = NodeLock::uninterruptible();
                let gpu_id = (*self.node).gpu_id;
                if let Some(state) = lock.state().cast::<crate::rmapi_node::Node>().as_ref() {
                    // The unbounded join completes even when the worker reports
                    // an error. Keep a replacement function's facts intact.
                    if crate::rmapi_node::inforom::gp100_inforom_pci_function(state, gpu_id)
                        != Some(self.function)
                    {
                        crate::rmapi_node::inforom::retire_inforom(gpu_id, self.function);
                    }
                    if error == 0 {
                        crate::rmapi_node::reclaim_hbm_slot(state, gpu_id);
                    }
                }
            }
        }
    }

    unsafe fn deregister(self) {
        unsafe {
            #[cfg(CONFIG_PROC_FS)]
            for entry in self.proc_entries {
                if !entry.is_null() {
                    proc_remove(entry);
                }
            }
            if let Some(class) = compat_class() {
                b::device_destroy(class, compat_device_number(self.minor));
            }
            b::misc_deregister(&raw mut (*self.node).misc);
            if let Some(release) = self.release {
                release(self.cookie);
            }
            self.release_minor();
        }
    }

    unsafe fn release_minor(self) {
        let _lock = NodeLock::uninterruptible();
        // SAFETY: RESERVED pins the node and its identity until this point.
        unsafe {
            #[cfg(nv_rs_unified)]
            crate::rmapi_node::release_gpu_telemetry((*self.node).gpu_id);
            RESERVED.fetch_and(!(1u32 << self.minor), Ordering::Relaxed);
        }
    }
}

/// Returns whether a minor was retired, including its runtime join and telemetry cleanup.
unsafe fn remove_gpu(address: &Address, device: *mut b::device, retire_inline: bool) -> bool {
    unsafe {
        if NodeLock::uninterruptible().state().is_null() {
            return false;
        }
        // Modeset clients must be told before tearing down GSP, DMA, and RM.
        if nv_rs_modeset_unregister_gpu(address.id()) {
            // A close can re-enter the node, so never wait under NodeLock.
            while !nv_rs_modeset_retire_gpu(address.id()) {
                b::msleep(500);
            }
        }
        let retiring = {
            let lock = NodeLock::uninterruptible();
            let minor = address.minor(&lock);
            address.remove(&lock);
            Retiring::take(minor, &lock)
        };
        if let Some(retiring) = &retiring {
            retiring.join_runtime(device);
        }
        if retire_inline {
            unmap_device_dma(device);
        }
        if let Some(retiring) = retiring {
            retiring.deregister();
            return true;
        }
        false
    }
}

/// # Safety
/// PCI pins this device for the duration of its remove callback.
pub(crate) unsafe fn remove_pci_node(pdev: *mut b::pci_dev) -> Option<u32> {
    // SAFETY: the callback owns this live PCI device.
    unsafe {
        let address = Address::from_device(pdev);
        let retired = remove_gpu(&address, &raw mut (*pdev).dev, cfg!(nv_rs_rmapi_edu));
        (!retired).then(|| address.id())
    }
}

fn reserved_gpu_id(_lock: &NodeLock, gpu_id: u32) -> bool {
    let reserved = RESERVED.load(Ordering::Relaxed);
    // A replacement or another PCI function can use the same RM GPU id.
    // Include a retiring node until its own startup drain and join finish.
    for i in 0..MAX_GPUS {
        // SAFETY: the node lock protects all reserved slots and GPU identities.
        if reserved & (1 << i) != 0 && unsafe { (*gpu_node(i)).gpu_id == gpu_id } {
            return true;
        }
    }
    false
}

#[cfg(nv_rs_unified)]
pub(crate) fn release_unpublished_telemetry(gpu_id: u32) {
    let lock = NodeLock::uninterruptible();
    if !reserved_gpu_id(&lock, gpu_id) {
        crate::rmapi_node::release_gpu_telemetry(gpu_id);
    }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_node_gpu_remove(pdev: *mut b::pci_dev) {
    // SAFETY: the PCI callback holds the device reference.
    let _ = unsafe { remove_pci_node(pdev) };
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_platform_remove(device: *mut b::device) {
    unsafe { remove_gpu(&PLATFORM_ADDRESS, device, true) };
}

#[no_mangle]
unsafe extern "C" fn nv_rs_rmapi_handle_rc_fault(gpu: u32, instance: u64, address: u64, xid: u32) -> u32 {
    let lock = NodeLock::uninterruptible();
    if lock.state().is_null() || instance == 0 {
        return 0;
    }
    // SAFETY: NodeLock pins this GPU and serializes the engine table.
    #[cfg(nv_rs_unified)]
    let crate::rmapi_node::FaultRecovery { channel, tsg, diag: diagnostics, notified, .. } =
        unsafe { crate::rmapi_node::recover_fault(gpu, instance, xid, None) };
    #[cfg(not(nv_rs_unified))]
    let (channel, tsg, diagnostics, notified) = {
        // The EDU module links its RM backing as a separate object.
        unsafe extern "Rust" {
            #[link_name = "nv_rs_rmapi_rc_recover_fault"]
            fn guest_recover(gpu: u32, instance: u64, xid: u32, cancelled: bool, channel: *mut u32,
                             tsg: *mut u32, diag: *mut u32, stale: *mut bool, retry: *mut bool) -> u32;
        }
        let (mut ch, mut tsg, mut diag) = (0, 0, [0u32; 3]);
        // SAFETY: NodeLock serializes recovery and all output buffers are live.
        let sent = unsafe {
            guest_recover(
                gpu, instance, xid, false, &mut ch, &mut tsg, diag.as_mut_ptr(),
                ptr::null_mut(), ptr::null_mut(),
            )
        };
        (ch, tsg, diag, sent)
    };
    drop(lock);
    unsafe {
        let current = Task::current_raw();
        b::_printk(
            c"\x013NVRM: Xid (PCI:%04x:%02x:%02x.0): %u, pid=%d, name=%.*s, Channel %08x, TSG %u, FaultVA 0x%llx (inst=0x%llx notified=%u gr_st=0x%x ctx=0x%x eng=0x%x)\n".as_ptr().cast(),
            gpu >> 16, (gpu >> 8) & 0xff, gpu & 0xff, xid, (*current).pid,
            b::TASK_COMM_LEN as i32, (&raw const (*current).comm).cast::<c_void>(),
            channel, tsg, address, instance, notified, diagnostics[0], diagnostics[1], diagnostics[2],
        );
    }
    notified
}

// Module removal normally retires every entry through PCI unregister first.
pub(super) unsafe fn retire_remaining() {
    for minor in 0..MAX_GPUS as u32 {
        let lock = NodeLock::uninterruptible();
        let Some(retiring) = (unsafe { Retiring::take(minor, &lock) }) else {
            continue;
        };
        drop(lock);
        unsafe {
            retiring.join_runtime(ptr::null_mut());
            retiring.deregister();
        }
    }
}

pub(crate) unsafe fn unmap_device_dma(device: *mut b::device) {
    super::rmapi_host_dma::unmap_device(device);
    unsafe { nv_rs_uvm_unmap_gpu_dev(device.cast()) };
}

#[cfg(not(nv_rs_rmapi_edu))]
pub(crate) unsafe fn retire_pci_dma(pci: *mut c_void) {
    use crate::pci_adapter_native::nv_rs_pci_device;
    let device = unsafe { nv_rs_pci_device(pci) };
    super::rmapi_host_dma::unmap_device(device.cast());
    let _uvm = crate::uvm_device_native::UvmGuard::lock();
    unsafe {
        crate::uvm_node::retire_gpu_page_trees(device);
        nv_rs_uvm_unmap_gpu_dev(device);
    }
}
