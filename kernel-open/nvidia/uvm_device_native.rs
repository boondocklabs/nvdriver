// SPDX-License-Identifier: MIT

//! Linux file operations for the native UVM character device.

use core::{
    ffi::c_void,
    mem::{size_of, MaybeUninit},
    ptr,
};
use kernel::{
    alloc::{flags::GFP_KERNEL_ACCOUNT, KBox},
    bindings,
    ffi::{c_int, c_long, c_uint, c_ulong},
    mm::{virt::{flags, VmaNew}, Mm, MmWithUser},
    sync::aref::ARef,
    module_param::KernelParam,
    static_lock_class,
    types::Opaque,
};

#[cfg(all(nv_rs_unified, CONFIG_HMM_MIRROR, CONFIG_MMU_NOTIFIER))]
#[path = "uvm_hmm.rs"]
mod hmm;

#[cfg(all(nv_rs_unified, CONFIG_HMM_MIRROR, CONFIG_MMU_NOTIFIER, CONFIG_DEVICE_PRIVATE, CONFIG_MIGRATION, nv_rs_migrate_device_range))]
pub(crate) use hmm::device::{end_gpu as hmm_end_gpu, Subscriptions};

/// # Safety
/// RM or exclusive teardown ownership must cover a confirmed DMA stop until this returns.
#[cfg(nv_rs_unified)]
pub(crate) unsafe fn hmm_dma_quiesced(gpu: u32) {
    let uvm = UvmGuard::lock();
    #[cfg(all(nv_rs_unified, CONFIG_HMM_MIRROR, CONFIG_MMU_NOTIFIER, CONFIG_DEVICE_PRIVATE, CONFIG_MIGRATION, nv_rs_migrate_device_range))]
    // SAFETY: DMA has stopped and UVM excludes tree removal.
    unsafe { crate::uvm_node::quiesce_hmm_trees(gpu) };
    // SAFETY: UVM still protects the lost page trees, even without HMM.
    unsafe { crate::uvm_node::lost_trees_stopped(gpu) };
    drop(uvm);
    #[cfg(all(nv_rs_unified, CONFIG_HMM_MIRROR, CONFIG_MMU_NOTIFIER, CONFIG_DEVICE_PRIVATE, CONFIG_MIGRATION, nv_rs_migrate_device_range))]
    // SAFETY: the caller still holds RM and DMA remains stopped.
    unsafe { hmm::device::quiesced(gpu) };
}

#[cfg(all(nv_rs_unified, CONFIG_PROC_FS))]
#[path = "uvm_procfs.rs"]
pub(crate) mod procfs;

#[path = "uvm_workers.rs"]
pub(crate) mod workers;

use crate::rmapi_ioctl_native::rmapi_globals::{
    nv_rs_rmapi_node_lock, nv_rs_rmapi_node_lock_interruptible,
    nv_rs_rmapi_node_trylock, nv_rs_rmapi_node_unlock,
};
use crate::uvm_node::ExternalMapDiagnostic;
use crate::nv_rs_core::uvm::{ioctl as routes, status};
use crate::nv_rs_abi::NvStatus;

const INITIALIZE: u32 = 0x30000001;
const MM_INITIALIZE: u32 = 0x4b;
const INLINE_IOCTL_WORDS: usize = 8;
const SHARED_RW: bindings::vm_flags_t = flags::SHARED | flags::READ | flags::WRITE;

const EXPORT_VRAM: u32 = 0x4e52_0001;

static mut UVM_ENABLE_VA_SPACE_MM: i32 = 1;
#[used(compiler)]
#[link_section = "__param"]
static UVM_ENABLE_VA_SPACE_MM_PARAM: KernelParam = KernelParam::new(bindings::kernel_param {
    name: c"uvm_enable_va_space_mm".as_ptr().cast(),
    mod_: &raw mut bindings::__this_module,
    ops: &raw const bindings::param_ops_int,
    perm: 0o444,
    level: -1,
    flags: 0,
    __bindgen_anon_1: bindings::kernel_param__bindgen_ty_1 {
        arg: (&raw mut UVM_ENABLE_VA_SPACE_MM).cast(),
    },
});
static mut UVM_DISABLE_HMM: bool = false;
#[used(compiler)]
#[link_section = "__param"]
static UVM_DISABLE_HMM_PARAM: KernelParam = KernelParam::new(bindings::kernel_param {
    name: c"uvm_disable_hmm".as_ptr().cast(),
    mod_: &raw mut bindings::__this_module,
    ops: &raw const bindings::param_ops_bool,
    perm: 0o444,
    level: -1,
    flags: 0,
    __bindgen_anon_1: bindings::kernel_param__bindgen_ty_1 {
        arg: (&raw mut UVM_DISABLE_HMM).cast(),
    },
});

// As upstream H4, placement is opt-in and independent of pageable access.
// Kernels without the folio dev_pagemap API keep H3's system-memory path.
static mut UVM_HMM_MIGRATION: bool = false;

fn hmm_migration_enabled() -> bool {
    // SAFETY: This parameter is read-only once the UVM device is published.
    cfg!(nv_rs_folio_pgmap) && unsafe { UVM_HMM_MIGRATION }
}

#[used(compiler)]
#[link_section = "__param"]
static UVM_HMM_MIGRATION_PARAM: KernelParam = KernelParam::new(bindings::kernel_param {
    name: c"uvm_hmm_migration".as_ptr().cast(),
    mod_: &raw mut bindings::__this_module,
    ops: &raw const bindings::param_ops_bool,
    perm: 0o444,
    level: -1,
    flags: 0,
    __bindgen_anon_1: bindings::kernel_param__bindgen_ty_1 {
        arg: (&raw mut UVM_HMM_MIGRATION).cast(),
    },
});

#[used(compiler)]
#[link_section = ".modinfo"]
static UVM_HMM_MIGRATION_TYPE: [u8; b"parmtype=uvm_hmm_migration:bool\0".len()] =
    *b"parmtype=uvm_hmm_migration:bool\0";
#[used(compiler)]
#[link_section = ".modinfo"]
static UVM_HMM_MIGRATION_DESC: [u8; b"parm=uvm_hmm_migration:Try device-private migration for eligible R620 pageable faults (default off)\0".len()] =
    *b"parm=uvm_hmm_migration:Try device-private migration for eligible R620 pageable faults (default off)\0";
static mut UVM_SYSFS_COMPAT: bool = true;
static mut SYSFS_NVIDIA_UVM_LINKED: bool = false;
#[used(compiler)]
#[link_section = "__param"]
static UVM_SYSFS_COMPAT_PARAM: KernelParam = KernelParam::new(bindings::kernel_param {
    name: c"uvm_sysfs_compat".as_ptr().cast(),
    mod_: &raw mut bindings::__this_module,
    ops: &raw const bindings::param_ops_bool,
    perm: 0o444,
    level: -1,
    flags: 0,
    __bindgen_anon_1: bindings::kernel_param__bindgen_ty_1 {
        arg: (&raw mut UVM_SYSFS_COMPAT).cast(),
    },
});
#[used(compiler)]
#[link_section = ".modinfo"]
static UVM_SYSFS_COMPAT_TYPE: [u8; b"parmtype=uvm_sysfs_compat:bool\0".len()] =
    *b"parmtype=uvm_sysfs_compat:bool\0";
#[used(compiler)]
#[link_section = ".modinfo"]
static UVM_SYSFS_COMPAT_DESC: [u8; b"parm=uvm_sysfs_compat:Expose /sys/module/nvidia_uvm and the nvidia-uvm device major when nvidia_rs owns major 195 (default 1)\0".len()] =
    *b"parm=uvm_sysfs_compat:Expose /sys/module/nvidia_uvm and the nvidia-uvm device major when nvidia_rs owns major 195 (default 1)\0";

unsafe extern "C" {
    fn nv_rs_rmapi_owns_standard_nodes() -> bool;
}

#[cfg(nv_rs_unified)]
type VramReply = crate::rmapi_ioctl_native::rmapi_dmabuf::Pending;
#[cfg(not(nv_rs_unified))]
#[repr(C)]
struct VramReply {
    buffer: *mut bindings::dma_buf,
    fd: i32,
}

#[repr(C)]
struct VramRequest {
    va: u64,
    size: u64,
    flags: u32,
    fd: i32,
    status: u32,
    rm_fd: i32,
}

unsafe extern "C" {
    fn nv_rs_uvm_file_external_object(
        file: *mut c_void,
        va: u64,
        size: u64,
        client: *mut u32,
        object: *mut u32,
        offset: *mut u64,
    ) -> i32;
    fn nv_rs_rmapi_export_vram_object(
        fd: i32,
        client: u32,
        object: u32,
        offset: u64,
        size: u64,
        allow_mmap: bool,
        status: *mut u32,
        reply: *mut VramReply,
    ) -> i32;
    fn nv_rs_vram_export_reply(reply: *mut VramReply, delivered: bool);

    fn nv_rs_uvm_file_release(state: *mut c_void);
    fn nv_rs_runtime_engines() -> bool;
}

static mut UVM_LOCK: Opaque<bindings::mutex> = Opaque::uninit();

pub(crate) struct UvmGuard;

impl UvmGuard {
    pub(crate) fn lock() -> Self {
        // SAFETY: Node initialization initializes the lock before any caller.
        unsafe { bindings::mutex_lock(Opaque::cast_into(&raw const UVM_LOCK)) };
        Self
    }

    pub(crate) fn try_lock() -> Option<Self> {
        // SAFETY: Workers start only after the UVM lock has been initialized.
        (unsafe { bindings::mutex_trylock(Opaque::cast_into(&raw const UVM_LOCK)) } != 0)
            .then(|| Self)
    }

    fn interruptible() -> Result<Self, i32> {
        // SAFETY: Node initialization initializes the lock before any caller.
        if unsafe { bindings::mutex_lock_interruptible(Opaque::cast_into(&raw const UVM_LOCK)) }
            != 0
        {
            return Err(-(bindings::ERESTARTSYS as i32));
        }
        Ok(Self)
    }
}

// Acquire RM first but let other clients run if a long mmap holds UVM.
// The final ordered acquisition bounds retries under sustained contention.
fn with_node(interruptible: bool) -> Result<(UvmGuard, RmapiGuard), i32> {
    let acquire_rm = || if interruptible { RmapiGuard::interruptible() } else { Ok(RmapiGuard::lock()) };
    let wait = || if interruptible { UvmGuard::interruptible() } else { Ok(UvmGuard::lock()) };
    for _ in 0..8 {
        let rm = acquire_rm()?;
        if let Some(uvm) = UvmGuard::try_lock() {
            return Ok((uvm, rm));
        }
        drop(rm);
        drop(wait()?);
    }
    let rm = acquire_rm()?;
    Ok((wait()?, rm))
}

/// Serialize ownership changes with both fault servicing and managed mmap.
/// The tuple drops UVM before RM, including on an early return.
#[cfg(nv_rs_unified)]
pub(crate) fn with_node_locked<T>(run: impl FnOnce() -> T) -> T {
    let _guards = with_node(false).expect("uninterruptible UVM lock");
    run()
}

impl Drop for UvmGuard {
    fn drop(&mut self) {
        // SAFETY: The guard can only be constructed after acquisition.
        unsafe { bindings::mutex_unlock(Opaque::cast_into(&raw const UVM_LOCK)) };
    }
}

struct RmapiGuard;

impl RmapiGuard {
    fn lock() -> Self {
        // The RMAPI node is initialized before registering UVM. When both
        // locks are needed, RMAPI is acquired first.
        nv_rs_rmapi_node_lock();
        Self
    }

    fn interruptible() -> Result<Self, i32> {
        match nv_rs_rmapi_node_lock_interruptible() {
            0 => Ok(Self),
            error => Err(error),
        }
    }

    fn try_lock() -> Option<Self> {
        (nv_rs_rmapi_node_trylock() != 0).then(|| Self)
    }
}

impl Drop for RmapiGuard {
    fn drop(&mut self) {
        unsafe { nv_rs_rmapi_node_unlock() };
    }
}

struct Buffer(*mut c_void);

impl Buffer {
    // Both callers initialize the entire allocation before using its contents.
    fn uninitialized(size: usize) -> Option<Self> {
        let data = unsafe {
            bindings::__kvmalloc_node_noprof(
                size,
                ptr::null_mut(),
                1,
                bindings::GFP_KERNEL_ACCOUNT,
                bindings::NUMA_NO_NODE,
            )
        };
        if data.is_null() {
            None
        } else {
            Some(Self(data))
        }
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        unsafe { nv_rs_uvm_kvfree(self.0) };
    }
}

struct FileRef(*mut bindings::file);

impl Drop for FileRef {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: The pointer is an owned reference obtained from fget.
            unsafe { bindings::fput(self.0) };
        }
    }
}

/// The VA owner recorded by page trees points at the start of this
/// allocation. The mm_count reference stays beside the file, so an HMM
/// worker can take mm_users under UVM without looking up a descriptor.
/// No instance of this type crosses the kernel boundary.
#[repr(C)]
struct FileState {
    file: MaybeUninit<crate::uvm_node::UvmFile>,
    mm: Option<ARef<Mm>>,
    /// UVM protects publication after interval tracking is ready on this mm.
    intervals_ready: bool,
}

impl FileState {
    /// # Safety
    /// The owner must be an active VA file allocated by open. UVM protects
    /// the association until mmget_not_zero acquires an independent reference.
    unsafe fn user(owner: *mut crate::uvm_node::UvmFile) -> Option<ARef<MmWithUser>> {
        // SAFETY: file is the first field. Borrow only the adjacent mm slot.
        unsafe { (*owner.cast::<Self>()).mm.as_deref().and_then(Mm::mmget_not_zero) }
    }

    fn detach_mm(&mut self) -> Option<ARef<Mm>> {
        self.intervals_ready = false;
        self.mm.take()
    }
}

// The UVM lock serializes changes to the association. A bound mm file
// keeps its VA file alive until shutdown, even if the original fd closes.
struct Handle {
    // Stable in the handle's KBox from open until the last VMA drops its file reference.
    mapping: Opaque<bindings::address_space>,
    prot: Opaque<bindings::rw_semaphore>,
    state: Buffer,
    // Immutable after open. Usercopy must use the same ABI as dispatch.
    r615: bool,
    bound: Option<(ARef<MmWithUser>, FileRef)>,
}

unsafe extern "C" fn open(_: *mut bindings::inode, file: *mut bindings::file) -> c_int {
    use crate::uvm_node::{latch_file_version, prepare_file};
    let (size, align) = (size_of::<FileState>(), core::mem::align_of::<FileState>());
    if align > bindings::ARCH_KMALLOC_MINALIGN || size > 4 * 1024 * 1024 {
        return -(bindings::EINVAL as i32);
    }
    let Some(state) = Buffer::uninitialized(size) else {
        return -(bindings::ENOMEM as i32);
    };
    let Ok(mut handle) = KBox::new(Handle {
        mapping: Opaque::uninit(),
        state,
        r615: false,
        bound: None,
        prot: Opaque::uninit(),
    }, GFP_KERNEL_ACCOUNT) else {
        return -(bindings::ENOMEM as i32);
    };
    // SAFETY: The private allocation has the size and alignment checked above.
    unsafe { bindings::__init_rwsem(handle.prot.get(), c"uvm_vma_prot".as_ptr().cast(), static_lock_class!().as_ptr()) };
    let storage = handle.state.0.cast::<FileState>();
    // SAFETY: initialize in place to avoid copying the large VA file onto
    // the kernel stack. Release takes the mm out before freeing the buffer.
    unsafe {
        ptr::addr_of_mut!((*storage).mm).write(None);
        ptr::addr_of_mut!((*storage).intervals_ready).write(false);
    }
    let slot = unsafe { &mut (*storage).file };
    let state = prepare_file(slot);
    let version = crate::rmapi_ioctl_native::rmapi_pins::mapped_version();
    {
        let _rmapi = RmapiGuard::lock();
        // SAFETY: The RM guard protects the version lookup until it is latched.
        unsafe { latch_file_version(state, version.bytes()) };
        handle.r615 = state.r615_uvm_free();
    }
    if unsafe { nv_rs_runtime_engines() } {
        let release = core::str::from_utf8(version.bytes()).unwrap_or_default();
        kernel::pr_info!("UVM open caller_libcuda={} open_module={}\n",
            if release.is_empty() { "-" } else { release }, u8::from(state.open_module()));
    }
    // SAFETY: VFS supplies the newly opened file with exclusive initialization.
    unsafe {
        mappings::init_file_mapping(file, handle.mapping.get());
        (*file).private_data = KBox::into_raw(handle).cast();
    }
    0
}

unsafe extern "C" fn release(inode: *mut bindings::inode, file: *mut bindings::file) -> c_int {
    #[cfg(nv_rs_unified)]
    let _entry = crate::entry_gate::enter_release();
    let handle = unsafe { (*file).private_data.cast::<Handle>() };
    if !handle.is_null() {
        // SAFETY: The VFS calls release once after the last file reference.
        let mut handle = unsafe { KBox::from_raw(handle) };
        let bound = handle.bound.take();
        let mm = {
            let _guards = with_node(false).expect("uninterruptible UVM lock");
            // SAFETY: A bound file holds a reference to the original UVM file.
            unsafe {
                let mm = if let Some((_, target)) = &bound {
                    let va = (*target.0).private_data.cast::<Handle>();
                    crate::uvm_node::file_mm_shutdown((*va).state.0.cast());
                    (*(*va).state.0.cast::<FileState>()).detach_mm()
                } else {
                    (*handle.state.0.cast::<FileState>()).detach_mm()
                };
                nv_rs_uvm_file_release(handle.state.0.cast());
                mm
            }
        };
        #[cfg(all(nv_rs_unified, CONFIG_HMM_MIRROR, CONFIG_MMU_NOTIFIER, CONFIG_DEVICE_PRIVATE, CONFIG_MIGRATION, nv_rs_migrate_device_range, nv_rs_folio_pgmap))]
        // The file identity is still unique. File release closed its trees
        // under RM and UVM. Linux may now isolate PFNs without either lock.
        {
            let owner = if let Some((_, target)) = &bound {
                // SAFETY: The bound FileRef pins the VA file and its handle.
                unsafe { (*(*target.0).private_data.cast::<Handle>()).state.0 }
            } else {
                handle.state.0
            };
            hmm::device::pagemap::release_file(owner as usize);
        }
        // mmput can close VMAs and re-enter UVM. Drop mm_count, mm_users,
        // then the VA file outside both locks.
        drop(mm);
        drop(bound);
        // SAFETY: No VMA remains. Detach both pointers before freeing the handle.
        unsafe {
            (*file).f_mapping = (*inode).i_mapping;
            (*file).private_data = ptr::null_mut();
        }
    }
    0
}

fn export_vram(handle: *mut Handle, arg: c_ulong) -> c_long {
    let user = ptr::without_provenance_mut::<c_void>(arg as usize);
    let mut request = MaybeUninit::<VramRequest>::uninit();
    if unsafe {
        bindings::copy_from_user(request.as_mut_ptr().cast(), user, size_of::<VramRequest>())
    } != 0
    {
        return -(bindings::EFAULT as c_long);
    }
    let mut request = unsafe { request.assume_init() };
    let mut reply = VramReply {
        buffer: ptr::null_mut(),
        fd: -1,
    };
    request.fd = -1;
    request.status = 0x1f;
    if request.flags & !1 == 0 {
        let (mut client, mut object, mut offset) = (0, 0, 0);
        let rc = {
            let _lock = match UvmGuard::interruptible() {
                Ok(lock) => lock,
                Err(error) => return error as c_long,
            };
            unsafe {
                nv_rs_uvm_file_external_object(
                    (*handle).state.0.cast(),
                    request.va,
                    request.size,
                    &mut client,
                    &mut object,
                    &mut offset,
                )
            }
        };
        if rc == 0 {
            let fd = unsafe {
                nv_rs_rmapi_export_vram_object(
                    request.rm_fd,
                    client,
                    object,
                    offset,
                    request.size,
                    request.flags & 1 != 0,
                    &mut request.status,
                    &mut reply,
                )
            };
            if fd == -(bindings::ERESTARTSYS as i32) {
                return fd as c_long;
            }
            if fd >= 0 {
                request.fd = fd;
            }
        } else {
            request.status = 0x1e;
        }
    }
    let copied = unsafe {
        bindings::copy_to_user(user, (&raw const request).cast(), size_of::<VramRequest>())
    } == 0;
    unsafe { nv_rs_vram_export_reply(&mut reply, copied) };
    if copied {
        0
    } else {
        -(bindings::EFAULT as c_long)
    }
}

// Start under UVM alone for host metadata and queries, as well as the
// two-phase range operations. Unknown commands and short blocks fail closed
// to RM -> UVM. In particular, 0x46 consults RM's current GPU fault state.
fn cmd_needs_rm_lock(command: u32, block: &[u8]) -> bool {
    match command {
        INITIALIZE | MM_INITIALIZE
        | 0x01..=0x07 | 0x09..=0x14 // legacy VA, streams, tools and MPS
        | 0x17 | 0x18 | 0x1f | 0x22 | 0x23 // range groups, free and mem map
        | 0x27..=0x2d | 0x2f // pageable access and policy
        | 0x36..=0x40 | 0x42 | 0x43 | 0x45 // atomics, tools, unmap and cleanup
        | 0x47..=0x4a | 0x4c | 0x4d | 0x4f | 0x51 | 0x7ff => false,
        // Only zero-length MIGRATE and DISCARD without UNMAP avoid GPU PTEs.
        routes::UVM_MIGRATE => block.len() < 16 || routes::get64(block, 8) != 0,
        routes::UVM_DISCARD => block.len() < 24 || routes::get64(block, 16) == 1,
        _ => true,
    }
}

// Dispatch reuses the same kernel copy. A return of 1 requests escalation
// before any mutation, including when this owner owes a deferred TLB flush.
fn with_ioctl_locks(
    command: u32,
    block: &mut [u8],
    mut dispatch: impl FnMut(&mut [u8], bool) -> i32,
) -> i32 {
    if !cmd_needs_rm_lock(command, block) {
        let _uvm = match UvmGuard::interruptible() {
            Ok(guard) => guard,
            Err(error) => return error,
        };
        let result = dispatch(block, false);
        if result != 1 {
            return result;
        }
        // Drop UVM before acquiring RM. No lock can span the restart.
    }

    let guards = match command {
        #[cfg(all(nv_rs_unified, CONFIG_PROC_FS))]
        routes::UVM_REGISTER_GPU => procfs::registration_guards(),
        _ => with_node(true),
    };
    let _guards = match guards {
        Ok(guards) => guards,
        Err(error) => return error,
    };
    dispatch(block, true)
}

unsafe extern "C" fn ioctl(file: *mut bindings::file, command: c_uint, arg: c_ulong) -> c_long {
    #[cfg(nv_rs_unified)]
    let _entry = match crate::entry_gate::enter() {
        Ok(entry) => entry,
        Err(error) => return error as c_long,
    };
    // SAFETY: The VFS holds a reference to file through this call.
    let handle = unsafe { (*file).private_data.cast::<Handle>() };
    if handle.is_null() {
        return -(bindings::EBADFD as c_long);
    }
    if command == EXPORT_VRAM {
        return export_vram(handle, arg);
    }
    if command == routes::UVM_DEINITIALIZE {
        return 0;
    }
    // SAFETY: The open file owns the handle and its ABI latch is immutable.
    let Some(route) = routes::route_for_file(unsafe { (*handle).r615 }, command) else {
        return -(bindings::ENOSYS as c_long);
    };
    let size = route.size;
    let mut inline = MaybeUninit::<[u64; INLINE_IOCTL_WORDS]>::uninit();
    let heap;
    let data = if size <= size_of::<[u64; INLINE_IOCTL_WORDS]>() {
        inline.as_mut_ptr().cast::<c_void>()
    } else {
        let Some(buffer) = Buffer::uninitialized(size) else {
            return -(bindings::ENOMEM as c_long);
        };
        heap = buffer;
        heap.0
    };
    let user = ptr::without_provenance_mut::<c_void>(arg as usize);
    // SAFETY: The fresh buffer covers size bytes. The kernel's usercopy
    // helper validates the untrusted user address and reports short copies.
    if size != 0 && unsafe { bindings::copy_from_user(data, user.cast_const(), size) } != 0 {
        return -(bindings::EFAULT as c_long);
    }

    let mut mm_same = false;
    let mut other_handle: *mut Handle = ptr::null_mut();
    let mut target = if command == MM_INITIALIZE && size >= size_of::<c_uint>() {
        // SAFETY: The copied ioctl block contains at least one fully initialized
        // fd-sized field. fget accepts the unsigned conversion of negative fds.
        let fd = unsafe { data.cast::<c_uint>().read_unaligned() };
        let target = FileRef(unsafe { bindings::fget(fd) });
        if !target.0.is_null() && unsafe { (*target.0).f_op == &raw const FOPS } {
            // SAFETY: Checking f_op identifies files opened by this driver.
            let other = unsafe { (*target.0).private_data.cast::<Handle>() };
            if other == handle {
                mm_same = true;
            } else if !other.is_null() {
                other_handle = other;
            }
        }
        target
    } else {
        FileRef(ptr::null_mut())
    };

    let mut deferred = None;
    let mut migration_mm = None;
    let mut register_mm = None;
    // Hold a successful mmget and the target file across escalation. Both
    // references are dropped outside the locks unless the binding takes them.
    let mut mm_user = None;
    // SAFETY: copy_from_user initialized the exclusive kernel buffer.
    let block = unsafe { core::slice::from_raw_parts_mut(data.cast::<u8>(), size) };
    let result = with_ioctl_locks(command, block, |block, rm_lock_held| {
        let mut diagnostic = ExternalMapDiagnostic {
            gpu_minor: -1,
            ..ExternalMapDiagnostic::default()
        };
        // SAFETY: UVM protects both file states. Recheck association flags on
        // each pass because another ioctl may have bound the file between them.
        let result = unsafe {
            use crate::uvm_node::{file_is_mm, file_mm_enabled};
            let state = (*handle).state.0.cast();
            let was_mm = file_is_mm(state);
            let had_mm = file_mm_enabled(state);
            let mm_other = if other_handle.is_null() {
                ptr::null_mut()
            } else {
                if mm_user.is_none() {
                    mm_user = FileState::user((*other_handle).state.0.cast());
                }
                (*other_handle).state.0
            };
            let rc = crate::uvm_node::file_ioctl(
                state,
                command,
                block,
                mm_same,
                mm_other.cast(),
                mm_user.is_some(),
                &mut diagnostic,
                &mut deferred,
                rm_lock_held,
            );
            if rc == 1 && !rm_lock_held {
                return rc;
            }
            if deferred.is_some() {
                migration_mm = FileState::user(state);
            }
            if command == MM_INITIALIZE && !was_mm && file_is_mm(state) {
                if let Some(mm) = mm_user.take() {
                    let file = core::mem::replace(&mut target, FileRef(ptr::null_mut()));
                    (*handle).bound = Some((mm, file));
                }
            }
            if command == INITIALIZE && !had_mm && file_mm_enabled(state) {
                (*state.cast::<FileState>()).mm = kernel::current!().mm().map(|mm| ARef::from(&**mm));
                if crate::uvm_node::needs_pageable_notifier(&*state) {
                    register_mm = FileState::user(state);
                    if register_mm.is_none() {
                        (*state).refuse_pageable();
                    }
                }
            }
            rc
        };
        unsafe { log_ioctl(route, result, block.as_ptr().cast(), &diagnostic) };
        result
    });
    drop(mm_user);
    drop(target);
    if let Some(mm) = register_mm {
        // The Linux wrapper takes mmap_write_lock. Never call it under RM or UVM.
        #[cfg(all(CONFIG_HMM_MIRROR, CONFIG_MMU_NOTIFIER))]
        // SAFETY: The mm_users reference stays live until after registration. A
        // null subscription initializes Linux interval tracking owned by the mm.
        let rc = unsafe { bindings::mmu_notifier_register(ptr::null_mut(), mm.as_raw()) };
        #[cfg(not(all(CONFIG_HMM_MIRROR, CONFIG_MMU_NOTIFIER)))]
        let rc = -(bindings::EOPNOTSUPP as i32);
        {
            let _guard = UvmGuard::lock();
            // SAFETY: The ioctl pins the initialized file. Its mm file may
            // have closed while registration ran outside the driver locks.
            let state = unsafe { &mut *(*handle).state.0.cast::<FileState>() };
            if state.mm.as_ref().is_some_and(|bound| bound.as_raw() == mm.as_raw()) {
                state.intervals_ready = rc == 0;
                if rc != 0 {
                    // SAFETY: open initialized file before publishing the handle.
                    unsafe { state.file.assume_init_mut() }.refuse_pageable();
                }
            }
        }
        if rc != 0 {
            kernel::pr_warn!("UVM notifier registration failed ({})\n", rc);
        }
        drop(mm);
    }
    if let Some(work) = deferred {
        if command != routes::UVM_MIGRATE {
            return -(bindings::EINVAL as c_long);
        }
        let status = match migration_mm.as_ref() {
            Some(mm) => populate_pageable(mm, &work, handle),
            None => status::INVALID_ADDRESS,
        };
        drop(migration_mm);
        let status = if status == status::OK {
            let _guard = UvmGuard::lock();
            // SAFETY: The ioctl pins this file. UVM protects the final service
            // check and the semaphore pool identity through release.
            unsafe { work.complete() }
        } else {
            status
        };
        routes::put32(block, route.status, status.0);
    }
    // User accesses must run outside both driver locks.
    let result = if result == 0 {
        unsafe { crate::uvm_node::nv_rs_uvm_file_tools_copy((*handle).state.0.cast(), command, data.cast(), size) }
    } else { result };
    // SAFETY: The ioctl buffer stays live until copy-out completes.
    unsafe { finish_ioctl(result, user, data, size) }
}

unsafe fn finish_ioctl(result: i32, user: *mut c_void, data: *mut c_void, size: usize) -> c_long {
    // SAFETY: The successful copy-in initialized all bytes. The kernel
    // usercopy helper handles invalid or partially accessible user addresses.
    if result == 0
        && size != 0
        && unsafe { bindings::copy_to_user(user, data.cast_const(), size) } != 0
    {
        return -(bindings::EFAULT as c_long);
    }
    result as c_long
}

/// Requires a VMA borrowed from the current mmap read guard.
fn eligible_vma(vma: &kernel::mm::virt::VmaRef) -> bool {
    // SAFETY: The mmap guard stabilizes both vm_file and the userfaultfd context.
    unsafe {
        let file = (*vma.as_ptr()).vm_file;
        #[cfg(CONFIG_USERFAULTFD)]
        if !(*vma.as_ptr()).vm_userfaultfd_ctx.ctx.is_null() {
            return false;
        }
        vma.flags() & bindings::VM_READ != 0 && (file.is_null() || (*file).f_op != &raw const FOPS)
    }
}

/// No driver locks are held while checking VMA coverage and eligibility.

#[inline(never)]
fn populate_pageable(
    mm: &ARef<MmWithUser>,
    work: &crate::uvm_node::DeferredMigration,
    handle: *mut Handle,
) -> NvStatus {
    let request = work.request;
    use kernel::page::PAGE_SIZE;
    let (base, length) = (request.base, request.length);
    let to_cpu = !hmm_migration_enabled() || request.gpu_va_space.is_none();
    let (Ok(start), Some(end)) = (
        usize::try_from(base),
        base.checked_add(length)
            .and_then(|v| usize::try_from(v).ok()),
    ) else {
        return status::INVALID_ADDRESS;
    };
    if start >= end || (start | end) & (PAGE_SIZE - 1) != 0 {
        return status::INVALID_ADDRESS;
    }
    let guard = mm.mmap_read_lock();
    // Check coverage before faulting the first page. A later hole must have no side effects.
    for validate in [false, true] {
        let mut addr = start;
        while addr < end {
            let Some(vma) = guard.vma_lookup(addr) else {
                return status::INVALID_ADDRESS;
            };
            let stop = end.min(vma.end());
            if validate {
                if !eligible_vma(vma) {
                    return status::INVALID_ADDRESS;
                }
                if to_cpu {
                    let result = populate_vma(vma, addr, stop);
                    if result != status::OK {
                        return result;
                    }
                }
            }
            addr = stop;
        }
    }
    drop(guard);
    #[cfg(all(nv_rs_unified, CONFIG_HMM_MIRROR, CONFIG_MMU_NOTIFIER, CONFIG_DEVICE_PRIVATE, CONFIG_MIGRATION, nv_rs_migrate_device_range, nv_rs_folio_pgmap))]
    if !to_cpu {
        if let Some(target) = work.target {
            for address in (start..end).step_by(PAGE_SIZE) {
                for attempt in 1..=100 {
                    if kernel::current!().signal_pending() { return status::BUSY_RETRY; }
                    if crate::entry_gate::closing() { return status::OK; }
                    {
                        let _uvm = UvmGuard::lock();
                        // SAFETY: VFS pins the issuing file, and UVM pins the mm association.
                        let state = unsafe { &*(*handle).state.0.cast::<FileState>() };
                        if state.mm.as_ref().is_none_or(|bound| bound.as_raw() != mm.as_raw()) {
                            return status::INVALID_ADDRESS;
                        }
                        if !state.intervals_ready { return status::NO_MEMORY; }
                        // SAFETY: UVM pins the destination until the next unlocked attempt.
                        match unsafe { target.check() } {
                            Ok(true) => {}
                            Ok(false) => return status::OK,
                            Err(error) => return error,
                        }
                    }
                    let result = hmm::device::FaultWork::migrate(mm, target, address as u64, attempt == 100);
                    if result == status::OK { break; }
                    if result != status::BUSY_RETRY || attempt == 100 { return result; }
                    // SAFETY: No locks or Linux page isolation held between attempts.
                    unsafe { bindings::msleep(1) };
                }
                crate::uvm_memory_native::reschedule();
            }
        }
    }
    status::OK
}

/// UVM's errno_to_nv_status for remote page faults and GUP failures.
fn migration_error(errno: u32) -> NvStatus {
    use kernel::bindings as b;
    match errno {
        b::EINVAL | b::E2BIG => status::INVALID_ARGUMENT,
        b::EACCES => status::INVALID_ACCESS_TYPE,
        b::EADDRINUSE | b::EADDRNOTAVAIL => status::UVM_ADDRESS_IN_USE,
        b::EFAULT => status::INVALID_ADDRESS,
        b::EOVERFLOW => status::OUT_OF_RANGE,
        b::EAGAIN | b::EBUSY | b::EINTR => status::BUSY_RETRY,
        b::ENXIO | b::ENODEV => NvStatus(0x4b), // MODULE_LOAD_FAILED
        b::ENOMEM => status::NO_MEMORY,
        b::EPERM => status::INSUFFICIENT_PERMISSIONS,
        b::ESRCH => NvStatus(0x5e), // PID_NOT_FOUND
        b::ETIMEDOUT => crate::nv_rs_core::rmapi::status::TIMEOUT,
        b::EEXIST => status::IN_USE,
        b::ENOSYS | b::EOPNOTSUPP => status::NOT_SUPPORTED,
        b::ENOENT => NvStatus(0x53), // NO_VALID_PATH
        b::EIO => NvStatus(0x60), // RC_ERROR
        b::ENODATA => status::OBJECT_NOT_FOUND,
        _ => crate::nv_rs_core::rmapi::status::GENERIC,
    }
}

#[inline(never)]
fn populate_vma(vma: &kernel::mm::virt::VmaRef, start: usize, end: usize) -> NvStatus {
    use kernel::{bindings as b, page::PAGE_SIZE};
    let special = vma.flags() & (b::VM_IO | b::VM_PFNMAP) != 0;
    let write = special || vma.flags() & b::VM_WRITE != 0;
    let flags = b::fault_flag_FAULT_FLAG_REMOTE
        | if write {
            b::fault_flag_FAULT_FLAG_WRITE
        } else {
            0
        };
    for _ in 0..2 {
        for addr in (start..end).step_by(PAGE_SIZE) {
            // SAFETY: The VMA covers the address under mmap_read_lock. No ALLOW_RETRY,
            // so the fault handler cannot drop our lock. This is a remote, non-trap fault.
            let result =
                unsafe { b::handle_mm_fault(vma.as_ptr(), addr as _, flags, ptr::null_mut()) };
            if result & b::vm_fault_reason_VM_FAULT_OOM != 0 {
                return status::NO_MEMORY;
            }
            if result
                & (b::vm_fault_reason_VM_FAULT_SIGBUS
                    | b::vm_fault_reason_VM_FAULT_SIGSEGV
                    | b::vm_fault_reason_VM_FAULT_HWPOISON
                    | b::vm_fault_reason_VM_FAULT_HWPOISON_LARGE
                    | b::vm_fault_reason_VM_FAULT_FALLBACK
                    | b::vm_fault_reason_VM_FAULT_RETRY)
                != 0
            {
                return status::INVALID_ADDRESS;
            }
            if (addr - start) / PAGE_SIZE % 256 == 255 {
                crate::uvm_memory_native::reschedule();
            }
        }
    }
    if special {
        return status::OK;
    }
    let mut pages = [ptr::null_mut(); 16];
    let mut addr = start;
    while addr < end {
        let count = pages.len().min((end - addr) / PAGE_SIZE);
        // SAFETY: The mmap guard covers the batch. Null locked keeps the lock with us.
        // GUP initializes one slot for each page reference it returns.
        let got = unsafe {
            b::get_user_pages_remote(
                vma.mm().as_raw(),
                addr as _,
                count as _,
                if write { b::FOLL_WRITE } else { 0 },
                pages.as_mut_ptr(),
                ptr::null_mut(),
            )
        };
        if got < 0 {
            return migration_error(got.unsigned_abs() as u32);
        }
        if got > 0 {
            // SAFETY: Release exactly the initialized prefix, including short batches.
            unsafe {
                b::release_pages(
                    b::release_pages_arg {
                        pages: pages.as_mut_ptr(),
                    },
                    got as i32,
                )
            };
        }
        if got as usize != count {
            return status::NO_MEMORY;
        }
        addr += count * PAGE_SIZE;
        if (addr - start) / PAGE_SIZE % 256 == 0 {
            crate::uvm_memory_native::reschedule();
        }
    }
    status::OK
}

unsafe fn log_ioctl(
    route: &routes::Route,
    result: i32,
    data: *const c_void,
    diagnostic: &ExternalMapDiagnostic,
) {
    if !unsafe { nv_rs_runtime_engines() } {
        return;
    }
    let (command, size, offset) = (route.command, route.size, route.status);
    let mut status = 0;
    if size >= 4 && offset <= size - 4 {
        status = unsafe { data.cast::<u8>().add(offset).cast::<u32>().read_unaligned() };
    }
    if result != 0 || status != 0 {
        let a0 = if size >= 8 {
            unsafe { data.cast::<u64>().read_unaligned() }
        } else {
            0
        };
        let a1 = if size >= 16 {
            unsafe { data.cast::<u64>().add(1).read_unaligned() }
        } else {
            0
        };
        if command == 0x21 && !diagnostic.stage.is_null() {
            unsafe {
                bindings::_printk(c"\x016nvidia_rs: rt UVM cmd=0x%x rc=%d rmStatus=0x%x stage=%s gpu_minor=%d mapped_bytes=%llu requested_bytes=%llu\n".as_ptr().cast(),
                    command, result, status, diagnostic.stage, diagnostic.gpu_minor, diagnostic.mapped_bytes, a1);
            }
            return;
        }
        unsafe {
            bindings::_printk(
                c"\x016nvidia_rs: rt UVM cmd=0x%x rc=%d rmStatus=0x%x a0=0x%llx a1=0x%llx\n"
                    .as_ptr()
                    .cast(),
                command,
                result,
                status,
                a0,
                a1,
            )
        };
    }
}

#[cfg(CONFIG_COMPAT)]
unsafe extern "C" fn compat_ioctl(
    file: *mut bindings::file,
    command: c_uint,
    arg: c_ulong,
) -> c_long {
    // Linux compat_ptr clears bit 31 on s390 and zero-extends elsewhere.
    let compat_arg = if cfg!(target_arch = "s390x") {
        arg & 0x7fff_ffff
    } else {
        arg & 0xffff_ffff
    };
    unsafe { ioctl(file, command, compat_arg) }
}

#[path = "uvm_vma.rs"]
mod mappings;

pub(crate) unsafe fn protection_lock(vma: *mut bindings::vm_area_struct) -> *mut bindings::rw_semaphore {
    unsafe {
        let file = (*vma).vm_file;
        if file.is_null() {return ptr::null_mut();}
        let handle = (*file).private_data.cast::<Handle>();
        if handle.is_null() {return ptr::null_mut();}
        (*handle).prot.get()
    }
}

unsafe extern "C" fn mmap(file: *mut bindings::file, vma: *mut bindings::vm_area_struct) -> c_int {
    let handle = unsafe { (*file).private_data.cast::<Handle>() };
    if handle.is_null() {
        return -(bindings::EBADFD as i32);
    }
    // SAFETY: VFS provides the new, exclusively initialized VMA here.
    let new = unsafe { VmaNew::from_raw(vma) };
    let shared_rw = new.flags() & SHARED_RW == SHARED_RW;
    new.set_mixedmap();
    new.set_dontexpand();
    new.set_dontcopy();
    let (start, end) = (new.start() as u64, new.end() as u64);
    let offset = unsafe { (*vma).vm_pgoff as u64 }.wrapping_shl(bindings::PAGE_SHIFT);
    let result = {
        let _guard = match UvmGuard::interruptible() {
            Ok(guard) => guard,
            Err(error) => return error,
        };
        unsafe {
            if let Err(error) = mappings::prepare(vma) { return error; }
            let desc = crate::nv_rs_core::uvm::va_space::Vma {
                start, end, offset, shared_rw,
                same_mm: (*(*handle).state.0.cast::<FileState>()).mm.as_ref().is_some_and(|mm| {
                    kernel::current!().mm().is_some_and(|task_mm| task_mm.as_raw() == mm.as_raw())
                }),
            };
            crate::uvm_node::map_vma((*handle).state.0.cast(), vma.cast(), desc)
        }
    };
    unsafe { mappings::finish(vma, result) };
    let result = result.err().unwrap_or(0);
    if result != 0 && unsafe { nv_rs_runtime_engines() } {
        unsafe {
            bindings::_printk(
                c"\x016nvidia_rs: rt UVM mmap [0x%llx, 0x%llx) off=0x%llx rc=%d\n"
                    .as_ptr()
                    .cast(),
                start,
                end,
                offset,
                result,
            )
        };
    }
    result
}

// C operation tables allow null function pointers in all unused slots.
// These tables are immutable after initialization and have stable addresses.
static mut FOPS: bindings::file_operations = bindings::file_operations {
    owner: &raw mut bindings::__this_module,
    open: Some(open),
    release: Some(release),
    mmap: Some(mmap),
    unlocked_ioctl: Some(ioctl),
    #[cfg(CONFIG_COMPAT)]
    compat_ioctl: Some(compat_ioctl),
    ..unsafe { MaybeUninit::zeroed().assume_init() }
};
static mut DEVICE: bindings::miscdevice = bindings::miscdevice {
    minor: bindings::MISC_DYNAMIC_MINOR as i32,
    name: c"nvidia-rs-uvm".as_ptr().cast(),
    fops: &raw const FOPS,
    mode: 0o666,
    ..unsafe { MaybeUninit::zeroed().assume_init() }
};

// Reserve stock's UVM and UVM-tools minors. Only minor 0 has file operations.
#[cfg(nv_rs_unified)]
const UVM_MINORS: u32 = 2;
#[cfg(nv_rs_unified)]
static mut UVM_CDEV: bindings::cdev = unsafe { MaybeUninit::zeroed().assume_init() };
#[cfg(nv_rs_unified)]
static mut UVM_DEVNO: Option<bindings::dev_t> = None;

/// # Safety
/// Module setup owns the character device state exclusively. RM keeps the
/// compatibility class alive until UVM teardown has unregistered this node.
#[cfg(nv_rs_unified)]
unsafe fn create_chardev() -> Result<bindings::dev_t, i32> {
    // SAFETY: these static operations and cdev outlive the published device.
    unsafe {
        let class = crate::rmapi_ioctl_native::devnode_class();
        if class.is_null() {
            return Err(-(bindings::ENOMEM as i32));
        }
        let mut number = 0;
        let status = bindings::alloc_chrdev_region(&mut number, 0, UVM_MINORS, c"nvidia-uvm".as_ptr().cast());
        if status != 0 {
            return Err(status);
        }
        let cdev = &raw mut UVM_CDEV;
        bindings::cdev_init(cdev, &raw const FOPS);
        (*cdev).owner = &raw mut bindings::__this_module;
        let status = bindings::cdev_add(cdev, number, 1);
        if status != 0 {
            bindings::unregister_chrdev_region(number, UVM_MINORS);
            return Err(status);
        }
        let device = bindings::device_create(
            class, ptr::null_mut(), number, ptr::null_mut(), c"nvidia-rs-uvm".as_ptr().cast(),
        );
        if device.addr() >= usize::MAX.wrapping_sub(4094) {
            bindings::cdev_del(cdev);
            bindings::unregister_chrdev_region(number, UVM_MINORS);
            return Err(device.addr() as i32);
        }
        Ok(number)
    }
}

fn module_config(enable: i32, disable: bool) -> u32 {
    // Each pageable fault installs one 4 KiB GPU PTE for a host page.
    let hmm = kernel::page::PAGE_SIZE == 4096
        && cfg!(all(CONFIG_HMM_MIRROR, CONFIG_DEVICE_PRIVATE, CONFIG_MIGRATION, nv_rs_migrate_device_range));
    u32::from(cfg!(CONFIG_MMU_NOTIFIER))
        | (u32::from(hmm) << 1)
        | (u32::from(enable != 0) << 2)
        | (u32::from(disable) << 3)
}

/// Initialize the UVM lock and publish the character device.
/// # Safety
/// Module initialization must call this once before workers or file operations.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_uvm_node_init() -> i32 {
    unsafe {
        bindings::__mutex_init(
            Opaque::cast_into(&raw const UVM_LOCK),
            c"nv_rs_uvm_lock".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
        nv_rs_uvm_dma_lock_init();
        // Read-only module parameters. HMM capabilities remain gated by the core.
        let bits = module_config(UVM_ENABLE_VA_SPACE_MM, UVM_DISABLE_HMM);
        crate::uvm_node::set_module_config(bits);
        workers::init();
        #[cfg(nv_rs_unified)]
        { DEVICE.mode = crate::gpu_owner_native::params::initial_mode(); }
        #[cfg(all(nv_rs_unified, CONFIG_PROC_FS))]
        procfs::init();
        let as_stock = ptr::read_volatile(&raw const UVM_SYSFS_COMPAT) && nv_rs_rmapi_owns_standard_nodes();
        #[cfg(nv_rs_unified)]
        let published = if as_stock {
            match create_chardev() {
                Ok(number) => {
                    UVM_DEVNO = Some(number);
                    true
                }
                Err(error) => {
                    kernel::pr_warn!("nvidia-uvm character device unavailable ({}), using misc device\n", error);
                    false
                }
            }
        } else {
            false
        };
        #[cfg(not(nv_rs_unified))]
        let published = false;
        let status = if published { 0 } else { bindings::misc_register(&raw mut DEVICE) };
        if status != 0 {
            #[cfg(all(nv_rs_unified, CONFIG_PROC_FS))]
            procfs::shutdown();
            #[cfg(not(nv_rs_edu_guest))]
            workers::stop_backing_reclaim();
            return status;
        }
        let module = &raw mut bindings::__this_module;
        let kobj = &raw mut (*module).mkobj.kobj;
        if as_stock && !(*kobj).parent.is_null() {
            SYSFS_NVIDIA_UVM_LINKED = bindings::sysfs_create_link_nowarn(
                (*kobj).parent,
                kobj,
                c"nvidia_uvm".as_ptr().cast(),
            ) == 0;
        }
        0
    }
}

/// Stop accepting opens before worker and DMA cleanup.
/// # Safety
/// Module teardown must call this once after successful registration.
unsafe fn unregister() {
    unsafe {
        if SYSFS_NVIDIA_UVM_LINKED {
            let kobj = &raw mut bindings::__this_module.mkobj.kobj;
            bindings::sysfs_remove_link((*kobj).parent, c"nvidia_uvm".as_ptr().cast());
            SYSFS_NVIDIA_UVM_LINKED = false;
        }
        #[cfg(nv_rs_unified)]
        if let Some(number) = UVM_DEVNO {
            UVM_DEVNO = None;
            bindings::device_destroy(crate::rmapi_ioctl_native::devnode_class(), number);
            bindings::cdev_del(&raw mut UVM_CDEV);
            bindings::unregister_chrdev_region(number, UVM_MINORS);
            return;
        }
        bindings::misc_deregister(&raw mut DEVICE);
    }
}

// Direct same-crate calls to native Rust modules.
#[cfg(nv_rs_unified)]
use crate::uvm_memory_native::nv_rs_uvm_kvfree;

// Direct same-crate calls to native Rust modules.
#[cfg(nv_rs_unified)]
use crate::uvm_dma_native::nv_rs_uvm_dma_lock_init;

/// Check UVM activity under the same lock that publishes GPU VA spaces.
pub(crate) fn gpu_in_use(gpu_id: u32) -> bool {
    let _guard = UvmGuard::lock();
    // SAFETY: UVM owns the page tree table for the duration of the check.
    unsafe { crate::uvm_node::has_live_va_space(gpu_id) }
}

pub(crate) unsafe fn nv_rs_uvm_vid_area_ending(gpu: u32) {
    #[cfg(all(nv_rs_unified, CONFIG_HMM_MIRROR, CONFIG_MMU_NOTIFIER, CONFIG_DEVICE_PRIVATE, CONFIG_MIGRATION, nv_rs_migrate_device_range))]
    {
        let _guard = UvmGuard::lock();
        // SAFETY: RM has stopped fault service. UVM pins all trees while
        // their intervals close before the first attempt to isolate a PFN.
        unsafe { crate::uvm_node::unmap_hmm_gpu(gpu) };
    }
    #[cfg(all(nv_rs_unified, CONFIG_HMM_MIRROR, CONFIG_MMU_NOTIFIER, CONFIG_DEVICE_PRIVATE, CONFIG_MIGRATION, nv_rs_migrate_device_range, nv_rs_folio_pgmap))]
    // SAFETY: The caller owns RM and the ending GPU. Its CE is reachable
    // through get_hmm until this call returns. Linux can reenter notifiers.
    unsafe { hmm::device::pagemap::release_gpu(gpu) };
    let _guard = UvmGuard::lock();
    // SAFETY: RM and UVM pin the trees through the last BAR1 access.
    unsafe { crate::uvm_node::nv_rs_uvm_vid_area_lost(gpu) };
}

pub(crate) fn nv_rs_uvm_pt_location_vid() -> bool { true }
pub(crate) unsafe fn nv_rs_uvm_tools_lock() {
    unsafe { bindings::mutex_lock(Opaque::cast_into(&raw const UVM_LOCK)) };
}
pub(crate) unsafe fn nv_rs_uvm_tools_unlock() {
    unsafe { bindings::mutex_unlock(Opaque::cast_into(&raw const UVM_LOCK)) };
}
pub(crate) unsafe fn nv_rs_uvm_copy_to_user(user: u64, src: *const c_void, len: usize) -> usize {
    unsafe { bindings::copy_to_user(user as *mut _, src, len) }
}
pub(crate) unsafe fn nv_rs_uvm_copy_from_user(dst: *mut c_void, user: u64, len: usize) -> usize {
    unsafe { bindings::copy_from_user(dst, user as *const _, len) }
}

// Standalone FFI declarations for individually compiled oracle and guest modules.
#[cfg(not(nv_rs_unified))]
unsafe extern "C" {
    fn nv_rs_uvm_kvfree(buffer: *mut c_void);
    fn nv_rs_uvm_dma_lock_init();
}
