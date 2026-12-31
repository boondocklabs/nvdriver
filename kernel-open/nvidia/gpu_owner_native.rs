// SPDX-License-Identifier: MIT

//! Linux ownership for a GPU, its operation lease, and deferred destruction.

use core::{
    cell::UnsafeCell,
    ffi::c_void,
    mem::{offset_of, size_of, MaybeUninit},
    ptr,
    sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, Ordering},
};
use kernel::{
    bindings,
    ffi::{c_char, c_ulong},
    static_lock_class,
    types::Opaque,
};

#[path = "gpu_owner_log.rs"]
pub(crate) mod log;
#[path = "gpu_owner_params.rs"]
pub(crate) mod params;
#[path = "gpu_runtime_native.rs"]
pub(crate) mod runtime;
#[path = "firmware_store_native.rs"]
mod firmware_store_native;
#[cfg(nv_rs_owner_edu)]
mod edu_gpu_lifetime;

const EINVAL: i32 = -(bindings::EINVAL as i32);
const ENODEV: i32 = -(bindings::ENODEV as i32);
const ENOMEM: i32 = -(bindings::ENOMEM as i32);
const EBUSY: i32 = -(bindings::EBUSY as i32);
const EIO: i32 = -(bindings::EIO as i32);

#[cfg(nv_rs_unified)]
pub(crate) type ProbeInfo = crate::gpu::ProbeInfo;
#[cfg(not(nv_rs_unified))]
#[repr(C)]
pub(crate) struct ProbeInfo {
    pub(crate) vendor: u16,
    pub(crate) device: u16,
    pub(crate) subvendor: u16,
    pub(crate) subdevice: u16,
    pub(crate) boot0: u32,
    pub(crate) boot1: u32,
    pub(crate) boot42: u32,
}

#[cfg(nv_rs_unified)]
type Key = crate::gpu_registry::Key;
#[cfg(not(nv_rs_unified))]
#[repr(C)]
struct Key {
    index: u32,
    reserved: u32,
    generation: u64,
}

type OwnerCallback = Option<unsafe extern "C" fn(*mut c_void)>;
type OwnerLock = Option<unsafe extern "C" fn(*mut c_void) -> i32>;

unsafe extern "C" {








    fn nv_rs_gpu_state_size() -> usize;
    fn nv_rs_gpu_state_align() -> usize;
    fn nv_rs_gpu_prepare_owned(
        pci: *mut c_void,
        info: *const ProbeInfo,
        state: *mut c_void,
        owner: *mut c_void,
        destroy: OwnerCallback,
        retry: OwnerCallback,
        lock: OwnerLock,
        unlock: OwnerCallback,
    ) -> i32;
    fn nv_rs_gpu_set_probe_identity(
        gpu: *mut c_void,
        domain: u32,
        bus: u32,
        slot: u32,
        function: u32,
        flags: u32,
    ) -> i32;
    fn nv_rs_gpu_registry_publish(gpu: *mut c_void, pci: *mut c_void, key: *mut Key) -> i32;
    fn nv_rs_gpu_registry_retire(gpu: *mut c_void, key: *const Key) -> i32;
    fn nv_rs_gpu_first_open(key: *const Key) -> i32;
    fn nv_rs_gpu_mark_removed(gpu: *mut c_void);
    fn nv_rs_gpu_release_driver(gpu: *mut c_void);
    fn nv_rs_gpu_retry_cleanup(gpu: *mut c_void);
    fn nv_rs_gpu_retry_gp100_hbm_restore(gpu: *mut c_void) -> i32;





}

#[repr(C)]
pub(crate) struct Owner {
    pci: *mut c_void,
    gpu: *mut c_void,
    retry: Opaque<bindings::delayed_work>,
    operation: Opaque<bindings::mutex>,
    diagnostic_open: Opaque<bindings::mutex>,
    diagnostic_wait: WaitQueue,
    waiters: AtomicU32,
    key: UnsafeCell<Key>,
    open_device: UnsafeCell<bindings::miscdevice>,
    open_registered: AtomicBool,
    open_removing: AtomicBool,
    registered: AtomicBool,
    owns_pci: AtomicBool,
    runtime: runtime::Runtime,
}

struct MutexGuard(*mut bindings::mutex);

impl MutexGuard {
    fn lock(lock: *mut bindings::mutex) -> Self {
        unsafe { bindings::mutex_lock(lock) };
        Self(lock)
    }

    fn try_lock(lock: *mut bindings::mutex) -> Option<Self> {
        (unsafe { bindings::mutex_trylock(lock) } != 0).then_some(Self(lock))
    }
}

impl Drop for MutexGuard {
    fn drop(&mut self) {
        unsafe { bindings::mutex_unlock(self.0) };
    }
}

pub(crate) struct WaitQueue(Opaque<bindings::wait_queue_head>);

impl WaitQueue {
    pub(crate) const fn new() -> Self {
        Self(Opaque::uninit())
    }

    pub(crate) fn init(&self, name: *const c_char, key: *mut bindings::lock_class_key) {
        unsafe { bindings::__init_waitqueue_head(self.0.get(), name, key) };
    }

    /// False only if an interruptible wait was interrupted. A caller with a
    /// deadline checks its own predicate again to distinguish a timeout.
    pub(crate) fn wait(&self, mut remaining: kernel::ffi::c_long, state: u32, ready: impl Fn() -> bool) -> bool {
        if ready() {
            return true;
        }
        let mut entry = MaybeUninit::<bindings::wait_queue_entry>::uninit();
        let entry = entry.as_mut_ptr();
        let queue = self.0.get();
        // SAFETY: the initialized queue outlives the wait. The stack entry
        // stays at a fixed address through finish_wait on every exit.
        unsafe {
            bindings::init_wait_entry(entry, 0);
            let completed = loop {
                let signal = bindings::prepare_to_wait_event(queue, entry, state as i32);
                if ready() || remaining == 0 {
                    break true;
                }
                if signal != 0 {
                    break false;
                }
                remaining = bindings::schedule_timeout(remaining);
            };
            bindings::finish_wait(queue, entry);
            completed
        }
    }

    pub(crate) fn wake(&self, nr: i32) {
        unsafe {
            bindings::__wake_up(
                self.0.get(),
                bindings::TASK_INTERRUPTIBLE | bindings::TASK_UNINTERRUPTIBLE,
                nr,
                ptr::null_mut(),
            );
        }
    }
}

// SAFETY: Linux's initialized wait queue synchronizes waiters and wakeups.
unsafe impl Sync for WaitQueue {}

static mut KCB_LOCK: Opaque<bindings::spinlock_t> = Opaque::uninit();
static mut REGISTRY_LOCK: Opaque<bindings::spinlock_t> = Opaque::uninit();
static mut RM_API: Opaque<bindings::mutex> = Opaque::uninit();
static OWNER_WAIT: WaitQueue = WaitQueue::new();
static CLEANUP_QUEUE: AtomicPtr<bindings::workqueue_struct> = AtomicPtr::new(ptr::null_mut());
static PENDING: AtomicU32 = AtomicU32::new(0);
static MODULE_INIT_COMMITTED: AtomicBool = AtomicBool::new(false);

#[no_mangle]
pub(crate) extern "C" fn nv_rs_gpu_module_init_commit() {
    MODULE_INIT_COMMITTED.store(true, Ordering::Release);
    #[cfg(nv_rs_unified)]
    params::overrides::start();
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_gpu_module_init_committed() -> bool {
    MODULE_INIT_COMMITTED.load(Ordering::Acquire)
}
static RETRIES: AtomicU32 = AtomicU32::new(0);

#[no_mangle]
pub(crate) extern "C" fn nv_rs_gpu_owner_init_globals() {
    // The production entry point and the EDU test entry point each initialize
    // their own static locks once, before the registry or any worker is used.
    unsafe {
        bindings::__spin_lock_init(
            Opaque::cast_into(&raw const KCB_LOCK),
            c"nv_rs_kcb".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
        bindings::__spin_lock_init(
            Opaque::cast_into(&raw const REGISTRY_LOCK),
            c"nv_rs_gpu_registry".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
        bindings::__mutex_init(
            Opaque::cast_into(&raw const RM_API),
            c"nv_rs_gpu_rm_api".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
    }
    OWNER_WAIT.init(
        c"nv_rs_gpu_owner_wait".as_ptr().cast(),
        static_lock_class!().as_ptr(),
    );
    // SAFETY: called once, before any device or file operations are registered.
    #[cfg(nv_rs_unified)]
    unsafe { crate::entry_gate::init() };
    #[cfg(all(nv_rs_unified, not(nv_rs_edu_guest)))]
    // SAFETY: the GPU registry and all device entry points are still private.
    unsafe {
        crate::uvm_kchan::init();
        crate::gp100_events::init_lock();
        crate::gp102_events::init_lock();
        crate::sleep_buffer_native::init();
        crate::rmapi_node::init_thermal_policy_pool();
    }
    runtime::init_globals();
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_rm_api_lock() {
    unsafe { bindings::mutex_lock(Opaque::cast_into(&raw const RM_API)) };
}

#[cfg(not(nv_rs_unified))]
#[no_mangle]
pub(crate) extern "C" fn nv_rs_rm_api_trylock() -> bool {
    try_rm_api_lock()
}

pub(crate) fn try_rm_api_lock() -> bool {
    unsafe { bindings::mutex_trylock(Opaque::cast_into(&raw const RM_API)) != 0 }
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_rm_api_unlock() {
    unsafe { bindings::mutex_unlock(Opaque::cast_into(&raw const RM_API)) };
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_kcb_lock_acquire() -> c_ulong {
    unsafe { nv_rs_thread_lock(Opaque::cast_into(&raw const KCB_LOCK).cast()) }
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_kcb_lock_release(flags: c_ulong) {
    unsafe { nv_rs_thread_unlock(Opaque::cast_into(&raw const KCB_LOCK).cast(), flags) };
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_gpu_registry_lock() -> c_ulong {
    unsafe { nv_rs_thread_lock(Opaque::cast_into(&raw const REGISTRY_LOCK).cast()) }
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_gpu_registry_unlock(flags: c_ulong) {
    unsafe { nv_rs_thread_unlock(Opaque::cast_into(&raw const REGISTRY_LOCK).cast(), flags) };
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_gpu_module_get() -> bool {
    unsafe { bindings::try_module_get(&raw mut bindings::__this_module) }
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_gpu_module_put() {
    unsafe { bindings::module_put(&raw mut bindings::__this_module) };
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_gpu_owner_pending() -> u32 {
    PENDING.load(Ordering::Acquire)
}

#[no_mangle]
extern "C" fn nv_rs_gpu_owner_retries() -> u32 {
    RETRIES.load(Ordering::Relaxed)
}

#[no_mangle]
unsafe extern "C" fn nv_rs_gpu_owner_waiters(raw: *mut Owner) -> u32 {
    unsafe { raw.as_ref() }.map_or(0, |owner| owner.waiters.load(Ordering::Relaxed))
}

fn wait_operation(owner: &Owner) {
    owner.waiters.fetch_add(1, Ordering::Relaxed);
    unsafe { bindings::mutex_lock(owner.operation.get()) };
    owner.waiters.fetch_sub(1, Ordering::Relaxed);
}

unsafe extern "C" fn lock_operation(raw: *mut c_void) -> i32 {
    // The low bit is the hard-IRQ subtype. The remaining bits capture
    // interrupt context, IRQ-disable state, and the preemption counter.
    if unsafe { nv_rs_os_context() } & 0xe != 0 {
        return -(bindings::EWOULDBLOCK as i32);
    }
    wait_operation(unsafe { &*raw.cast::<Owner>() });
    0
}

unsafe extern "C" fn unlock_operation(raw: *mut c_void) {
    let owner = unsafe { &*raw.cast::<Owner>() };
    unsafe { bindings::mutex_unlock(owner.operation.get()) };
}

unsafe extern "C" fn destroy_owner(raw: *mut c_void) {
    let owner = unsafe { &*raw.cast::<Owner>() };
    unsafe {
        bindings::kfree(owner.gpu);
        bindings::kfree((*owner.open_device.get()).name.cast());
        if owner.owns_pci.load(Ordering::Relaxed) {
            nv_rs_pci_put(owner.pci);
        }
        bindings::mutex_destroy(owner.operation.get());
        bindings::mutex_destroy(owner.diagnostic_open.get());
        owner.runtime.destroy_gr_reset();
        bindings::mutex_destroy(owner.runtime.lock.get());
        bindings::kfree(raw);
    }
    // Queue destruction also joins a worker returning after this wakeup.
    if PENDING.fetch_sub(1, Ordering::AcqRel) == 1 {
        OWNER_WAIT.wake(0);
    }
}

unsafe extern "C" fn schedule_retry(raw: *mut c_void) {
    let owner = unsafe { &*raw.cast::<Owner>() };
    RETRIES.fetch_add(1, Ordering::Relaxed);
    unsafe {
        if bindings::__printk_ratelimit(c"nv_rs_gpu_retry".as_ptr().cast()) != 0 {
            bindings::_printk(
                c"\x014nvidia_rs: retaining removed GPU for cleanup retry\n"
                    .as_ptr()
                    .cast(),
            );
        }
        bindings::queue_delayed_work_on(
            bindings::wq_misc_consts_WORK_CPU_UNBOUND as i32,
            CLEANUP_QUEUE.load(Ordering::Acquire),
            owner.retry.get(),
            bindings::__msecs_to_jiffies(100),
        );
    }
}

unsafe extern "C" fn retry_worker(work: *mut bindings::work_struct) {
    let owner = unsafe {
        work.cast::<u8>()
            .sub(offset_of!(Owner, retry) + offset_of!(bindings::delayed_work, work))
            .cast::<Owner>()
    };
    // This can destroy both owner and work; no access after handoff.
    unsafe { nv_rs_gpu_retry_cleanup((*owner).gpu.cast()) };
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_gpu_owner_queue_init() -> i32 {
    let queue = unsafe {
        bindings::alloc_workqueue_noprof(
            c"nvidia_rs_cleanup".as_ptr().cast(),
            bindings::wq_flags_WQ_UNBOUND
                | bindings::wq_flags___WQ_ORDERED
                | bindings::wq_flags_WQ_MEM_RECLAIM,
            1,
        )
    };
    if queue.is_null() {
        return ENOMEM;
    }
    CLEANUP_QUEUE.store(queue, Ordering::Release);
    0
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_gpu_owner_queue_destroy() {
    let queue = CLEANUP_QUEUE.load(Ordering::Acquire);
    if !queue.is_null() {
        // PCI unregister has stopped creates. A delayed timer may still
        // need to enqueue a retry even when the workqueue is currently idle.
        OWNER_WAIT.wait(kernel::ffi::c_long::MAX, bindings::TASK_UNINTERRUPTIBLE, || {
            PENDING.load(Ordering::Acquire) == 0
        });
        unsafe { bindings::destroy_workqueue(queue) };
        CLEANUP_QUEUE.store(ptr::null_mut(), Ordering::Release);
    }
}

fn zeroed(size: usize) -> *mut c_void {
    unsafe { bindings::__kmalloc_noprof(size, bindings::GFP_KERNEL | bindings::__GFP_ZERO) }
}

unsafe fn init_owner(owner: &Owner) {
    unsafe {
        bindings::__mutex_init(
            owner.operation.get(),
            c"nv_rs_gpu_operation".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
        bindings::__mutex_init(
            owner.diagnostic_open.get(),
            c"nv_rs_gpu_diagnostic_open".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
        owner.diagnostic_wait.init(c"nv_rs_gpu_diagnostic_wait".as_ptr().cast(), static_lock_class!().as_ptr());
        bindings::__mutex_init(
            owner.runtime.lock.get(),
            c"nv_rs_gpu_runtime".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
        owner.runtime.init_gr_reset();
        let retry = owner.retry.get();
        bindings::init_work_with_key(
            &raw mut (*retry).work,
            Some(retry_worker),
            false,
            c"nv_rs_gpu_retry_work".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
        bindings::timer_init_key(
            &raw mut (*retry).timer,
            Some(bindings::delayed_work_timer_fn),
            bindings::TIMER_IRQSAFE,
            c"nv_rs_gpu_retry_timer".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
    }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_gpu_owner_create(
    pci: *mut c_void,
    info: *const ProbeInfo,
    out: *mut *mut Owner,
) -> i32 {
    if out.is_null()
        || pci.is_null()
        || info.is_null()
        || CLEANUP_QUEUE.load(Ordering::Acquire).is_null()
    {
        return EINVAL;
    }
    unsafe { out.write(ptr::null_mut()) };
    let size = unsafe { nv_rs_gpu_state_size() };
    if unsafe { nv_rs_gpu_state_align() } > bindings::ARCH_KMALLOC_MINALIGN || size > 65_536 {
        return EINVAL;
    }
    let raw = zeroed(size_of::<Owner>()).cast::<Owner>();
    if raw.is_null() {
        return ENOMEM;
    }
    let gpu = zeroed(size);
    if gpu.is_null() {
        unsafe { bindings::kfree(raw.cast()) };
        return ENOMEM;
    }
    unsafe {
        (*raw).pci = pci;
        (*raw).gpu = gpu;
    }
    let owner = unsafe { &*raw };
    let rc = unsafe {
        init_owner(owner);
        nv_rs_gpu_prepare_owned(
            pci,
            info,
            gpu.cast(),
            raw.cast(),
            Some(destroy_owner),
            Some(schedule_retry),
            Some(lock_operation),
            Some(unlock_operation),
        )
    };
    if rc != 0 {
        unsafe {
            bindings::mutex_destroy(owner.operation.get());
            bindings::mutex_destroy(owner.diagnostic_open.get());
            owner.runtime.destroy_gr_reset();
            bindings::mutex_destroy(owner.runtime.lock.get());
            bindings::kfree(gpu);
            bindings::kfree(raw.cast());
        }
        return rc;
    }

    PENDING.fetch_add(1, Ordering::Relaxed);
    let pdev = unsafe { nv_rs_pci_pdev(pci) }.cast::<bindings::pci_dev>();
    let mut rc = ENODEV;
    if !pdev.is_null() {
        let devfn = unsafe { (*pdev).devfn };
        rc = unsafe {
            nv_rs_gpu_set_probe_identity(
                gpu.cast(),
                nv_rs_pci_gsp_domain(pci),
                u32::from((*(*pdev).bus).number),
                (devfn >> 3) & 31,
                devfn & 7,
                vf_flag(pdev),
            )
        };
    }
    if rc == 0 {
        rc = unsafe { nv_rs_gpu_registry_publish(gpu.cast(), pci, owner.key.get()) };
    }
    if rc != 0 {
        // Failed probe leaves the incoming PCI reference with the caller.
        // Core teardown may already destroy the owner during this call.
        unsafe { nv_rs_gpu_release_driver(gpu.cast()) };
        return rc;
    }

    owner.registered.store(true, Ordering::Relaxed);
    owner.owns_pci.store(true, Ordering::Relaxed);
    unsafe { out.write(raw) };
    0
}

unsafe fn vf_flag(pdev: *mut bindings::pci_dev) -> u32 {
    #[cfg(CONFIG_PCI_IOV)]
    {
        unsafe { bindings::pci_dev::is_virtfn_raw(pdev) }
    }
    #[cfg(not(CONFIG_PCI_IOV))]
    {
        let _ = pdev;
        0
    }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_gpu_owner_state(raw: *mut Owner) -> *mut c_void {
    unsafe { raw.as_ref() }.map_or(ptr::null_mut(), |owner| owner.gpu)
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_gpu_owner_pci_get(raw: *mut Owner) -> *mut c_void {
    // SAFETY: the adapter caller retains the owner.
    unsafe { owner_pci_get(raw) }
}

/// # Safety
/// The caller pins the owner and must release a non-null result with lease_put.
pub(crate) unsafe fn owner_pci_get(raw: *mut Owner) -> *mut c_void {
    // SAFETY: the caller supplies a retained owner or null.
    let Some(owner) = (unsafe { raw.as_ref() }) else {
        return ptr::null_mut();
    };
    // SAFETY: the pinned owner retains its original PCI reference.
    if unsafe { lease_get(owner.pci) } {
        owner.pci
    } else {
        ptr::null_mut()
    }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_gpu_owner_trylock_diagnostic_open(raw: *mut Owner) -> bool {
    unsafe { raw.as_ref() }.is_some_and(|owner| unsafe { bindings::mutex_trylock(owner.diagnostic_open.get()) != 0 })
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_gpu_owner_unlock_diagnostic_open(raw: *mut Owner) {
    if let Some(owner) = unsafe { raw.as_ref() } {
        unsafe { bindings::mutex_unlock(owner.diagnostic_open.get()) };
        owner.diagnostic_wait.wake(0);
    }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_gpu_owner_wait_diagnostic_open(raw: *mut Owner, timeout_ms: u32) -> bool {
    let Some(owner) = (unsafe { raw.as_ref() }) else { return false };
    let acquired = AtomicBool::new(false);
    owner.diagnostic_wait.wait(
        unsafe { bindings::__msecs_to_jiffies(timeout_ms) } as kernel::ffi::c_long,
        bindings::TASK_UNINTERRUPTIBLE,
        || {
            let locked = unsafe { bindings::mutex_trylock(owner.diagnostic_open.get()) != 0 };
            acquired.store(locked, Ordering::Relaxed);
            locked
        },
    );
    if acquired.load(Ordering::Relaxed) {
        unsafe { nv_rs_gpu_owner_unlock_diagnostic_open(raw) };
    } else {
        #[cfg(nv_rs_unified)]
        crate::trace_native::nv_rs_trace_failure(crate::trace::Failure::DiagnosticOpen,
            -i64::from(bindings::ETIMEDOUT), timeout_ms);
    }
    acquired.load(Ordering::Relaxed)
}

#[cfg(nv_rs_unified)]
pub(crate) fn pm_parked(owner: &Owner) -> &AtomicBool {
    &owner.runtime.pm_parked
}

#[cfg(nv_rs_unified)]
unsafe extern "C" fn release_gpu(_: *mut bindings::inode, file: *mut bindings::file) -> i32 {
    let raw = unsafe { (*file).private_data.cast::<crate::pci_adapter_native::rtd3::Hold>() };
    if !raw.is_null() {
        unsafe { drop(kernel::alloc::KBox::from_raw(raw)) };
    }
    0
}

unsafe extern "C" fn open_gpu(_: *mut bindings::inode, file: *mut bindings::file) -> i32 {
    let dev = unsafe { (*file).private_data }.cast::<bindings::miscdevice>();
    if dev.is_null() {
        return ENODEV;
    }
    // misc_open serializes its callback against misc_deregister.
    let owner = unsafe {
        &*dev
            .cast::<u8>()
            .sub(offset_of!(Owner, open_device))
            .cast::<Owner>()
    };
    #[cfg(nv_rs_unified)]
    let hold = {
        use crate::pci_adapter_native::{rtd3, nv_rs_pci_pdev};
        let device = unsafe { nv_rs_pci_pdev(owner.pci) };
        match rtd3::binding(device.cast()).and_then(|id| id.map(rtd3::Binding::wake).transpose()) {
            Ok(Some(hold)) => match kernel::alloc::KBox::new(hold, kernel::alloc::flags::GFP_KERNEL) {
                Ok(boxed) => Some(boxed),
                Err(_) => return -(bindings::ENOMEM as i32),
            },
            Ok(None) => None,
            Err(error) => return error,
        }
    };
    if !unsafe { nv_rs_gpu_owner_trylock_diagnostic_open(owner as *const Owner as *mut Owner) } {
        return EBUSY;
    }
    let result = open_gpu_locked(owner);
    unsafe { nv_rs_gpu_owner_unlock_diagnostic_open(owner as *const Owner as *mut Owner) };
    #[cfg(nv_rs_unified)]
    if result == 0 {
        unsafe { (*file).private_data = hold.map_or(ptr::null_mut(), |h| kernel::alloc::KBox::into_raw(h).cast()) };
    }
    result
}

fn open_gpu_locked(owner: &Owner) -> i32 {
    let Some(_lock) = MutexGuard::try_lock(owner.runtime.lock.get()) else { return EBUSY };
    #[cfg(nv_rs_unified)]
    // SAFETY: misc_open pins owner storage and the GPU until this call returns.
    unsafe {
        if owner.access_closed() { return ENODEV; }
        if crate::gpu::nv_rs_gpu_pm_is_suspended(owner.gpu.cast())
            && !crate::gpu::nv_rs_gpu_pm_has_resume_failed(owner.gpu.cast()) {
            return EBUSY;
        }
    }
    if owner.open_removing.load(Ordering::Acquire) { return ENODEV; }
    if owner.runtime.blocks_open() {
        return EBUSY;
    }
    if owner.runtime.started() {
        return if owner.runtime.blocks_open() {
            EBUSY
        } else {
            0
        };
    }
    if owner.runtime.has_task() || owner.runtime.blocks_open() {
        return EBUSY;
    }
    unsafe { nv_rs_gpu_first_open(owner.key.get()) }
}

static mut GPU_OPEN_OPS: bindings::file_operations = bindings::file_operations {
    owner: &raw mut bindings::__this_module,
    open: Some(open_gpu),
    #[cfg(nv_rs_unified)]
    release: Some(release_gpu),
    ..unsafe { MaybeUninit::zeroed().assume_init() }
};

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_gpu_owner_register_open(raw: *mut Owner) -> i32 {
    let Some(owner) = (unsafe { raw.as_ref() }) else {
        return EINVAL;
    };
    if owner.pci.is_null() {
        return EINVAL;
    }
    let device = unsafe { nv_rs_pci_device(owner.pci).cast::<bindings::device>() };
    if device.is_null() {
        return ENODEV;
    }
    let misc = owner.open_device.get();
    if !owner.registered.load(Ordering::Relaxed) || !unsafe { (*misc).name }.is_null() {
        return EINVAL;
    }
    let name = unsafe {
        bindings::kasprintf(
            bindings::GFP_KERNEL,
            c"nvidia-rs-%s".as_ptr().cast(),
            bindings::dev_name(device),
        )
    };
    if name.is_null() {
        return ENOMEM;
    }
    unsafe {
        (*misc).name = name;
        (*misc).parent = device;
        (*misc).minor = bindings::MISC_DYNAMIC_MINOR as i32;
        (*misc).mode = 0o600;
        (*misc).fops = &raw const GPU_OPEN_OPS;
    }
    let rc = unsafe { bindings::misc_register(misc) };
    if rc == 0 {
        owner.open_registered.store(true, Ordering::Relaxed);
    } else {
        unsafe {
            bindings::kfree(name.cast());
            (*misc).name = ptr::null();
        }
    }
    rc
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_gpu_owner_remove(raw: *mut Owner) {
    let Some(owner) = (unsafe { raw.as_ref() }) else {
        return;
    };
    owner.open_removing.store(true, Ordering::Release);
    // Close admission on normal remove and probe rollback, including paths
    // that retain the GPU owner after a registry retirement error.
    #[cfg(nv_rs_unified)]
    unsafe { crate::pci_adapter_native::stop_irq_admission(owner.pci) };
    if owner.open_registered.swap(false, Ordering::Relaxed) {
        unsafe { bindings::misc_deregister(owner.open_device.get()) };
    }
    let _ = runtime::drain_before_remove(owner);
    unsafe { nv_rs_gpu_mark_removed(owner.gpu.cast()) };
    if owner.registered.load(Ordering::Relaxed) {
        let rc = unsafe { nv_rs_gpu_registry_retire(owner.gpu.cast(), owner.key.get()) };
        if rc != 0 {
            unsafe {
                bindings::_printk(
                    c"\x013nvidia_rs: retaining GPU after registry retirement error %d\n"
                        .as_ptr()
                        .cast(),
                    rc,
                );
            }
            return;
        }
        owner.registered.store(false, Ordering::Relaxed);
    }

    // Drain existing operations after unpublishing the registry key. The
    // caller holds no lock that a GPU operation needs while draining.
    wait_operation(owner);
    unsafe {
        let rc = nv_rs_gpu_retry_gp100_hbm_restore(owner.gpu.cast());
        if rc != 0 {
            bindings::_printk(c"\x013nvidia_rs: GP100 HBM baseline restore failed (%d) during removal; retaining stock baseline\n"
                .as_ptr().cast(), rc);
        }
        #[cfg(nv_rs_unified)]
        {
            // Drain and registry retirement above exclude new operations. Restore
            // both baselines before revoking MMIO and handing off the PCI lease.
            let gpu = owner.gpu.cast::<crate::gpu::KernelGpu>();
            let p0 = crate::gpu::nv_rs_gpu_retry_gv100_p0_restore(gpu);
            if p0 != 0 {
                bindings::_printk(c"\x013nvidia_rs: GV100 P0/VOLT restore incomplete during removal (%d)\n"
                    .as_ptr().cast(), p0);
            }
            let pcie = crate::gpu::nv_rs_gpu_retry_legacy_pcie_restore(&*gpu);
            if pcie != 0 {
                bindings::_printk(c"\x013nvidia_rs: PCIe baseline restore incomplete during removal (%d)\n"
                    .as_ptr().cast(), pcie);
            }
        }
        nv_rs_pci_mark_removed(owner.pci);
        unlock_operation(raw.cast());
        nv_rs_gpu_release_driver(owner.gpu.cast());
    }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_pci_gpu_id(pci: *mut c_void) -> u32 {
    let pdev = unsafe { nv_rs_pci_pdev(pci).cast::<bindings::pci_dev>().as_ref() };
    pdev.map_or(u32::MAX, |dev| unsafe {
        ((nv_rs_pci_gsp_domain(pci) & 0xffff) << 16)
            | (u32::from((*dev.bus).number) << 8)
            | ((dev.devfn >> 3) & 31)
    })
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_pci_bdf(
    pci: *mut c_void,
    domain: *mut u16,
    bus: *mut u8,
    dev: *mut u8,
    func: *mut u8,
) -> bool {
    if domain.is_null() || bus.is_null() || dev.is_null() || func.is_null() {
        return false;
    }
    let Some(pdev) = (unsafe { nv_rs_pci_pdev(pci).cast::<bindings::pci_dev>().as_ref() }) else {
        return false;
    };
    unsafe {
        domain.write(nv_rs_pci_gsp_domain(pci) as u16);
        bus.write((*pdev.bus).number);
        dev.write(((pdev.devfn >> 3) & 31) as u8);
        func.write((pdev.devfn & 7) as u8);
    }
    true
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_pci_dsn(pci: *mut c_void) -> u64 {
    let dev = unsafe { nv_rs_pci_pdev(pci) }.cast::<bindings::pci_dev>();
    if dev.is_null() {
        0
    } else {
        #[cfg(nv_rs_unified)]
        // SAFETY: the supplied PCI lease pins the device until the read completes.
        unsafe {
            if crate::pci_adapter_native::nv_rs_pci_is_removed(pci) || (*dev).pcie_cap == 0 {
                return 0;
            }
            checked_dsn(dev).unwrap_or(0)
        }
        #[cfg(not(nv_rs_unified))]
        unsafe { bindings::pci_get_dsn(dev) }
    }
}

unsafe fn upstream_bridge(mut dev: *mut bindings::pci_dev) -> *mut bindings::pci_dev {
    #[cfg(CONFIG_PCI_IOV)]
    if unsafe { vf_flag(dev) } != 0 {
        dev = unsafe { (*dev).__bindgen_anon_1.physfn };
    }
    let bus = unsafe { &*(*dev).bus };
    let bridge = bus.self_;
    if bus.parent.is_null() || bridge.is_null() || unsafe { (*bridge).pcie_cap } == 0 {
        return ptr::null_mut();
    }
    bridge
}

/// Wait for an unambiguous DSN. A link-down value or an inaccessible
/// capability is a read error, not evidence that the saved bridge is gone.
#[cfg(nv_rs_unified)]
unsafe fn checked_dsn(dev: *mut bindings::pci_dev) -> Result<u64, i32> {
    // SAFETY: the caller pins the PCI device and its config space.
    let limit = unsafe { (*dev).cfg_size as i32 };
    let read = |pos: i32| {
        let mut value = 0;
        // SAFETY: read only complete config dwords on the pinned device.
        if pos <= limit - 4
            && unsafe { bindings::pci_read_config_dword(dev, pos, &mut value) } == 0
            && value != u32::MAX
        {
            Ok(value)
        } else {
            Err(EIO)
        }
    };
    let mut pos = 256;
    for _ in 0..(4096 - 256) / 8 {
        let header = read(pos)?;
        if header & 0xffff == 3 { // PCI_EXT_CAP_ID_DSN
            let lo = read(pos + 4)?;
            let hi = read(pos + 8)?;
            if read(pos)? != header {
                return Err(EIO);
            }
            return Ok(u64::from(hi) << 32 | u64::from(lo));
        }
        pos = (header >> 20) as i32;
        if pos == 0 {
            return Ok(0);
        }
        if pos < 256 || pos & 3 != 0 {
            return Err(EIO);
        }
    }
    Err(EIO)
}

#[cfg(nv_rs_unified)]
unsafe fn bridge_identity(bridge: *mut bindings::pci_dev) -> Result<(u64, u32, u64), (i32, u64)> {
    // SAFETY: the live child pins its upstream PCI bridge and bus.
    unsafe {
        let dev = bridge.as_ref().ok_or((ENODEV, 0))?;
        let bus = dev.bus.as_ref().ok_or((ENODEV, 0))?;
        let domain = crate::pci_adapter_native::device_domain(bridge);
        let key = (1 << 63) | (u64::from(domain) << 16) | (u64::from(bus.number) << 8)
            | u64::from(dev.devfn);
        let ids = (u32::from(dev.vendor) << 16) | u32::from(dev.device);
        Ok((key, ids, checked_dsn(bridge).map_err(|rc| (rc, key))?))
    }
}

#[cfg(nv_rs_unified)]
pub(crate) unsafe fn upstream_identity(pci: *mut c_void) -> Result<(u64, u32, u64), (i32, u64)> {
    // SAFETY: the caller holds the PCI lease while examining its topology.
    unsafe {
        let dev = nv_rs_pci_pdev(pci).cast::<bindings::pci_dev>();
        if dev.is_null() {
            return Err((EINVAL, 0));
        }
        bridge_identity(upstream_bridge(dev))
    }
}

#[cfg(nv_rs_unified)]
pub(crate) fn bridge_identity_present(vid_did: u32, dsn: u64) -> i32 {
    let (vendor, device) = (vid_did >> 16, vid_did & 0xffff);
    if matches!(vendor, 0 | 0xffff) || device == 0xffff {
        return EINVAL;
    }
    let mut bridge = ptr::null_mut();
    let mut absent = 0;
    // SAFETY: pci_get_device consumes the previous reference. An early
    // return releases the current reference explicitly.
    unsafe {
        loop {
            bridge = bindings::pci_get_device(vendor, device, bridge);
            let Some(dev) = bridge.as_ref() else { return absent };
            if dev.pcie_cap == 0 || dev.bus.is_null()
                || (dev.hdr_type != 1 && dev.subordinate.is_null())
            {
                continue;
            }
            match checked_dsn(bridge) {
                Ok(value) if value == dsn => {
                    bindings::pci_dev_put(bridge);
                    return 1;
                }
                Err(_) => absent = EIO,
                Ok(_) => {}
            }
        }
    }
}

#[cfg(nv_rs_unified)]
pub(crate) unsafe fn upstream_restore_target_gen(
    pci: *mut c_void,
    target: u32,
    key: u64,
    vid_did: u32,
    dsn: u64,
) -> i32 {
    // SAFETY: the caller pins the PCI lease for both validation and the write.
    unsafe {
        if pci.is_null() || crate::pci_adapter_native::nv_rs_pci_is_removed(pci) {
            return ENODEV;
        }
        if key == 0 || !(1..=5).contains(&target) {
            return EINVAL;
        }
        let dev = nv_rs_pci_pdev(pci).cast::<bindings::pci_dev>();
        if dev.is_null() {
            return EINVAL;
        }
        let bridge = upstream_bridge(dev);
        match bridge_identity(bridge) {
            Ok(id) if id == (key, vid_did, dsn) => write_target_gen(bridge, target),
            Ok(_) => ENODEV,
            Err((rc, _)) => rc,
        }
    }
}

fn link_max(bridge: *mut bindings::pci_dev) -> Result<u32, i32> {
    let mut cap = 0;
    let rc = unsafe {
        bindings::pcie_capability_read_dword(bridge, bindings::PCI_EXP_LNKCAP as i32, &mut cap)
    };
    if rc == 0 && cap != u32::MAX { Ok(cap & bindings::PCI_EXP_LNKCAP_SLS) } else { Err(if rc < 0 { rc } else { EIO }) }
}

fn link_ctl(bridge: *mut bindings::pci_dev) -> Result<u16, i32> {
    let mut ctl = 0;
    let rc = unsafe {
        bindings::pcie_capability_read_word(bridge, bindings::PCI_EXP_LNKCTL2 as i32, &mut ctl)
    };
    if rc == 0 && ctl != u16::MAX { Ok(ctl) } else { Err(if rc < 0 { rc } else { EIO }) }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_pci_upstream_max_gen(pci: *mut c_void) -> u32 {
    let dev = unsafe { nv_rs_pci_pdev(pci) }.cast::<bindings::pci_dev>();
    if dev.is_null() {
        return 0;
    }
    let bridge = unsafe { upstream_bridge(dev) };
    if bridge.is_null() {
        0
    } else {
        link_max(bridge).unwrap_or(0)
    }
}

#[cfg_attr(not(nv_rs_unified), no_mangle)]
pub(crate) unsafe fn nv_rs_pci_upstream_get_target_gen(pci: *mut c_void) -> i32 {
    let dev = unsafe { nv_rs_pci_pdev(pci) }.cast::<bindings::pci_dev>();
    if dev.is_null() {
        return EINVAL;
    }
    let bridge = unsafe { upstream_bridge(dev) };
    if bridge.is_null() {
        ENODEV
    } else {
        match link_ctl(bridge) {
            Ok(ctl) => (u32::from(ctl) & bindings::PCI_EXP_LNKCTL2_TLS) as i32,
            Err(rc) => rc,
        }
    }
}

#[cfg_attr(not(nv_rs_unified), no_mangle)]
pub(crate) unsafe fn nv_rs_pci_upstream_set_target_gen(pci: *mut c_void, target: u32) -> i32 {
    let dev = unsafe { nv_rs_pci_pdev(pci) }.cast::<bindings::pci_dev>();
    if dev.is_null() || !(1..=5).contains(&target) {
        return EINVAL;
    }
    let bridge = unsafe { upstream_bridge(dev) };
    if bridge.is_null() {
        return ENODEV;
    }
    write_target_gen(bridge, target)
}

fn write_target_gen(bridge: *mut bindings::pci_dev, target: u32) -> i32 {
    let maximum = match link_max(bridge) {
        Ok(v) => v,
        Err(rc) => return rc,
    };
    if target > maximum {
        return EINVAL;
    }
    let ctl = match link_ctl(bridge) {
        Ok(v) => v,
        Err(rc) => return rc,
    };
    let mask = bindings::PCI_EXP_LNKCTL2_TLS as u16;
    // SAFETY: the caller retains the bridge and LNKCAP bounds the speed.
    let rc = unsafe {
        bindings::pcie_capability_write_word(
            bridge,
            bindings::PCI_EXP_LNKCTL2 as i32,
            (ctl & !mask) | ((target as u16) & mask),
        )
    };
    if rc > 0 { EIO } else { rc }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_bringup_note(pci: *mut c_void, code: u32, value: u32) {
    // SAFETY: the adapter supplies its retained PCI lease or null.
    unsafe { bringup_note(pci, code, value) }
}

/// The caller holds the PCI lease for the duration of the log operation.
pub(crate) unsafe fn bringup_note(pci: *mut c_void, code: u32, value: u32) {
    if !pci.is_null() {
        unsafe {
            bindings::_dev_info(
                nv_rs_pci_device(pci).cast(),
                c"bringup note %08x %08x\n".as_ptr().cast(),
                code,
                value,
            );
        }
    }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_hardware_inventory_log(pci: *mut c_void, offset: u32, value: u32) {
    if !pci.is_null() {
        unsafe {
            bindings::_dev_info(
                nv_rs_pci_device(pci).cast(),
                c"inventory %06x %08x\n".as_ptr().cast(),
                offset,
                value,
            );
        }
    }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_hardware_inventory_firmware(
    pci: *mut c_void,
    error: i32,
    records: u32,
    bytes: u32,
) {
    if pci.is_null() {
        return;
    }
    let dev = unsafe { nv_rs_pci_device(pci) }.cast();
    unsafe {
        if error != 0 {
            bindings::_dev_info(
                dev,
                c"inventory firmware container unavailable: %d\n"
                    .as_ptr()
                    .cast(),
                error,
            );
        } else {
            bindings::_dev_info(
                dev,
                c"inventory firmware container: %u records, %u bytes\n"
                    .as_ptr()
                    .cast(),
                records,
                bytes,
            );
        }
    }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_firmware_request(
    pci: *mut c_void,
    name: *const c_char,
    data: *mut *const u8,
    size: *mut usize,
    handle: *mut *mut c_void,
) -> i32 {
    if pci.is_null() || name.is_null() || data.is_null() || size.is_null() || handle.is_null() {
        return EINVAL;
    }
    let mut firmware = ptr::null();
    let device = unsafe { nv_rs_pci_device(pci) }.cast();
    let mut rc = unsafe { bindings::request_firmware(&mut firmware, name, device) };
    if rc == -(bindings::ENOENT as i32) {
        let mut private_name = [0u8; 256];
        let stock_name = unsafe { core::ffi::CStr::from_ptr(name.cast()) };
        match firmware_store_native::retained_name(stock_name, &mut private_name) {
            Ok(Some(fallback)) => {
                rc = unsafe { bindings::request_firmware_direct(&mut firmware, fallback.as_ptr().cast(), device) };
            }
            Ok(None) => {}
            Err(()) => return -(bindings::ENAMETOOLONG as i32),
        }
    }
    if rc != 0 {
        return rc;
    }
    // The kernel firmware loader owns this buffer through the matching release.
    unsafe {
        data.write((*firmware).data);
        size.write((*firmware).size);
        handle.write(firmware.cast_mut().cast());
    }
    0
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_firmware_release(handle: *mut c_void) {
    unsafe { bindings::release_firmware(handle.cast()) };
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_p0_gpc_clamp_log(gpu_id: u32, req_ndiv: u32, req_khz: u32, applied_ndiv: u32, applied_khz: u32) {
    unsafe { bindings::_printk(c"\x016nvidia_rs: GV100 P0 GPC NDIV request capped gpu=0x%08x: requested %u (%u.%u MHz), applied %u (%u.%u MHz); boot-voltage cap active (LOGIC rail raise not confirmed)\n".as_ptr().cast(), gpu_id,
            req_ndiv, req_khz / 1000, (req_khz % 1000) / 100,
            applied_ndiv, applied_khz / 1000, (applied_khz % 1000) / 100); }
}

#[cfg(nv_rs_unified)]
pub(crate) fn hbm_clock_outcome_log(
    outcome: nv_rs_core::gpu::hbm_clock::HbmOutcome,
    requested_ndiv: u8,
    current_khz: u32,
    survey: Option<nv_rs_core::gpu::hbm_clock::HbmSurveyFault>,
) {
    use nv_rs_core::gpu::hbm_clock::{HbmOutcome, HbmSurveyFaultKind};
    let requested_ndiv = u32::from(requested_ndiv);
    let (fault_fbpa, fault_value) = survey.map_or((0, 0), |fault| (u32::from(fault.fbpa), fault.value));
    let mut fault = [0 as kernel::ffi::c_char; 80];
    let mhz = current_khz / 1000;
    let mhz_tenth = (current_khz % 1000) / 100;
    let (format, first, second) = match survey.map(|fault| fault.kind) {
        Some(HbmSurveyFaultKind::CanaryMismatch) => (c"PMC_BOOT_0 read 0x%08x, not GV100", fault_value, 0),
        Some(HbmSurveyFaultKind::CfgUnreadable) => (c"FBPA %u PLL config unreadable (0x%08x)", fault_fbpa, fault_value),
        Some(HbmSurveyFaultKind::CoeffUnreadable) => (c"FBPA %u PLL coefficient unreadable (0x%08x)", fault_fbpa, fault_value),
        Some(HbmSurveyFaultKind::PllUnlocked) => (c"FBPA %u PLL not locked (config 0x%08x)", fault_fbpa, fault_value),
        Some(HbmSurveyFaultKind::CoeffMismatch) => (c"FBPA %u PLL coefficient 0x%08x differs from the first enabled FBPA", fault_fbpa, fault_value),
        Some(HbmSurveyFaultKind::FbpaCountUnusable) => (c"FBPA count 0x2243c unusable (0x%08x)", fault_value, 0),
        Some(HbmSurveyFaultKind::FbioFuseUnusable) => (c"FBIO floorsweep fuse 0x21c14 unusable (0x%08x)", fault_value, 0),
        None => (c"no survey fault", 0, 0),
    };
    unsafe { bindings::scnprintf(fault.as_mut_ptr(), fault.len(), format.as_ptr().cast(), first, second); }
    match outcome {
        HbmOutcome::Disabled => unsafe { bindings::_printk(c"\x016nvidia_rs: GV100 HBM2 clock: left at %u.%u MHz (v100_hbm_ndiv=0)\n".as_ptr().cast(), mhz, mhz_tenth); },
        HbmOutcome::NonStockPll => unsafe { bindings::_printk(c"\x014nvidia_rs: GV100 HBM2 clock: v100_hbm_ndiv=%u not applied, PLL is not at a stock coefficient; left at %u.%u MHz\n".as_ptr().cast(), requested_ndiv, mhz, mhz_tenth); },
        HbmOutcome::AlreadyAtTarget => unsafe { bindings::_printk(c"\x016nvidia_rs: GV100 HBM2 clock: already at %u.%u MHz, v100_hbm_ndiv=%u needs no change\n".as_ptr().cast(), mhz, mhz_tenth, requested_ndiv); },
        HbmOutcome::SurveyFailed => unsafe { if requested_ndiv != 0 { bindings::_printk(c"\x014nvidia_rs: GV100 HBM2 clock: survey failed (%s); target coefficient not written, v100_hbm_ndiv=%u ignored until the next bring-up\n".as_ptr().cast(), fault.as_ptr(), requested_ndiv); } else { bindings::_printk(c"\x016nvidia_rs: GV100 HBM2 clock: survey failed (%s); target coefficient not written, v100_hbm_ndiv writes are ignored until the next bring-up\n".as_ptr().cast(), fault.as_ptr()); } },
        HbmOutcome::RolledBack => unsafe { bindings::_printk(c"\x014nvidia_rs: GV100 HBM2 clock: v100_hbm_ndiv=%u did not lock or read back; rolled back to %u.%u MHz, further changes ignored until the next bring-up\n".as_ptr().cast(), requested_ndiv, mhz, mhz_tenth); },
        HbmOutcome::ClockUnknown => unsafe { bindings::_printk(c"\x013nvidia_rs: GV100 HBM2 clock: v100_hbm_ndiv=%u failed and the rollback could not be verified; live HBM2 clock unknown, further changes ignored until the next bring-up\n".as_ptr().cast(), requested_ndiv); },
        HbmOutcome::WriteInhibited => unsafe { bindings::_printk(c"\x014nvidia_rs: GV100 HBM2 clock: v100_hbm_ndiv=%u ignored, an earlier failure disabled HBM2 clock changes until the next bring-up\n".as_ptr().cast(), requested_ndiv); },
        HbmOutcome::RolledBackSurveyLost => unsafe { bindings::_printk(c"\x013nvidia_rs: GV100 HBM2 clock: v100_hbm_ndiv=%u did not lock or read back and was rolled back, but the survey after the rollback failed (%s); live HBM2 clock unknown, further changes ignored until the next bring-up\n".as_ptr().cast(), requested_ndiv, fault.as_ptr()); },
        HbmOutcome::CanaryFailed => unsafe { bindings::_printk(c"\x014nvidia_rs: GV100 HBM2 clock: v100_hbm_ndiv=%u not applied (%s); left at %u.%u MHz\n".as_ptr().cast(), requested_ndiv, fault.as_ptr(), mhz, mhz_tenth); },
        HbmOutcome::PrechargeUnconfirmed => kernel::pr_warn!("GV100 HBM2 clock: PMU did not confirm precharge time. Ignoring v100_hbm_ndiv={} until the next bring-up\n", requested_ndiv),
        HbmOutcome::Unlocked => {} // Successful changes use the dedicated clock log.
    }
}

// Direct same-crate calls to native Rust modules.
#[cfg(nv_rs_unified)]
use crate::pci_adapter_native::nv_rs_pci_device;
#[cfg(nv_rs_unified)]
use crate::pci_adapter_native::nv_rs_pci_gsp_domain;
#[cfg(nv_rs_unified)]
use crate::pci_adapter_native::nv_rs_pci_put;
#[cfg(nv_rs_unified)]
use crate::thread_state_native::nv_rs_thread_lock;

// Direct same-crate calls to native Rust modules.
#[cfg(nv_rs_unified)]
use crate::scheduling_native::nv_rs_os_context;
#[cfg(nv_rs_unified)]
use crate::pci_adapter_native::lease_get;
#[cfg(not(nv_rs_unified))]
use self::nv_rs_pci_get as lease_get;
#[cfg(nv_rs_unified)]
use crate::pci_adapter_native::nv_rs_pci_mark_removed;
#[cfg(nv_rs_unified)]
use crate::pci_adapter_native::nv_rs_pci_pdev;
#[cfg(nv_rs_unified)]
use crate::thread_state_native::nv_rs_thread_unlock;

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_pci_ids(pci: *mut c_void) -> u32 {
    let pdev = unsafe { nv_rs_pci_pdev(pci).cast::<bindings::pci_dev>().as_ref() };
    pdev.map_or(0, |dev| (u32::from(dev.vendor) << 16) | u32::from(dev.device))
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_copy_owned(destination: *mut c_void, source: *const c_void, bytes: usize) {
    let dst = destination.cast::<u8>();
    let src = source.cast::<u8>();
    for i in 0..bytes {
        unsafe { dst.add(i).write_volatile(src.add(i).read_volatile()) };
    }
}

#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_firmware_request_nowarn(pci: *mut c_void, name: *const c_char, data: *mut *const u8, size: *mut usize, handle: *mut *mut c_void) -> i32 {
    if pci.is_null() || name.is_null() || data.is_null() || size.is_null() || handle.is_null() { return EINVAL; }
    let mut firmware = ptr::null();
    let device = unsafe { nv_rs_pci_device(pci) }.cast();
    let rc = unsafe { bindings::request_firmware_direct(&mut firmware, name, device) };
    if rc != 0 { return rc; }
    unsafe { data.write((*firmware).data); size.write((*firmware).size); handle.write(firmware.cast_mut().cast()); }
    0
}
#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_firmware_probe(pci: *mut c_void, name: *const u8) -> i32 {
    let mut data = ptr::null(); let mut size = 0; let mut handle = ptr::null_mut();
    let rc = unsafe { nv_rs_firmware_request_nowarn(pci, name.cast(), &mut data, &mut size, &mut handle) };
    if rc == 0 { unsafe { nv_rs_firmware_release(handle) }; }
    rc
}

static PROVENANCE_ATTEMPT: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

pub(crate) fn begin_firmware_provenance(pci: *mut c_void, generation: u64) -> u64 {
    if !crate::registry_native::params::firmware_provenance() || pci.is_null() {
        return 0;
    }
    let attempt = PROVENANCE_ATTEMPT.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
    unsafe {
        bindings::_dev_info(
            nv_rs_pci_device(pci).cast(),
            c"provenance v2 begin attempt=%llu generation=%llu\n".as_ptr().cast(),
            attempt, generation,
        );
    }
    attempt
}

pub(crate) fn report_firmware_provenance(pci: *mut c_void, attempt: u64, role: u32, version: &[u8], bytes: &[u8]) {
    if attempt == 0 || pci.is_null() || version.is_empty() || version.len() > 32 || bytes.is_empty() {
        return;
    }
    let mut digest = [0u8; 32];
    unsafe {
        bindings::sha256(bytes.as_ptr(), bytes.len(), digest.as_mut_ptr());
        bindings::_dev_info(
            nv_rs_pci_device(pci).cast(),
            c"provenance v2 staged attempt=%llu role=%u version=%.*s size=%zu sha256=%*phN\n".as_ptr().cast(),
            attempt, role, version.len() as i32, version.as_ptr(), bytes.len(), 32i32, digest.as_ptr(),
        );
    }
}

pub(crate) fn report_aux_firmware_provenance(
    pci: *mut c_void, attempt: u64, role: u32, source: u32, bytes: &[u8],
) {
    if attempt == 0 || pci.is_null() || role > 3 || source > 2 || bytes.is_empty() {
        return;
    }
    let mut digest = [0u8; 32];
    unsafe {
        bindings::sha256(bytes.as_ptr(), bytes.len(), digest.as_mut_ptr());
        bindings::_dev_info(
            nv_rs_pci_device(pci).cast(),
            c"provenance v2 auxiliary attempt=%llu role=%u source=%u size=%zu sha256=%*phN\n".as_ptr().cast(),
            attempt, role, source, bytes.len(), 32i32, digest.as_ptr(),
        );
    }
}

// Standalone FFI declarations for individually compiled oracle and guest modules.
#[cfg(not(nv_rs_unified))]
unsafe extern "C" {
    fn nv_rs_pci_device(pci: *mut c_void) -> *mut c_void;
    fn nv_rs_pci_gsp_domain(pci: *mut c_void) -> u32;
    fn nv_rs_pci_put(pci: *mut c_void);
    fn nv_rs_thread_lock(lock: *mut c_void) -> c_ulong;
    fn nv_rs_os_context() -> u32;
    fn nv_rs_pci_get(pci: *mut c_void) -> bool;
    fn nv_rs_pci_mark_removed(pci: *mut c_void);
    fn nv_rs_pci_pdev(pci: *mut c_void) -> *mut c_void;
    fn nv_rs_thread_unlock(lock: *mut c_void, flags: c_ulong);
}
