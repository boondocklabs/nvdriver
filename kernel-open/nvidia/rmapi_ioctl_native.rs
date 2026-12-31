// SPDX-License-Identifier: MIT

//! RMAPI ioctl transport, typed dispatch and userspace copies.

use rmapi_file::{nv_rs_rmapi_gpu_operations, nv_rs_rmapi_operations};

use rmapi_userd::UserdLock;

use core::{
    ffi::c_void,
    marker::PhantomData,
    mem::{self, MaybeUninit},
    ptr,
    sync::atomic::{AtomicI32, AtomicI64, AtomicUsize, Ordering},
};
use kernel::{bindings as b, task::Task};

use rmapi_nice::{nv_rs_gpu_nice_apply_params_locked, nv_rs_gpu_nice_schedule_if_active};

#[cfg(target_arch = "aarch64")]
mod arm64_page_protection;
mod ioctl_envelope;
mod page_layout;
pub(crate) mod rmapi_device_state;
#[cfg(not(nv_rs_rmapi_edu))]
pub(crate) mod rmapi_dmabuf;
#[cfg(not(nv_rs_rmapi_edu))]
pub(crate) mod rmapi_events;
#[cfg(all(nv_rs_unified, not(nv_rs_edu_guest)))]
pub(crate) mod rmapi_pgraph_rc;
#[cfg(all(nv_rs_unified, not(nv_rs_rmapi_edu)))]
pub(crate) mod rmapi_bar1_dynamic;
#[cfg(all(nv_rs_unified, not(nv_rs_rmapi_edu)))]
mod rmapi_bar1_lifecycle;
mod rmapi_external;
pub(crate) mod rmapi_file;
pub(crate) mod rmapi_globals;
pub(crate) mod rmapi_semsurf;
#[cfg(all(nv_rs_unified, not(nv_rs_edu_guest), not(CONFIG_PREEMPT_RT)))]
pub(crate) mod rmapi_nonstall;
pub(crate) mod rmapi_host_dma;
pub(crate) mod rmapi_kernel_init;
mod rmapi_mmap;
#[cfg(nv_rs_unified)]
mod rmapi_sleep_io;
#[cfg(nv_rs_unified)]
pub(crate) use rmapi_sleep_io::{fail_user_mappings, pause_user_mappings};
pub(crate) mod rmapi_mmio;
pub(crate) mod rmapi_nice;
pub(crate) mod rmapi_pages;
pub(crate) mod rmapi_pci_node;
pub(crate) mod rmapi_pins;
mod rmapi_platform_mmap;
#[cfg(CONFIG_PROC_FS)]
mod rmapi_proc_gpu;
#[cfg(CONFIG_PROC_FS)]
pub(crate) use rmapi_proc_gpu::active_driver_version;
#[cfg(CONFIG_PROC_FS)]
mod rmapi_proc_prio;
pub(crate) mod rmapi_system_view;
mod page_cache;
pub(crate) mod kms_pages;
pub(crate) mod rmapi_trace;
pub(crate) mod rmapi_userd;
use ioctl_envelope::Request;

const EINVAL: i32 = -(b::EINVAL as i32);
const EFAULT: i32 = -(b::EFAULT as i32);
const ENOMEM: i32 = -(b::ENOMEM as i32);
const ERESTARTSYS: i32 = -(b::ERESTARTSYS as i32);

const CONTROL: u32 = 0x2a;
const ALLOC: u32 = 0x2b;
const REGISTER_FD: u32 = 0xc9;
const ALLOC_OS_EVENT: u32 = 0xce;
const FREE_OS_EVENT: u32 = 0xcf;
const GET_EVENT: u32 = 0x52;
const QUERY_INTR: u32 = 0xd5;
const SET_NUMA: u32 = 0xd8;
const EXPORT_DMABUF: u32 = 0xd9;
const INLINE_IOCTL_WORDS: usize = 8;
const MAX_GPUS: usize = 32;

#[cfg(nv_rs_unified)]
use crate::nv_rs_core::rmapi::memory::OsDescPin;

#[cfg(not(nv_rs_unified))]
#[repr(C)]
struct OsDescPin {
    address: u64,
    pages: u64,
    token: u64,
    status: u32,
    writable: bool,
    taken: bool,
    created_id: u64,
}

struct PinnedDescriptor(OsDescPin);

impl Drop for PinnedDescriptor {
    fn drop(&mut self) {
        let pin = &self.0;
        if pin.token != 0 && !pin.taken {
            rmapi_pins::nv_rs_rmapi_os_unlock_user_pages(pin.token);
        }
    }
}

#[cfg(nv_rs_unified)]
type Write = crate::rmapi_node::RmapiWrite;
#[cfg(not(nv_rs_unified))]
#[repr(C)]
struct Write {
    address: u64,
    data: *const u8,
    length: usize,
    inline_data: [u8; 64],
    use_inline: bool,
}

// Shared layout of nv_rs_rmapi_file in rmapi_node.c.
#[repr(C)]
struct FileContext {
    owner: u64,
    gpu: i32,
    generation: u32,
    control: *mut b::file,
    file: *mut b::file,
    userd_control: *mut b::file,
    userd_pgoff: usize,
    userd_file: bool,
    userd_gpu_id: u32,
    userd_block: u32,
    userd_map_refs: u32,
    userd_link: b::list_head,
    #[cfg(nv_rs_unified)]
    io_next: *mut FileContext,
    #[cfg(nv_rs_unified)]
    io_pgoff: usize,
    #[cfg(nv_rs_unified)]
    io_bytes: u64,
    wait: b::wait_queue_head,
    events: AtomicUsize,
    queue_lock: b::spinlock_t,
    queued: AtomicUsize,
    first: *mut DataEvent,
    last: *mut DataEvent,
    semsurf_ready: AtomicUsize,
}

// Shared layout of nv_rs_rmapi_gpu_node in rmapi_node.c.
#[repr(C)]
struct GpuNode {
    misc: b::miscdevice,
    name: [core::ffi::c_char; 32],
    bdf: [core::ffi::c_char; 32],
    live: bool,
    pascal_userd_gpu: bool,
    userd_runtime_live: bool,
    userd_pm_lost: bool,
    #[cfg(nv_rs_unified)]
    mapping_state: rmapi_sleep_io::State,
    #[cfg(nv_rs_unified)]
    dyn_bar1_live: bool,
    #[cfg(nv_rs_unified)]
    dyn_bar1_lost: bool,
    #[cfg(nv_rs_unified)]
    static_bar1_end: Option<u64>,
    #[cfg(all(nv_rs_unified, not(nv_rs_rmapi_edu)))]
    bar1: rmapi_bar1_lifecycle::Lifecycle,
    generation: u32,
    read32: Option<unsafe extern "C" fn(*mut c_void, u64, *mut u32) -> i32>,
    release: Option<unsafe extern "C" fn(*mut c_void)>,
    cookie: *mut c_void,
    owner: *mut c_void,
    pdev: *mut b::pci_dev,
    device: *mut b::device,
    device_id: u16,
    dma_bits: u8,
    irq: u32,
    gpu_id: u32,
    boot0: u32,
    runtime_start_users: AtomicI32,
    #[cfg(nv_rs_unified)]
    rtd3: core::sync::atomic::AtomicBool,
    idle_pstate_mode: AtomicI32,
    idle_pstate_transitions: AtomicI64,
    idle_pstate_total_secs: AtomicI64,
    power_cap_mw: AtomicI64,
    #[cfg(nv_rs_unified)]
    tgp: crate::nv_rs_core::gpu::nvpcf::TgpPublication,
    gcx: AtomicUsize,
    tensor_fp32_rate: AtomicI32,
    minor_index: i32,
    #[cfg(CONFIG_PROC_FS)]
    proc_dir: *mut b::proc_dir_entry,
    #[cfg(CONFIG_PROC_FS)]
    caps_dir: *mut b::proc_dir_entry,
}

#[allow(improper_ctypes)]
unsafe extern "C" {
    static mut nv_rs_rmapi_lock: b::mutex;
    static mut nv_rs_rmapi_state: *mut c_void;
    fn nv_rs_gpu_slot_is_live_gen(minor: u32, generation: u32) -> bool;
    static mut nv_rs_rmapi_userd_lock: b::mutex;
    static mut nv_rs_rmapi_gpu_nodes: [GpuNode; MAX_GPUS];
    fn nv_rs_rmapi_register_fd(
        caller_registered: bool,
        target_control: bool,
        target_registered: bool,
        same_file: bool,
    ) -> u32;
    fn nv_rs_runtime_engines() -> bool;
    #[cfg(not(nv_rs_unified))]
    fn nv_rs_gpu_slot_set_numa(gpu: u32, status: i32) -> bool;

    fn nv_rs_unpriv_profiling() -> bool;
    fn nv_rs_gpu_nice_has_tracked(node: *mut c_void) -> bool;
    #[cfg(not(any(nv_rs_unified, nv_rs_rmapi_edu)))]
    #[link_name = "nv_rs_gpu_dispatch_pending_kcbs"]
    fn standalone_dispatch_pending_kcbs();
    fn nv_rs_rmapi_prepare_alloc(
        control: bool,
        top: *const u8,
        top_size: usize,
        address: *mut u64,
        length: *mut usize,
    ) -> i32;
    fn nv_rs_rmapi_prepare(
        node: *mut c_void,
        owner: u64,
        file_owner: u64,
        admin: bool,
        control: bool,
        gpu_access: u32,
        command: u32,
        top: *mut u8,
        len: usize,
        address: *mut u64,
        length: *mut usize,
        result: *mut i32,
    ) -> i32;
    #[cfg(not(nv_rs_unified))]
    #[link_name = "nv_rs_rmapi_nested_plan"]
    fn standalone_nested_plan(
        node: *mut c_void, owner: u64, file_owner: u64,
        top: *const u8,
        top_len: usize,
        params: *const u8,
        params_len: usize,
        input: *mut u64,
        output: *mut u64,
        length: *mut usize,
    ) -> i32;
    #[cfg(not(nv_rs_unified))]
    fn nv_rs_rmapi_os_desc_request(command: u32, top: *const u8, len: usize, control: bool, out: *mut OsDescPin) -> bool;
    fn nv_rs_rmapi_execute(
        node: *mut c_void,
        owner: u64,
        file_owner: u64,
        admin: bool,
        control: bool,
        gpu_access: u32,
        command: u32,
        top: *mut u8,
        top_len: usize,
        params: *mut u8,
        params_len: usize,
        nested: *mut u8,
        nested_len: usize,
        writes: *mut Write,
        write_count: *mut u32,
        os_desc: *mut OsDescPin,
        build_major: *mut u32,
    ) -> i32;
    fn nv_rs_rmapi_reserve_build_version() -> usize;
    fn nv_rs_rmapi_finish_build_version(reservation: usize, major: u32);
    #[cfg(not(nv_rs_unified))]
    fn nv_rs_rmapi_nested_copy_out(top: *const u8, top_length: usize) -> bool;
    fn nv_rs_rmapi_copy_fault(command: u32, top: *mut u8, len: usize, output: bool) -> i32;
}

// Only the higher-order WB pool currently has a shrinker in the Rust adapter.
#[cfg(all(nv_rs_unified, not(nv_rs_rmapi_edu)))]
pub(crate) fn reclaimable_pool_pages() -> u64 {
    rmapi_pages::wb::pages()
}

#[cfg(not(nv_rs_unified))]
unsafe extern "Rust" {
    #[link_name = "nv_rs_rmapi_params_copy_out"]
    fn standalone_params_copy_out(command: u32, top: &[u8], params: &[u8], had_nonzero_tail: bool) -> bool;
}

/// Called during serialized UVM registration and removal, inside RM's lifetime.
pub(crate) unsafe fn devnode_class() -> *mut b::class {
    unsafe { rmapi_kernel_init::devnode_class() }
}

pub(crate) struct NodeLock;

impl NodeLock {
    fn lock() -> Result<Self, i32> {
        rmapi_globals::WAITERS.fetch_add(1, Ordering::Relaxed);
        let rc = unsafe { b::mutex_lock_interruptible(&raw mut nv_rs_rmapi_lock) };
        rmapi_globals::WAITERS.fetch_sub(1, Ordering::Relaxed);
        if rc != 0 {
            return Err(ERESTARTSYS);
        }
        Ok(Self::acquired())
    }

    pub(crate) fn uninterruptible() -> Self {
        rmapi_globals::lock_node();
        Self
    }

    #[cfg(not(nv_rs_rmapi_edu))]
    fn try_lock() -> Option<Self> {
        (unsafe { b::mutex_trylock(&raw mut nv_rs_rmapi_lock) } != 0).then(Self::acquired)
    }

    fn acquired() -> Self {
        #[cfg(all(nv_rs_unified, not(CONFIG_PREEMPT_RT)))]
        rmapi_events::completion_irq::invalidate();
        Self
    }

    fn state(&self) -> *mut c_void {
        unsafe { ptr::read(&raw const nv_rs_rmapi_state) }
    }
}

/// Serialize the ACPI notification with event registration and teardown.
#[cfg(all(nv_rs_unified, not(nv_rs_rmapi_edu)))]
pub(crate) fn notify_nvpcf() {
    let lock = NodeLock::uninterruptible();
    // SAFETY: the node cannot be unpublished or freed while this guard lives.
    if let Some(node) = unsafe { lock.state().cast::<crate::rmapi_node::Node>().as_ref() } {
        crate::gsp_route::post_nvpcf_events(node);
    }
}

impl Drop for NodeLock {
    fn drop(&mut self) {
        // SAFETY: each acquired guard releases its node lock exactly once.
        unsafe { rmapi_globals::unlock_node() };
    }
}

fn user(address: u64) -> *mut c_void {
    ptr::without_provenance_mut(address as usize)
}

fn request(command: u32, argument: usize) -> Result<Request, i32> {
    Request::decode(command, argument as u64, |pointer, header| unsafe {
        b::copy_from_user(header.as_mut_ptr().cast(), user(pointer), header.len()) == 0
    })
}

struct Buffer<'scratch> {
    data: *mut u8,
    len: usize,
    owned: bool,
    scratch: PhantomData<&'scratch mut [u64; INLINE_IOCTL_WORDS]>,
}

impl<'scratch> Buffer<'scratch> {
    const fn empty() -> Self {
        Self {
            data: ptr::null_mut(),
            len: 0,
            owned: false,
            scratch: PhantomData,
        }
    }

    fn read(address: u64, len: usize, may_vmalloc: bool) -> Result<Self, i32> {
        let data = unsafe {
            if may_vmalloc {
                b::__kvmalloc_node_noprof(len, ptr::null_mut(), 1, b::GFP_KERNEL_ACCOUNT, b::NUMA_NO_NODE)
            } else {
                b::__kmalloc_noprof(len.max(1), b::GFP_KERNEL_ACCOUNT)
            }
        };
        if data.is_null() {
            return Err(ENOMEM);
        }
        Self {
            data: data.cast(),
            len,
            owned: true,
            scratch: PhantomData,
        }
        .copy_from_user(address)
    }

    fn read_top(
        address: u64,
        len: usize,
        inline: &'scratch mut MaybeUninit<[u64; INLINE_IOCTL_WORDS]>,
    ) -> Result<Self, i32> {
        if len > size_of::<[u64; INLINE_IOCTL_WORDS]>() {
            return Self::read(address, len, false);
        }
        Self {
            data: inline.as_mut_ptr().cast(),
            len,
            owned: false,
            scratch: PhantomData,
        }
        .copy_from_user(address)
    }

    fn copy_from_user(self, address: u64) -> Result<Self, i32> {
        if unsafe { b::copy_from_user(self.data.cast(), user(address), self.len) } != 0 {
            return Err(EFAULT);
        }
        Ok(self)
    }

    fn reply(&self) -> &[u8] {
        if self.data.is_null() {
            return &[];
        }
        // SAFETY: The transport has initialized len bytes. Inline and
        // heap-backed buffers both live for the duration of this borrow.
        unsafe { core::slice::from_raw_parts(self.data, self.len) }
    }

    fn write(&self, address: u64) -> bool {
        unsafe { b::copy_to_user(user(address), self.data.cast(), self.len) == 0 }
    }

    fn word(&self, offset: usize) -> u32 {
        // Callers check the command-specific minimum length before reading.
        unsafe { self.data.add(offset).cast::<u32>().read_unaligned() }
    }

    fn qword(&self, offset: usize) -> u64 {
        unsafe { self.data.add(offset).cast::<u64>().read_unaligned() }
    }

    fn set_word(&self, offset: usize, value: u32) {
        unsafe { self.data.add(offset).cast::<u32>().write_unaligned(value) };
    }
}

impl Drop for Buffer<'_> {
    fn drop(&mut self) {
        if self.owned {
            unsafe { b::kvfree(self.data.cast()) };
        }
    }
}

#[derive(Default)]
struct Access {
    seen: u32,
    generation: [u32; MAX_GPUS],
}

unsafe extern "C" fn match_gpu(data: *const c_void, file: *mut b::file, _fd: u32) -> i32 {
    unsafe {
        if (*file).f_op != &raw const nv_rs_rmapi_gpu_operations {
            return 0;
        }
        let context = (*file).private_data.cast::<FileContext>();
        // misc_open initially stores the miscdevice in private_data. Read only
        // the identifying word until the per-file context is installed.
        if context.is_null() || (*context).owner != context.addr() as u64 {
            return 0;
        }
        let minor = (*context).gpu as usize;
        if minor >= MAX_GPUS {
            return 0;
        }
        let bit = 1u32 << minor;
        let access = data.cast_mut().cast::<Access>();
        if (*access).seen & bit == 0 {
            (*access).seen |= bit;
            (*access).generation[minor] = (*context).generation;
        }
        0
    }
}

impl Access {
    fn collect(command: u32, top: &Buffer<'_>) -> Self {
        let mut access = Self::default();
        // Only NV01_DEVICE_0 allocation consults the process's GPU fds.
        if command == ALLOC && top.len >= 16 && top.word(12) == 0x80 {
            unsafe {
                b::iterate_fd(
                    (*Task::current_raw()).files,
                    0,
                    Some(match_gpu),
                    (&raw mut access).cast(),
                );
            }
        }
        access
    }

    fn live_mask(&self, _lock: &NodeLock) -> u32 {
        let mut mask = 0;
        for (minor, generation) in self.generation.iter().enumerate() {
            let bit = 1u32 << minor;
            if self.seen & bit != 0
                && unsafe { nv_rs_gpu_slot_is_live_gen(minor as u32, *generation) }
            {
                mask |= bit;
            }
        }
        mask
    }
}

fn profiling_request(command: u32, top: &Buffer<'_>) -> bool {
    fn profiling_class(class: u32) -> bool {
        matches!(class, 0xb0cc | 0xb1cc | 0xb2cc)
    }
    match command {
        CONTROL if top.len >= 12 => {
            let ctrl = top.word(8);
            // Clearing NVLink counters requires an administrator, even when
            // unprivileged profiling is enabled.
            ctrl != 0x2080_3051
                && (matches!(ctrl >> 8, 0x208020 | 0x208030) || profiling_class(ctrl >> 16))
        }
        ALLOC if top.len >= 16 => profiling_class(top.word(12)),
        _ => false,
    }
}

const EPERM: i32 = -(b::EPERM as i32);
const INVALID_ARGUMENT: u32 = 0x1f;
const NO_EVENT: u32 = 0x57;

struct FileRef(*mut b::file);

impl Drop for FileRef {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { b::fput(self.0) };
        }
    }
}

struct PciRef(*mut b::pci_dev);
struct Bar1Device {
    pci: PciRef,
    #[cfg(nv_rs_unified)]
    binding: Option<crate::pci_adapter_native::rtd3::Binding>,
    #[cfg(nv_rs_unified)]
    minor: usize,
    #[cfg(nv_rs_unified)]
    generation: u32,
}

impl Drop for PciRef {
    fn drop(&mut self) {
        unsafe { b::pci_dev_put(self.0) };
    }
}

unsafe fn register(file: *mut b::file, context: *mut FileContext, top: &Buffer<'_>) -> i32 {
    if top.len != 4 {
        return EINVAL;
    }
    unsafe {
        let mut target = FileRef(b::fget(top.word(0)));
        let target_context =
            if !target.0.is_null() && (*target.0).f_op == &raw const nv_rs_rmapi_operations {
                (*target.0).private_data.cast::<FileContext>()
            } else {
                ptr::null_mut()
            };
        let _node = NodeLock::uninterruptible();
        let status = {
            let _userd = UserdLock::lock();
            nv_rs_rmapi_register_fd(
                !(*context).control.is_null()
                    || (!(*context).userd_control.is_null()
                        && (*context).userd_control != target.0),
                !target_context.is_null(),
                !target_context.is_null() && !(*target_context).control.is_null(),
                target.0 == file,
            )
        };
        if status != 0 {
            return EINVAL;
        }
        (*context).control = mem::replace(&mut target.0, ptr::null_mut());
        0
    }
}

// A stale open file can outlive device removal and reuse of its minor. Callers
// hold the same node lock from this check through the read or NUMA update.
fn matching_slot(_lock: &NodeLock, gpu: i32, generation: u32) -> Option<*mut GpuNode> {
    if (gpu as usize) >= MAX_GPUS {
        return None;
    }
    // SAFETY: the checked index is in range and the node lock pins this slot.
    unsafe {
        let node = gpu_node(gpu as usize);
        #[cfg(nv_rs_unified)]
        let current = crate::rmapi_node::memory_os::slot_live(gpu as u32, generation);
        #[cfg(not(nv_rs_unified))]
        let current = nv_rs_gpu_slot_is_live_gen(gpu as u32, generation);
        (current && (*node).live && (*node).generation == generation).then_some(node)
    }
}

fn query_interrupt(gpu: i32, generation: u32, top: &Buffer<'_>) -> i32 {
    if gpu < 0 || top.len != 8 {
        return EINVAL;
    }
    let mut interrupt = 0;
    {
        let lock = NodeLock::uninterruptible();
        if let Some(node) = matching_slot(&lock, gpu, generation) {
            // SAFETY: lock pins the same live callback and cookie until the read completes.
            unsafe {
                if let Some(read32) = (*node).read32 {
                    read32((*node).cookie, 0x100, &mut interrupt);
                }
            }
        }
    }
    top.set_word(0, interrupt);
    top.set_word(4, 0);
    0
}

fn set_numa(gpu: i32, generation: u32, top: &Buffer<'_>) -> i32 {
    if !unsafe { b::capable(b::CAP_SYS_ADMIN as i32) } {
        return EPERM;
    }
    if gpu < 0 || top.len != 4 {
        return EINVAL;
    }
    let status = top.word(0) as i32;
    if !(0..=5).contains(&status) {
        return EINVAL;
    }
    let lock = NodeLock::uninterruptible();
    if matching_slot(&lock, gpu, generation).is_some() {
        // SAFETY: lock keeps the validated generation live during the update.
        unsafe {
            #[cfg(nv_rs_unified)]
            crate::rmapi_node::memory_os::slot_set_numa(gpu as u32, status);
            #[cfg(not(nv_rs_unified))]
            nv_rs_gpu_slot_set_numa(gpu as u32, status);
        }
    }
    0
}

unsafe fn gpu_node(index: usize) -> *mut GpuNode {
    unsafe {
        (&raw mut nv_rs_rmapi_gpu_nodes)
            .cast::<GpuNode>()
            .add(index)
    }
}

fn bar1_device(gpu: i32) -> Option<Bar1Device> {
    let _lock = NodeLock::uninterruptible();
    unsafe {
        let node = if (gpu as usize) < MAX_GPUS && (*gpu_node(gpu as usize)).live {
            gpu_node(gpu as usize)
        } else {
            (0..MAX_GPUS)
                .map(|index| gpu_node(index))
                .find(|node| (**node).live && !(**node).pdev.is_null())?
        };
        let device = (*node).pdev;
        // A raw export could outlive a reprogramming of the aperture.
        if device.is_null() || ((*node).pascal_userd_gpu && nv_rs_runtime_engines()) {
            return None;
        }
        #[cfg(nv_rs_unified)]
        let binding = crate::pci_adapter_native::rtd3::binding(device).ok()?;
        Some(Bar1Device {
            pci: PciRef(b::pci_dev_get(device)),
            #[cfg(nv_rs_unified)]
            binding,
            #[cfg(nv_rs_unified)]
            minor: (*node).minor_index as usize,
            #[cfg(nv_rs_unified)]
            generation: (*node).generation,
        })
    }
}

#[cfg(nv_rs_rmapi_edu)]
fn export_dmabuf(gpu: i32, top: &Buffer<'_>) -> i32 {
    // Raw BAR1 export operates outside per-client RM allocation ownership.
    if !unsafe { b::capable(b::CAP_SYS_ADMIN as i32) } {
        return EPERM;
    }
    if top.len != 2608 {
        return EINVAL;
    }
    let offset = top.qword(552);
    let chunk_size = top.qword(1576);
    let size = if chunk_size != 0 {
        chunk_size
    } else {
        top.qword(24)
    };
    let fd = match bar1_device(gpu) {
        Some(device) if size > 0 => unsafe { nv_rs_dmabuf_export_bar1_fd(device.pci.0, offset, size) },
        _ => -1,
    };
    top.set_word(0, fd.max(-1) as u32);
    top.set_word(2600, if fd >= 0 { 0 } else { INVALID_ARGUMENT });
    0
}

// The caller keeps the context alive through the RMAPI mutex or the IRQ
// completion snapshot guard.
#[no_mangle]
pub(crate) unsafe extern "C" fn nv_rs_rmapi_file_post(owner: u64) {
    if owner != 0 {
        unsafe { rmapi_file_post(owner) };
    }
}

pub(crate) unsafe fn rmapi_file_post(owner: u64) {
    unsafe { rmapi_file_mark_ready(owner) };
    let context = ptr::with_exposed_provenance_mut::<FileContext>(owner as usize);
    unsafe { wake_rmapi_file(context) };
}

#[cfg(all(nv_rs_unified, not(CONFIG_PREEMPT_RT)))]
pub(crate) unsafe fn rmapi_file_wake_if_ready(owner: u64) -> bool {
    let context = ptr::with_exposed_provenance_mut::<FileContext>(owner as usize);
    if unsafe { (*context).events.load(Ordering::Acquire) } & 1 == 0 {
        return false;
    }
    unsafe { wake_rmapi_file(context) };
    true
}

pub(crate) unsafe fn rmapi_file_mark_ready(owner: u64) {
    let context = ptr::with_exposed_provenance_mut::<FileContext>(owner as usize);
    unsafe { (*context).events.fetch_or(1, Ordering::Release) };
}

unsafe fn wake_rmapi_file(context: *mut FileContext) {
    unsafe {
        b::__wake_up(
            &raw mut (*context).wait,
            b::TASK_INTERRUPTIBLE,
            1,
            ptr::null_mut(),
        );
    }
}

#[no_mangle]
unsafe extern "C" fn nv_rs_rmapi_poll(file: *mut b::file, wait: *mut b::poll_table_struct) -> u32 {
    unsafe {
        let context = (*file).private_data.cast::<FileContext>();
        if (*file).f_flags & b::O_NONBLOCK == 0 && !wait.is_null() {
            if let Some(queue) = (*wait)._qproc {
                queue(file, &raw mut (*context).wait, wait);
                // Pair with the wait-queue sleeper check, as Linux poll_wait does.
                core::sync::atomic::fence(Ordering::SeqCst);
            }
        }
        let events = &(*context).events;
        // Check after registering the waiter. A ready bit is still consumed
        // atomically because another poller or GET_EVENT can clear it.
        if (*context).queued.load(Ordering::Acquire) != 0
            || (*context).semsurf_ready.load(Ordering::Acquire) != 0
            || events.load(Ordering::Acquire) & 1 != 0
                && events.fetch_and(!1, Ordering::SeqCst) & 1 != 0
        {
            b::POLLPRI | b::POLLIN
        } else {
            0
        }
    }
}

unsafe fn direct(file: *mut b::file, req: &Request, top: &Buffer<'_>) -> Option<Result<i32, i32>> {
    unsafe {
        let context = (*file).private_data.cast::<FileContext>();
        let result = match req.command {
            REGISTER_FD => register(file, context, top),
            QUERY_INTR => query_interrupt((*context).gpu, (*context).generation, top),
            SET_NUMA => set_numa((*context).gpu, (*context).generation, top),
            #[cfg(nv_rs_rmapi_edu)]
            EXPORT_DMABUF => export_dmabuf((*context).gpu, top),
            GET_EVENT if top.len == 16 => {
                // Normal events never wait for an RM call. If there is a reserved
                // error, check the normal queue again after taking the node lock.
                let mut payload = dequeue(context);
                if payload.is_none() && (*context).semsurf_ready.load(Ordering::Acquire) != 0 {
                    let mut lock = match NodeLock::lock() {
                        Ok(lock) => lock,
                        Err(error) => return Some(Err(error)),
                    };
                    payload = dequeue(context).or_else(|| rmapi_semsurf::dequeue(&mut lock, context));
                }
                let status = if let Some(payload) = payload {
                    if b::copy_to_user(top.qword(0) as *mut _, payload.as_ptr().cast(), 16) == 0 { 0 } else { 0x1e }
                } else if (*context).events.fetch_and(!1, Ordering::SeqCst) & 1 != 0 { 0 } else { NO_EVENT };
                top.set_word(8, u32::from((*context).queued.load(Ordering::Acquire) != 0
                    || (*context).semsurf_ready.load(Ordering::Acquire) != 0));
                top.set_word(12, status);
                0
            }
            GET_EVENT => return Some(Err(EINVAL)),
            _ => return None,
        };
        Some(Ok(result))
    }
}

/// The dispatch lock was released before copyout. Match the recorded object
/// identity as well as the handle so a concurrent replacement survives.
#[inline(never)]
fn rollback_descriptor(top: &Buffer<'_>, created_id: u64) {
    let lock = NodeLock::uninterruptible();
    let client = top.word(0);
    let handle = top.word(0x28);
    // SAFETY: the lock owns the initialized node and serializes the engine table.
    // Only a successful NVOS32 import can record a nonzero identity.
    unsafe {
        #[cfg(nv_rs_unified)]
        if let Some(node) = lock.state().cast::<crate::rmapi_node::Node>().as_mut() {
            crate::rmapi_node::rollback_os_descriptor(node, client, handle, created_id);
        }
        #[cfg(nv_rs_rmapi_edu)]
        {
            unsafe extern "Rust" {
                #[link_name = "nv_rs_rmapi_rollback_os_desc"]
                fn edu_rollback_os_desc(
                    node: *mut c_void, client: u32, handle: u32, created_id: u64,
                );
            }
            edu_rollback_os_desc(lock.state(), client, handle, created_id);
        }
    }
}

// GUP and the two-page reply pin are cold. Keep their scratch out of the
// main ioctl frame and release mmap_lock before acquiring the node lock.
#[inline(never)]
fn pin_descriptor(
    req: &Request, top: &Buffer<'_>, control: bool, desc_reply: &mut Option<rmapi_pins::DescriptorReply>,
) -> Option<PinnedDescriptor> {
    #[cfg(nv_rs_unified)]
    let mut pin = crate::rmapi_node::os_desc_request(req.command, top.reply(), control)?;
    #[cfg(not(nv_rs_unified))]
    // SAFETY: the split EDU decoder initializes the descriptor on success.
    let mut pin = unsafe {
        let mut descriptor = MaybeUninit::uninit();
        if !nv_rs_rmapi_os_desc_request(req.command, top.data, top.len, control, descriptor.as_mut_ptr()) {
            return None;
        }
        descriptor.assume_init()
    };
    // SAFETY: the request was decoded from the owned block. The guard releases
    // the user pin unless the RM descriptor takes ownership of its token.
    unsafe {
        pin.status = rmapi_pins::nv_rs_rmapi_os_lock_user_pages(
            pin.address, pin.pages, pin.writable, &mut pin.token,
        );
        pin.status = rmapi_pins::descriptor_status(req.command, pin.status, pin.address, pin.pages);
        *desc_reply = rmapi_pins::DescriptorReply::admit(
            req.command, req.pointer, top.len, &mut pin.status,
        );
    }
    Some(PinnedDescriptor(pin))
}

#[cfg(nv_rs_unified)]
use crate::nv_rs_core::rmapi::node::Nested;
#[cfg(not(nv_rs_unified))]
struct Nested { input: u64, output: u64, len: usize }

// Only R580 CE capabilities need a file ABI lookup. The lock is dropped
// before the caller copies the nested userspace table.
#[cfg(nv_rs_unified)]
fn plan_nested(
    command: u32, owner: u64, file_owner: u64, top: &[u8], params: &[u8],
) -> Result<Option<Nested>, i32> {
    use crate::rmapi_node::Node;
    let Some(table) = Node::ce_caps_v1_nested(top, params) else {
        return Ok(Node::nested_plan(top, params));
    };
    if command != CONTROL { return Ok(None); }
    let lock = NodeLock::lock()?;
    // SAFETY: the guard pins the initialized RM node through this read.
    let node = unsafe { lock.state().cast::<Node>().as_ref() }.ok_or(EINVAL)?;
    Ok(node.r580_ce_caps_v1_for_file(file_owner, owner, top).then_some(table))
}

#[cfg(not(nv_rs_unified))]
fn plan_nested(
    command: u32, owner: u64, file_owner: u64, top: &[u8], params: &[u8],
) -> Result<Option<Nested>, i32> {
    let mut nested = Nested { input: 0, output: 0, len: 0 };
    let mut plan = |state| unsafe { standalone_nested_plan(
        state, owner, file_owner, top.as_ptr(), top.len(), params.as_ptr(), params.len(),
        &mut nested.input, &mut nested.output, &mut nested.len,
    ) };
    let mut step = plan(ptr::null_mut());
    if step == 2 && command == CONTROL {
        let lock = NodeLock::lock()?;
        step = plan(lock.state());
    }
    if step < 0 { return Err(step); }
    Ok((step == 1).then_some(nested))
}

// Keep nested planning and side-write storage out of the ioctl entry
// frame, which already owns the top-level inline user buffer.
#[inline(never)]
fn transport(
    file: *mut b::file,
    req: &Request,
    top: &Buffer<'_>,
    build_reply: &mut Option<(usize, u32, bool)>,
    desc_reply: &mut Option<rmapi_pins::DescriptorReply>,
) -> Result<i32, i32> {
    unsafe {
        if let Some(result) = direct(file, req, top) {
            return result;
        }
        let context = (*file).private_data.cast::<FileContext>();
        let mut admin = b::capable(b::CAP_SYS_ADMIN as i32);
        let file_owner = (*context).owner;
        let mut owner = file_owner;
        let control = (*context).gpu < 0;
        let access = Access::collect(req.command, top);
        let (mut address, mut length, mut result) = (0, 0, 0);
        let alloc_step = if req.command == ALLOC {
            nv_rs_rmapi_prepare_alloc(control, top.data, top.len, &mut address, &mut length)
        } else {
            0
        };
        if alloc_step < 0 {
            return Err(alloc_step);
        }
        // R620 channel allocations can grow beyond the stateless R580 size.
        // Like control requests, they must use the ABI negotiated on this file.
        let owner_resolved = req.command == CONTROL || (req.command == ALLOC && length == 368);
        // Never acquire mmap_lock under NodeLock.
        #[cfg(nv_rs_unified)]
        let hint = (req.command == CONTROL && top.len >= 12 && matches!(top.word(8), 0x101 | 0x13e))
            .then(rmapi_pins::mapped_version);
        let step = if owner_resolved {
            let lock = NodeLock::lock()?;
            #[cfg(nv_rs_unified)]
            if let Some(version) = hint.filter(|v| !v.bytes().is_empty()) {
                let node = lock.state().cast::<crate::rmapi_node::Node>().as_mut().ok_or(EINVAL)?;
                let pid = (*Task::current_raw()).tgid as u32;
                let rc = crate::rmapi_node::hint_caller_version(node, file_owner, pid, version.bytes());
                if rc < 0 {
                    return Err(rc);
                }
            }
            let registered = (*context).control;
            if !registered.is_null() {
                owner = (*(*registered).private_data.cast::<FileContext>()).owner;
            }
            nv_rs_rmapi_prepare(
                lock.state().cast(),
                owner,
                file_owner,
                admin,
                control,
                access.live_mask(&lock),
                req.command,
                top.data,
                top.len,
                &mut address,
                &mut length,
                &mut result,
            )
        } else {
            0
        };
        if step < 0 {
            return Err(step);
        }
        if step == 1 {
            return Ok(result);
        }

        let mut params = Buffer::empty();
        let mut nested = Buffer::empty();
        let mut nested_out = 0;
        let mut had_nonzero_tail = false;
        if length != 0 {
            match Buffer::read(address, length, true) {
                Ok(buffer) => params = buffer,
                Err(EFAULT) => {
                    return Ok(nv_rs_rmapi_copy_fault(
                        req.command,
                        top.data,
                        top.len,
                        false,
                    ))
                }
                Err(err) => return Err(err),
            }
            // Save the input before execute can clear the response tail.
            had_nonzero_tail = length == 16 && params.reply()[8..].iter().any(|&byte| byte != 0);
            if let Some(plan) = plan_nested(req.command, owner, file_owner, top.reply(), params.reply())?
                .filter(|plan| plan.len != 0)
            {
                nested_out = plan.output;
                match Buffer::read(plan.input, plan.len, true) {
                    Ok(buffer) => nested = buffer,
                    Err(EFAULT) => {
                        return Ok(nv_rs_rmapi_copy_fault(
                            req.command,
                            top.data,
                            top.len,
                            false,
                        ))
                    }
                    Err(err) => return Err(err),
                }
            }
        }

        let mut writes: [Write; 3] = mem::zeroed();
        let mut write_count = 0;
        let mut descriptor = if matches!(req.command, 0x27 | 0x4a) {
            pin_descriptor(req, top, control, desc_reply)
        } else {
            None
        };
        let mut build_major = 0;
        let mut reservation_failed = false;
        let scheduling = matches!(req.command, CONTROL | ALLOC);
        let has_nice_tsgs = {
            let lock = NodeLock::lock()?;
            if !owner_resolved && !matches!(req.command, ALLOC_OS_EVENT | FREE_OS_EVENT) {
                let registered = (*context).control;
                if !registered.is_null() {
                    owner = (*(*registered).private_data.cast::<FileContext>()).owner;
                }
            }
            if !admin && nv_rs_unpriv_profiling() && profiling_request(req.command, top) {
                admin = true;
            }
            if scheduling {
                nv_rs_gpu_nice_apply_params_locked(false);
            }
            result = nv_rs_rmapi_execute(
                lock.state().cast(),
                owner,
                file_owner,
                admin,
                control,
                access.live_mask(&lock),
                req.command,
                top.data,
                top.len,
                params.data,
                params.len,
                nested.data,
                nested.len,
                writes.as_mut_ptr(),
                &mut write_count,
                descriptor.as_mut().map_or(ptr::null_mut(), |pin| &mut pin.0),
                &mut build_major,
            );
            if build_major != 0 {
                let reservation = nv_rs_rmapi_reserve_build_version();
                if reservation == usize::MAX {
                    result = ENOMEM;
                    reservation_failed = true;
                } else {
                    *build_reply = Some((reservation, build_major, true));
                }
            }
            let tracked = scheduling && nv_rs_gpu_nice_has_tracked(lock.state().cast());
            #[cfg(all(nv_rs_unified, not(nv_rs_rmapi_edu)))]
            rmapi_events::finish_ioctl(lock);
            tracked
        };
        if let (Some(reply), Some(pin)) = (desc_reply.as_mut(), descriptor.as_ref()) {
            reply.created_id = pin.0.created_id;
        }
        if reservation_failed {
            return Err(ENOMEM);
        }
        #[cfg(not(any(nv_rs_unified, nv_rs_rmapi_edu)))]
        standalone_dispatch_pending_kcbs();
        nv_rs_gpu_nice_schedule_if_active(has_nice_tsgs);
        rmapi_trace::runtime(req.command, top.reply(), result);

        let mut reply_copied = true;
        let copy_fault = || {
            nv_rs_rmapi_copy_fault(req.command, top.data, top.len, true);
        };
        // Decide from the control status before a failed side write can replace it.
        #[cfg(nv_rs_unified)]
        let params_out = params.len != 0 && crate::rmapi_node::Node::params_copy_out_for_block(req.command, top.reply(), params.reply(), had_nonzero_tail);
        #[cfg(not(nv_rs_unified))]
        let params_out = params.len != 0 && standalone_params_copy_out(req.command, top.reply(), params.reply(), had_nonzero_tail);
        // The Rust core owns this bounded write array and the source storage.
        for write in writes.iter().take(write_count as usize) {
            let data = if write.use_inline {
                write.inline_data.as_ptr()
            } else {
                write.data
            };
            if b::copy_to_user(user(write.address), data.cast(), write.length) != 0 {
                copy_fault();
                reply_copied = false;
                break;
            }
        }
        #[cfg(nv_rs_unified)]
        let copy_nested = nested.len != 0 && !top.data.is_null() && crate::rmapi_node::Node::nested_copy_out(
            core::slice::from_raw_parts(top.data, top.len),
        );
        #[cfg(not(nv_rs_unified))]
        let copy_nested = nested.len != 0 && nv_rs_rmapi_nested_copy_out(top.data, top.len);
        if copy_nested && !nested.write(nested_out) {
            copy_fault();
            reply_copied = false;
        }
        if params_out && !params.write(address) {
            copy_fault();
            reply_copied = false;
        }
        if let Some(reply) = build_reply.as_mut() {
            reply.2 = reply_copied;
        }
        Ok(result)
    }
}

#[no_mangle]
unsafe extern "C" fn nv_rs_rmapi_ioctl(file: *mut b::file, command: u32, argument: usize) -> isize {
    #[cfg(any(nv_rs_unified, nv_rs_edu_gate))]
    let _entry = match crate::entry_gate::enter() {
        Ok(entry) => entry,
        Err(error) => return error as isize,
    };
    let result = (|| {
        let req = request(command, argument)?;
        let mut inline = MaybeUninit::uninit();
        let top = Buffer::read_top(req.pointer, req.size as usize, &mut inline)?;
        #[cfg(not(nv_rs_rmapi_edu))]
        if req.command == rmapi_dmabuf::RM_EXPORT {
            let mut pending = rmapi_dmabuf::Pending::new();
            let status = rmapi_dmabuf::export(file, &top, &mut pending)?;
            if !top.write(req.pointer) {
                return Err(EFAULT);
            }
            pending.publish();
            return Ok(status);
        }
        let mut build_reply = None;
        let mut desc_reply = None;
        let status = transport(file, &req, &top, &mut build_reply, &mut desc_reply)?;
        // Nested copy faults can replace the RM status. Trace the final
        // reply independently of the optional rate-limited runtime log.
        #[cfg(nv_rs_unified)]
        if status == 0 {
            if let Some((client, id, error)) = rmapi_trace::failure(req.command, top.reply()) {
                crate::trace_native::rm_op(client, req.command, id, error);
            }
        }
        // Stock copies the top-level block back following dispatch even when
        // the operation returns an error. Transport failures skip this copy.
        let top_copied = if let Some(reply) = desc_reply {
            let created_id = reply.created_id;
            let copied = reply.copy(top.reply());
            if !copied && created_id != 0 {
                rollback_descriptor(&top, created_id);
            }
            copied
        } else {
            top.write(req.pointer)
        };
        if let Some((reservation, major, copied)) = build_reply {
            let _lock = NodeLock::uninterruptible();
            unsafe {
                nv_rs_rmapi_finish_build_version(
                    reservation,
                    if copied && top_copied { major } else { 0 },
                )
            };
        }
        if !top_copied {
            return Err(EFAULT);
        }
        Ok(status)
    })();
    result.unwrap_or_else(|error| error) as isize
}

#[cfg(CONFIG_COMPAT)]
#[no_mangle]
unsafe extern "C" fn nv_rs_rmapi_compat_ioctl(
    file: *mut b::file,
    command: u32,
    arg: usize,
) -> isize {
    #[cfg(target_arch = "s390x")]
    let arg = arg & 0x7fff_ffff;
    unsafe { nv_rs_rmapi_ioctl(file, command, arg as u32 as usize) }
}

// Direct same-crate calls to native Rust modules.
#[cfg(nv_rs_unified)]
use crate::dmabuf_native::nv_rs_dmabuf_export_bar1_fd;

struct DataEvent {
    next: *mut DataEvent,
    payload: [u32; 4],
}

// Keep the poll fast path lock-free. The spinlock protects only queue links.
unsafe fn with_queue<T>(ctx: *mut FileContext, op: impl FnOnce() -> T) -> T {
    unsafe {
        let lock = &raw mut (*ctx).queue_lock;
        #[cfg(CONFIG_PREEMPT_RT)]
        b::spin_lock(lock);
        #[cfg(not(CONFIG_PREEMPT_RT))]
        let flags = b::_raw_spin_lock_irqsave(lock.cast());
        let result = op();
        #[cfg(CONFIG_PREEMPT_RT)]
        b::spin_unlock(lock);
        #[cfg(not(CONFIG_PREEMPT_RT))]
        b::_raw_spin_unlock_irqrestore(lock.cast(), flags);
        result
    }
}

pub(crate) unsafe fn nv_rs_rmapi_file_post_data(owner: u64, object: u32, index: u32, info: u32, extra: u16) -> bool {
    let ctx = ptr::with_exposed_provenance_mut::<FileContext>(owner as usize);
    if ctx.is_null() { return false; }
    unsafe {
        let event = b::__kmalloc_noprof(core::mem::size_of::<DataEvent>(), b::GFP_ATOMIC).cast::<DataEvent>();
        if event.is_null() { return false; }
        event.write(DataEvent { next: ptr::null_mut(), payload: [object, index, info, u32::from(extra)] });
        let queued = with_queue(ctx, || {
            if (*ctx).queued.load(Ordering::Relaxed) >= 4096 { return false; }
            if (*ctx).last.is_null() { (*ctx).first = event; } else { (*(*ctx).last).next = event; }
            (*ctx).last = event;
            (*ctx).queued.fetch_add(1, Ordering::Release);
            true
        });
        if queued { wake_rmapi_file(ctx); } else { b::kfree(event.cast()); }
        queued
    }
}

unsafe fn dequeue(ctx: *mut FileContext) -> Option<[u32; 4]> {
    unsafe {
        let event = with_queue(ctx, || {
            let head = (*ctx).first;
            if !head.is_null() {
                (*ctx).first = (*head).next;
                if (*ctx).first.is_null() { (*ctx).last = ptr::null_mut(); }
                (*ctx).queued.fetch_sub(1, Ordering::Release);
            }
            head
        });
        if event.is_null() { return None; }
        let payload = (*event).payload;
        b::kfree(event.cast());
        Some(payload)
    }
}

// Standalone FFI declarations for individually compiled oracle and guest modules.
#[cfg(not(nv_rs_unified))]
unsafe extern "C" {
    fn nv_rs_dmabuf_export_bar1_fd(device: *mut b::pci_dev, offset: u64, size: u64) -> i32;
}
