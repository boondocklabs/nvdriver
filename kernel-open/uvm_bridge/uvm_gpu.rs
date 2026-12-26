// SPDX-License-Identifier: MIT
//! Stock UVM GPU registration, handle maps, and PBDMA/fault polling.

use super::{
    abi::{self, *},
    handle, pointer,
};
use core::{ffi::c_void, sync::atomic::{AtomicU8, Ordering}};
#[cfg(not(nv_rs_uvm_gpu_standalone))]
use core::pin::Pin;
#[cfg(not(nv_rs_uvm_gpu_standalone))]
use kernel::{bindings as b, static_lock_class, types::Opaque};

#[cfg(nv_rs_uvm_gpu_standalone)]
use super::uvm_platform::{self, bindings as b};

const MAX_GPUS: usize = 32;
#[cfg(not(nv_rs_uvm_gpu_standalone))]
const CPU_UNBOUND: i32 = b::wq_misc_consts_WORK_CPU_UNBOUND as i32;
const PBDMA_DEVICE_INTR: u32 = 0x0080_0000;
const REPLAYABLE_FAULT_INTR: u32 = 0x0800_0000;

unsafe extern "C" {
    fn nv_rs_uvm_iface_abi_word() -> u32;
    fn nv_rs_uvm_iface_register_uvm_callbacks(cookie: usize) -> u32;
    fn nv_rs_uvm_iface_deregister_uvm_ops();
    fn nv_rs_uvm_iface_register_gpu(uuid: *const u8, info: *mut c_void) -> u32;
    fn nv_rs_uvm_iface_unregister_gpu(uuid: *const u8);
    fn nv_rs_uvm_iface_device_create(session: u64, uuid: *const u8, device: *mut u64) -> u32;
    fn nv_rs_uvm_iface_device_destroy(device: u64);
    fn nv_rs_uvm_iface_dup_address_space(
        device: u64,
        client: u32,
        user_space: u32,
        space: *mut u64,
        info: *mut c_void,
    ) -> u32;
    fn nv_rs_uvm_iface_address_space_create(
        device: u64,
        base: u64,
        size: u64,
        ats: bool,
        space: *mut u64,
        info: *mut c_void,
    ) -> u32;
    fn nv_rs_uvm_iface_address_space_destroy(space: u64) -> u32;
    fn nv_rs_uvm_iface_tsg_allocate(space: u64, params: *const c_void, tsg: *mut u64) -> u32;
    fn nv_rs_uvm_iface_tsg_destroy(tsg: u64) -> u32;
    fn nv_rs_uvm_iface_init_fault_info(
        device: u64,
        replayable: *mut u32,
        non_replayable: *mut u32,
        bar0: *mut u64,
        ring: *mut u64,
        fault_handle: *mut u32,
    ) -> u32;
}

struct Gpu {
    uuid: NvProcessorUuid,
    references: u32,
    bar0: u64,
    last_interrupt: [u32; 16],
}

impl Gpu {
    const fn new(uuid: NvProcessorUuid, references: u32) -> Self {
        Self {
            uuid,
            references,
            bar0: 0,
            last_interrupt: [0; 16],
        }
    }
}

#[derive(Clone, Copy)]
struct Mapping {
    handle: u64,
    gpu: usize,
}

struct HandleMap<const N: usize>([Option<Mapping>; N]);

impl<const N: usize> HandleMap<N> {
    const fn new() -> Self {
        Self([None; N])
    }

    fn get(&self, handle: u64) -> Option<usize> {
        self.0
            .iter()
            .flatten()
            .find(|entry| entry.handle == handle)
            .map(|entry| entry.gpu)
    }

    fn insert(&mut self, handle: u64, gpu: Option<usize>) {
        let Some(gpu) = gpu else { return };
        let slot = self
            .0
            .iter()
            .position(|slot| slot.is_some_and(|entry| entry.handle == handle))
            .or_else(|| self.0.iter().position(Option::is_none));
        if let Some(slot) = slot.and_then(|index| self.0.get_mut(index)) {
            *slot = Some(Mapping { handle, gpu });
        }
    }

    fn remove(&mut self, handle: u64) {
        if let Some(slot) = self
            .0
            .iter_mut()
            .find(|slot| slot.is_some_and(|entry| entry.handle == handle))
        {
            *slot = None;
        }
    }
}

struct Registry {
    gpus: [Gpu; MAX_GPUS],
    devices: HandleMap<64>,
    spaces: HandleMap<64>,
    tsgs: HandleMap<128>,
    // The polling worker consumes only this entry from either stock callback table.
    isr_top_half: uvmEventIsrTopHalf_t,
    polling: bool,
}

impl Registry {
    const fn new() -> Self {
        Self {
            gpus: [const { Gpu::new(NvProcessorUuid { uuid: [0; 16] }, 0) }; MAX_GPUS],
            devices: HandleMap::new(),
            spaces: HandleMap::new(),
            tsgs: HandleMap::new(),
            isr_top_half: None,
            polling: false,
        }
    }

    fn gpu(&self, uuid: NvProcessorUuid) -> Option<usize> {
        self.gpus
            .iter()
            .position(|gpu| gpu.references != 0 && gpu.uuid.uuid == uuid.uuid)
    }
}

#[cfg(not(nv_rs_uvm_gpu_standalone))]
kernel::sync::global_lock! {
    unsafe(uninit) static REGISTRY: Mutex<Registry> = Registry::new();
}

#[cfg(not(nv_rs_uvm_gpu_standalone))]
kernel::sync::global_lock! {
    unsafe(uninit) static EVENTS: Mutex<bool> = false;
}

#[cfg(not(nv_rs_uvm_gpu_standalone))]
static mut WORK: Opaque<b::delayed_work> = Opaque::uninit();

#[cfg(not(nv_rs_uvm_gpu_standalone))]
fn work() -> *mut b::delayed_work {
    Opaque::cast_into(&raw const WORK)
}

#[cfg(nv_rs_uvm_gpu_standalone)]
static REGISTRY: uvm_platform::GlobalMutex<Registry> =
    uvm_platform::GlobalMutex::new(Registry::new());

#[cfg(nv_rs_uvm_gpu_standalone)]
static EVENTS: uvm_platform::GlobalMutex<bool> = uvm_platform::GlobalMutex::new(false);

#[cfg(nv_rs_uvm_gpu_standalone)]
fn work() -> *mut b::delayed_work {
    uvm_platform::poll_work()
}

#[cfg(nv_rs_uvm_gpu_standalone)]
pub(super) fn init() {
    unsafe {
        REGISTRY.init(c"uvm_gpu_registry");
        EVENTS.init(c"uvm_event_registration");
        uvm_platform::init_poll_work(poll);
    }
}

#[cfg(not(nv_rs_uvm_gpu_standalone))]
pub(super) fn init() {
    let work = work();
    unsafe {
        REGISTRY.init();
        EVENTS.init();
        b::init_work_with_key(
            &raw mut (*work).work,
            Some(poll),
            false,
            c"nv_rs_stock_uvm_poll".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
        b::timer_init_key(
            &raw mut (*work).timer,
            Some(b::delayed_work_timer_fn),
            b::TIMER_IRQSAFE,
            c"nv_rs_stock_uvm_poll_timer".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
    }
}

fn schedule() {
    #[cfg(nv_rs_uvm_gpu_standalone)]
    uvm_platform::schedule_poll_work();
    #[cfg(not(nv_rs_uvm_gpu_standalone))]
    unsafe {
        b::queue_delayed_work_on(CPU_UNBOUND, b::system_percpu_wq, work(), 1)
    };
}

fn stop_poll() {
    REGISTRY.lock().polling = false;
    unsafe { b::cancel_delayed_work_sync(work()) };
}

pub(super) fn stop() {
    stop_poll();
}

fn set_bar0(gpu: Option<usize>, bar0: u64) {
    let Some(index) = gpu else { return };
    let mut state = REGISTRY.lock();
    let Some(gpu) = state.gpus.get_mut(index) else {
        return;
    };
    if bar0 == 0 || gpu.references == 0 {
        return;
    }
    gpu.bar0 = bar0;
    if !state.polling {
        state.polling = true;
        schedule();
    }
}

pub(super) fn set_tsg_bar0(tsg: u64, bar0: u64) {
    let gpu = REGISTRY.lock().tsgs.get(tsg);
    set_bar0(gpu, bar0);
}

unsafe fn read(bar0: u64, offset: u64) -> u32 {
    #[cfg(nv_rs_uvm_gpu_standalone)]
    return unsafe { uvm_platform::read_mmio(pointer(bar0 + offset)) };
    #[cfg(not(nv_rs_uvm_gpu_standalone))]
    unsafe {
        b::readl(pointer::<c_void>(bar0 + offset))
    }
}

unsafe fn write(bar0: u64, offset: u64, value: u32) {
    #[cfg(nv_rs_uvm_gpu_standalone)]
    unsafe {
        uvm_platform::write_mmio(pointer(bar0 + offset), value)
    };
    #[cfg(not(nv_rs_uvm_gpu_standalone))]
    unsafe {
        b::writel(value, pointer::<c_void>(bar0 + offset))
    };
}

fn log_pbdma(index: usize, fifo: usize, interrupt: u32, bar0: u64) {
    if interrupt == 0 || !super::tracing() {
        return;
    }
    let mut state = REGISTRY.lock();
    let Some(gpu) = state.gpus.get_mut(index) else {
        return;
    };
    let Some(last) = gpu.last_interrupt.get_mut(fifo) else {
        return;
    };
    if gpu.bar0 != bar0 || *last == interrupt {
        return;
    }
    *last = interrupt;
    drop(state);
    let base = fifo as u64 * 0x2000;
    trace_abi!(
        "GPU[%zu] PBDMA[%zu] intr0=%#x fifo_intr=%#x m0=%#x d0=%#x",
        index,
        fifo,
        interrupt,
        read(bar0, 0x2100),
        read(bar0, base + 0x400c0),
        read(bar0, base + 0x400c4)
    );
}

pub(super) unsafe extern "C" fn poll(_: *mut b::work_struct) {
    for index in 0..MAX_GPUS {
        let (uuid, bar0, callback) = {
            let state = REGISTRY.lock();
            if !state.polling {
                return;
            }
            let gpu = &state.gpus[index];
            if gpu.references == 0 || gpu.bar0 == 0 {
                continue;
            }
            (
                gpu.uuid,
                gpu.bar0,
                state.isr_top_half,
            )
        };
        // The last unregister clears bar0 and joins the worker before the core may unmap it.
        let pending = unsafe { read(bar0, 0x25a0) };
        if pending == u32::MAX {
            continue;
        }
        for fifo in 0..16 {
            if pending & (1 << fifo) == 0 {
                continue;
            }
            let base = fifo as u64 * 0x2000;
            let interrupt = unsafe { read(bar0, base + 0x40108) };
            if interrupt == u32::MAX {
                continue;
            }
            if interrupt & PBDMA_DEVICE_INTR != 0 {
                let method = unsafe { read(bar0, base + 0x400c0) };
                if method != u32::MAX {
                    // Clear METHOD0.VALID, then acknowledge the SW_METHOD interrupt.
                    unsafe {
                        write(bar0, base + 0x400c0, method & !0x8000_0000);
                        write(bar0, base + 0x40108, PBDMA_DEVICE_INTR);
                    }
                }
            } else {
                log_pbdma(index, fifo, interrupt, bar0);
            }
        }
        if let Some(callback) = callback {
            let get = unsafe { read(bar0, 0x100e40) };
            let put = unsafe { read(bar0, 0x100e44) };
            let intr = unsafe { read(bar0, 0x100a20) };
            if get != u32::MAX
                && put != u32::MAX
                && intr != u32::MAX
                && (get != put || intr & REPLAYABLE_FAULT_INTR != 0)
            {
                // SAFETY: The unnormalized C status type is transparent
                // over u32. The callback came from the stock C ABI table.
                #[cfg(nv_rs_uvm_kcfi_plain)]
                let callback: unsafe extern "C" fn(
                    *const NvProcessorUuid,
                ) -> super::uvm_exports::c_types::CUInt =
                    unsafe { core::mem::transmute(callback) };
                #[cfg(nv_rs_uvm_legacy_cfi)]
                unsafe {
                    super::legacy_cfi::nv_rs_uvm_legacy_call_isr(callback, &uuid)
                };
                #[cfg(not(nv_rs_uvm_legacy_cfi))]
                unsafe {
                    callback(&uuid)
                };
            }
        }
    }
    if REGISTRY.lock().polling {
        schedule();
    }
}

/// The separately compiled modules must agree before either creates resources.
pub(super) fn core_abi_ok() -> bool {
    // SAFETY: The linked module exports this constant-valued query with no preconditions.
    let core_abi = unsafe { nv_rs_uvm_iface_abi_word() };
    core_abi == u32::from(cfg!(nv_rs_uvm_abi_620))
}

// Only 620 registers events. Registration and reset serialize under EVENTS.
// Readers also cover consumers which open a session before registration.
const UNSEEN: u8 = 0;
const ABI_580: u8 = 1;
const ABI_620: u8 = 2;
static CONSUMER: AtomicU8 = AtomicU8::new(UNSEEN);

pub(super) fn consumer_abi_ok() -> bool {
    let consumer = CONSUMER.load(Ordering::Acquire);
    let expected = if cfg!(nv_rs_uvm_abi_620) { ABI_620 } else { ABI_580 };
    consumer == UNSEEN || consumer == expected
}

fn register_callbacks(isr_top_half: uvmEventIsrTopHalf_t, cookie: usize, abi: u8) -> NV_STATUS {
    let status = unsafe { nv_rs_uvm_iface_register_uvm_callbacks(cookie) };
    if status == NV_OK {
        if abi == ABI_620 || CONSUMER.load(Ordering::Relaxed) == UNSEEN {
            CONSUMER.store(abi, Ordering::Release);
        }
        REGISTRY.lock().isr_top_half = isr_top_half;
    }
    status
}

fn deregister_callbacks() {
    REGISTRY.lock().isr_top_half = None;
    stop_poll();
    unsafe { nv_rs_uvm_iface_deregister_uvm_ops() };
    CONSUMER.store(UNSEEN, Ordering::Release);
}

#[cfg(not(nv_rs_uvm_abi_620))]
uvm_abi! {
    fn nvUvmInterfaceRegisterUvmCallbacks(ops: *mut UvmOpsUvmEvents) -> NV_STATUS {
        if ops.is_null() { return NV_ERR_INVALID_ARGUMENT; }
        let _registration = EVENTS.lock();
        #[cfg(nv_rs_uvm_gcc_randstruct)]
        let callback = unsafe {
            ops.byte_add(b::NV_RS_UVM_OPS_ISR_OFFSET)
                .cast::<uvmEventIsrTopHalf_t>()
                .read()
        };
        #[cfg(not(nv_rs_uvm_gcc_randstruct))]
        let callback = unsafe { (&raw const (*ops).isrTopHalf).read() };
        register_callbacks(callback, ops.expose_provenance(), ABI_580)
    }
}

#[cfg(not(nv_rs_uvm_abi_620))]
uvm_abi! {
    fn nvUvmInterfaceDeRegisterUvmOps() {
        let _registration = EVENTS.lock();
        deregister_callbacks();
    }
}

uvm_abi! {
    fn nvUvmInterfaceRegisterUvmEvents(events: *mut UvmEventsLinux) -> NV_STATUS {
        if events.is_null() { return NV_ERR_INVALID_ARGUMENT; }
        let mut registered = EVENTS.lock();
        if *registered { return NV_ERR_IN_USE; }
        #[cfg(nv_rs_uvm_gcc_randstruct)]
        let callback = unsafe {
            events.byte_add(b::NV_RS_UVM_EVENTS_ISR_OFFSET)
                .cast::<uvmEventIsrTopHalf_t>()
                .read()
        };
        #[cfg(not(nv_rs_uvm_gcc_randstruct))]
        let callback = unsafe { (&raw const (*events).isrTopHalf).read() };
        let status = register_callbacks(callback, events.expose_provenance(), ABI_620);
        if status == NV_OK { *registered = true; }
        status
    }
}

uvm_abi! {
    fn nvUvmInterfaceDeRegisterUvmEvents() {
        let mut registered = EVENTS.lock();
        deregister_callbacks();
        *registered = false;
    }
}

uvm_abi! {
    fn nvUvmInterfaceRegisterGpu(uuid: *const NvProcessorUuid, info: *mut UvmGpuPlatformInfo) -> NV_STATUS {
        if uuid.is_null() || info.is_null() { return NV_ERR_INVALID_ARGUMENT; }
        if !consumer_abi_ok() { return NV_ERR_INVALID_STATE; }
        let status = unsafe { nv_rs_uvm_iface_register_gpu((&raw const (*uuid).uuid).cast(), info.cast()) };
        if status == NV_OK {
            unsafe {
                let pci = (*info).pci_dev;
                let limit = (*info).dma_addressable_limit;
                if !pci.is_null() && limit > u32::MAX as u64 {
                    #[cfg(nv_rs_uvm_gpu_standalone)]
                    uvm_platform::set_pci_dma_mask(pci.cast(), limit);
                    #[cfg(not(nv_rs_uvm_gpu_standalone))]
                    {
                        let device = &raw mut (*pci).dev;
                        if b::dma_set_mask(device, limit) == 0 { b::dma_set_coherent_mask(device, limit); }
                    }
                }
                let uuid = uuid.read();
                let mut state = REGISTRY.lock();
                let index = state.gpu(uuid);
                if let Some(gpu) = index.and_then(|index| state.gpus.get_mut(index)) {
                    gpu.references = gpu.references.saturating_add(1);
                } else if let Some(slot) = state.gpus.iter_mut().find(|gpu| gpu.references == 0) {
                    *slot = Gpu::new(uuid, 1);
                }
            }
        }
                trace_abi!("RegisterGpu -> st=%#x", status);
        status
    }
}

uvm_abi! {
    fn nvUvmInterfaceUnregisterGpu(uuid: *const NvProcessorUuid) {
        if uuid.is_null() { return; }
        trace_abi!("UnregisterGpu");
        let value = unsafe { uuid.read() };
        let (removed, active) = {
            let mut state = REGISTRY.lock();
            let mut removed = false;
            let index = state.gpu(value);
            if let Some(gpu) = index.and_then(|index| state.gpus.get_mut(index)) {
                gpu.references -= 1;
                if gpu.references == 0 {
                    gpu.bar0 = 0;
                    removed = true;
                }
            }
            let active = state.gpus.iter().any(|gpu| gpu.references != 0 && gpu.bar0 != 0);
            if removed && !active { state.polling = false; }
            (removed, active)
        };
        if removed {
            if active {
                unsafe { b::flush_delayed_work(work()) };
            } else {
                unsafe { b::cancel_delayed_work_sync(work()) };
                // Another GPU can publish BAR0 while cancellation joins the old poll.
                if REGISTRY.lock().polling { schedule(); }
            }
        }
        unsafe { nv_rs_uvm_iface_unregister_gpu((&raw const (*uuid).uuid).cast()) };
    }
}

uvm_abi! {
    fn nvUvmInterfaceDeviceCreate(session: uvmGpuSessionHandle, _info: *const UvmGpuInfo, uuid: *const NvProcessorUuid, device: *mut uvmGpuDeviceHandle, _partition: NvBool) -> NV_STATUS {
        if uuid.is_null() || device.is_null() { return NV_ERR_INVALID_ARGUMENT; }
        let mut id = 0;
        let status = unsafe { nv_rs_uvm_iface_device_create(handle(session), (&raw const (*uuid).uuid).cast(), &mut id) };
        if status == NV_OK {
            unsafe { device.write(pointer(id)) };
            let mut state = REGISTRY.lock();
            let gpu = state.gpu(unsafe { uuid.read() });
            state.devices.insert(id, gpu);
        }
        status
    }
}

uvm_abi! {
    fn nvUvmInterfaceDeviceDestroy(device: uvmGpuDeviceHandle) {
        let device = handle(device);
        REGISTRY.lock().devices.remove(device);
        unsafe { nv_rs_uvm_iface_device_destroy(device) };
        super::uvm_channel::handoff_retiring();
    }
}

unsafe fn publish_space(device: u64, id: u64, space: *mut uvmGpuAddressSpaceHandle) {
    unsafe { space.write(pointer(id)) };
    let mut state = REGISTRY.lock();
    let gpu = state.devices.get(device);
    state.spaces.insert(id, gpu);
}

uvm_abi! {
    fn nvUvmInterfaceDupAddressSpace(device: uvmGpuDeviceHandle, client: NvHandle, user_space: NvHandle, space: *mut uvmGpuAddressSpaceHandle, info: *mut UvmGpuAddressSpaceInfo) -> NV_STATUS {
        if space.is_null() || info.is_null() { return NV_ERR_INVALID_ARGUMENT; }
        let device = handle(device);
        let mut id = 0;
        let status = unsafe { nv_rs_uvm_iface_dup_address_space(device, client, user_space, &mut id, info.cast()) };
        if status == NV_OK { unsafe { publish_space(device, id, space) }; }
                trace_abi!("DupAddressSpace(dev=%#llx, cli=%#x, vas=%#x) -> st=%#x h=%#llx", device, client, user_space, status, id);
        status
    }
}

uvm_abi! {
    fn nvUvmInterfaceAddressSpaceCreate(device: uvmGpuDeviceHandle, base: NvU64, size: NvU64, ats: NvBool, space: *mut uvmGpuAddressSpaceHandle, info: *mut UvmGpuAddressSpaceInfo) -> NV_STATUS {
        if space.is_null() || info.is_null() { return NV_ERR_INVALID_ARGUMENT; }
        let device = handle(device);
        let mut id = 0;
        let status = unsafe { nv_rs_uvm_iface_address_space_create(device, base, size, ats != 0, &mut id, info.cast()) };
        if status == NV_OK { unsafe { publish_space(device, id, space) }; }
        status
    }
}

uvm_abi! {
    fn nvUvmInterfaceAddressSpaceDestroy(space: uvmGpuAddressSpaceHandle) {
        let space = handle(space);
        REGISTRY.lock().spaces.remove(space);
        unsafe { nv_rs_uvm_iface_address_space_destroy(space) };
        super::uvm_channel::handoff_retiring();
    }
}

uvm_abi! {
    fn nvUvmInterfaceTsgAllocate(space: uvmGpuAddressSpaceHandle, params: *const UvmGpuTsgAllocParams, tsg: *mut uvmGpuTsgHandle) -> NV_STATUS {
        if params.is_null() || tsg.is_null() { return NV_ERR_INVALID_ARGUMENT; }
        let space = handle(space);
        let mut id = 0;
        let status = unsafe { nv_rs_uvm_iface_tsg_allocate(space, params.cast(), &mut id) };
        if status == NV_OK {
            unsafe { tsg.write(pointer(id)) };
            let mut state = REGISTRY.lock();
            let gpu = state.spaces.get(space);
            state.tsgs.insert(id, gpu);
        }
        status
    }
}

uvm_abi! {
    fn nvUvmInterfaceTsgDestroy(tsg: uvmGpuTsgHandle) {
        let tsg = handle(tsg);
        REGISTRY.lock().tsgs.remove(tsg);
        unsafe { nv_rs_uvm_iface_tsg_destroy(tsg) };
        super::uvm_channel::handoff_retiring();
    }
}

uvm_abi! {
    fn nvUvmInterfaceInitFaultInfo(device: uvmGpuDeviceHandle, info: *mut UvmGpuFaultInfo) -> NV_STATUS {
        if info.is_null() { return NV_ERR_INVALID_ARGUMENT; }
        let device = handle(device);
        let mut replayable = 0;
        let mut non_replayable = 0;
        let mut bar0 = 0;
        let mut ring = 0;
        let mut fault_handle = 0;
        let status = unsafe { nv_rs_uvm_iface_init_fault_info(device, &mut replayable, &mut non_replayable, &mut bar0, &mut ring, &mut fault_handle) };
        if status != NV_OK { return status; }
        unsafe {
            info.write_bytes(0, 1);
            if bar0 != 0 {
                let gpu = REGISTRY.lock().devices.get(device);
                set_bar0(gpu, bar0);
                // GV100 register mappings captured from kmmufaultbufferGetRegisterMappings_GV100.
                (*info).replayable.pFaultBufferGet = pointer(bar0 + 0x100e40);
                (*info).replayable.pFaultBufferPut = pointer(bar0 + 0x100e44);
                (*info).replayable.pPmcIntr = pointer(bar0 + 0x100a20);
                (*info).replayable.pPmcIntrEnSet = pointer(bar0 + 0x100a2c);
                (*info).replayable.pPmcIntrEnClear = pointer(bar0 + 0x100a34);
                (*info).replayable.pPrefetchCtrl = pointer(bar0 + 0x100cf8);
                (*info).replayable.replayableFaultMask = REPLAYABLE_FAULT_INTR;
                (*info).nonReplayable.pFaultBufferPut = pointer(bar0 + 0x100e30);
            }
            (*info).replayable.bufferAddress = pointer(ring);
            (*info).replayable.bufferSize = replayable;
            (*info).nonReplayable.bufferSize = non_replayable;
            (*info).faultBufferHandle = fault_handle;
            (*info).pDevice = pointer(device);
        }
        status
    }
}
