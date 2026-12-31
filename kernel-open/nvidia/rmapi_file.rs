// SPDX-License-Identifier: MIT

//! RMAPI control and GPU character-device file lifetime.

use core::{ffi::c_void, mem, ptr, sync::atomic::Ordering};
use kernel::{bindings as b, static_lock_class};

use super::rmapi_pins::nv_rs_rmapi_alloc_put;
use super::{
    gpu_node, nv_rs_gpu_slot_is_live_gen, nv_rs_rmapi_ioctl, nv_rs_rmapi_poll,
    nv_rs_runtime_engines, FileContext, GpuNode, NodeLock, ENOMEM, MAX_GPUS,
};
#[cfg(CONFIG_COMPAT)]
use super::nv_rs_rmapi_compat_ioctl;

const ENODEV: i32 = -(b::ENODEV as i32);
const COMPAT_MAJOR: u32 = 195;

#[repr(C)]
pub(super) struct FileMapping {
    pub(super) owner: u64,
    pub(super) allocation: *mut c_void,
    pub(super) page_index: u64,
    pub(super) io_phys: u64,
    pub(super) io_bytes: u64,
    pub(super) protection: u32,
    pub(super) caching: u32,
    pub(super) is_io: bool,
}

#[allow(improper_ctypes)]
unsafe extern "C" {
    static mut nv_rs_rmapi_owner_wq: b::wait_queue_head;
    static mut nv_rs_rmapi_alloc_lock: b::mutex;
    fn nv_rs_rmapi_close(state: *mut c_void, owner: u64) -> i32;
    #[cfg(not(nv_rs_unified))]
    fn nv_rs_rmapi_gpu_external_client(state: *mut c_void, minor: u32, incr: u32) -> i32;
    fn nv_rs_rmapi_gpu_release(state: *mut c_void, minor: u32) -> i32;
    fn nv_rs_rmapi_gpu_open(state: *mut c_void, minor: u32) -> i32;
    fn nv_rs_rmapi_gpu_minor(state: *mut c_void, domain: u32, bus: u8, slot: u8) -> i32;
    fn nv_rs_gpu_owner_runtime_start(owner: *mut c_void) -> i32;
    fn nv_rs_rmapi_attach_register_count() -> u32;
    #[cfg(not(nv_rs_unified))]
    fn nv_rs_rmapi_attach_register(state: *mut c_void, minor: u32, index: u32, optional: *mut bool) -> u32;
    fn nv_rs_rmapi_gpu_needs_registers(state: *mut c_void, minor: u32) -> bool;
    fn nv_rs_rmapi_gpu_attach_registers(
        state: *mut c_void,
        minor: u32,
        values: *const u32,
        count: u32,
    ) -> i32;
    fn nv_rs_file_map_take(owner: u64, mapping: *mut FileMapping) -> bool;
    fn nv_rs_rmapi_trim_page_pools_on_client_close();
    fn nv_rs_rmapi_mmap(file: *mut b::file, vma: *mut b::vm_area_struct) -> i32;
}

unsafe fn context_new(file: *mut b::file, gpu: i32) -> Result<*mut FileContext, i32> {
    unsafe {
        let context = b::__kmalloc_noprof(mem::size_of::<FileContext>(), b::GFP_KERNEL | b::__GFP_ZERO)
            .cast::<FileContext>();
        if context.is_null() {
            return Err(ENOMEM);
        }
        (*context).owner = context.expose_provenance() as u64;
        (*context).gpu = gpu;
        (*context).file = file;
        b::INIT_LIST_HEAD(&raw mut (*context).userd_link);
        b::__spin_lock_init(&raw mut (*context).queue_lock, c"rmapi_event_queue".as_ptr().cast(), kernel::static_lock_class!().as_ptr());
        b::__init_waitqueue_head(
            &raw mut (*context).wait,
            c"nv_rs_rmapi_file_wait".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
        Ok(context)
    }
}

unsafe extern "C" fn open_control(inode: *mut b::inode, file: *mut b::file) -> i32 {
    #[cfg(all(nv_rs_unified, not(nv_rs_edu_guest)))]
    if !crate::rmapi_node::nv_rs_rmapi_driver_version_supported() {
        return -(b::EPROTO as i32);
    }
    let context = match unsafe { context_new(file, -1) } {
        Ok(context) => context,
        Err(error) => return error,
    };
    unsafe {
        (*file).private_data = context.cast();
        b::nonseekable_open(inode, file)
    }
}

unsafe fn read_attach_registers(state: *mut c_void, node: *mut GpuNode, minor: u32) {
    const REGISTERS: usize = 48;
    unsafe {
        let Some(read32) = (*node).read32 else { return };
        let count = nv_rs_rmapi_attach_register_count() as usize;
        if count > REGISTERS || !nv_rs_rmapi_gpu_needs_registers(state.cast(), minor) {
            return;
        }
        let mut values = [0; REGISTERS];
        for (index, value) in values.iter_mut().take(count).enumerate() {
            let mut optional = false;
            #[cfg(nv_rs_unified)]
            let reg = crate::rmapi_node::nv_rs_rmapi_attach_register(state.cast(), minor, index as u32, &mut optional);
            #[cfg(not(nv_rs_unified))]
            let reg = nv_rs_rmapi_attach_register(state, minor, index as u32, &mut optional);
            // This fuse or sensor does not exist on the attached family.
            if reg == u32::MAX {
                *value = u32::MAX;
                continue;
            }
            if read32((*node).cookie, u64::from(reg), value) != 0 {
                if !optional {
                    return;
                }
                *value = u32::MAX;
            }
        }
        nv_rs_rmapi_gpu_attach_registers(state.cast(), minor, values.as_ptr(), count as u32);
    }
}

/// The caller holds the RMAPI lock and has obtained a valid minor.
unsafe fn finish_attach(
    lock: &NodeLock,
    minor: u32,
    node: *mut GpuNode,
    generation: u32,
) -> Result<(), i32> {
    unsafe {
        if !(*node).live || (*node).generation != generation {
            return Err(ENODEV);
        }
        let status = nv_rs_rmapi_gpu_open(lock.state().cast(), minor);
        if status != 0 {
            return Err(status);
        }
        read_attach_registers(lock.state(), node, minor);
        Ok(())
    }
}

unsafe fn attach_gpu(minor: u32, lock: NodeLock, external: bool) -> Result<u32, i32> {
    unsafe {
        let node = gpu_node(minor as usize);
        if !(*node).live {
            return Err(ENODEV);
        }
        let generation = (*node).generation;
        let owner = (*node).owner;
        if owner.is_null() {
            finish_attach(&lock, minor, node, generation)?;
            if external {
                if let Err(error) = external_client_count(&lock, minor, true) {
                    nv_rs_rmapi_gpu_release(lock.state().cast(), minor);
                    return Err(error);
                }
            }
            return Ok(generation);
        }
        #[cfg(nv_rs_unified)]
        let binding = crate::pci_adapter_native::rtd3::binding((*node).pdev)?;
        // The removal path waits for this counter before joining the runtime.
        (*node).runtime_start_users.fetch_add(1, Ordering::Relaxed);
        drop(lock);
        #[cfg(nv_rs_unified)]
        let hold = binding.map(crate::pci_adapter_native::rtd3::Binding::wake).transpose();
        #[cfg(not(nv_rs_unified))]
        let hold: Result<Option<()>, i32> = Ok(None);
        let status = if let Err(error) = &hold {
            *error
        } else if nv_rs_runtime_engines() {
            nv_rs_gpu_owner_runtime_start(owner.cast())
        } else {
            0
        };
        if (*node).runtime_start_users.fetch_sub(1, Ordering::SeqCst) == 1 {
            b::__wake_up(&raw mut nv_rs_rmapi_owner_wq, b::TASK_NORMAL, 0, ptr::null_mut());
        }
        if status != 0 {
            return Err(status);
        }
        let lock = NodeLock::uninterruptible();
        if (*node).owner != owner { return Err(ENODEV); }
        finish_attach(&lock, minor, node, generation)?;
        if external {
            if let Err(error) = external_client_count(&lock, minor, true) {
                nv_rs_rmapi_gpu_release(lock.state().cast(), minor);
                return Err(error);
            }
        }
        // Transfer to the generation-checked close path under this lock.
        #[cfg(nv_rs_unified)]
        core::mem::forget(hold?);
        Ok(generation)
    }
}

unsafe extern "C" fn open_gpu(inode: *mut b::inode, file: *mut b::file) -> i32 {
    #[cfg(any(nv_rs_unified, nv_rs_edu_gate))]
    let _entry = {
        // SAFETY: the VFS retains the inode through open. Only the per-GPU
        // misc path runs under misc_mtx and must return without sleeping.
        let is_cdev = unsafe { (*inode).i_rdev } >> b::MINORBITS == COMPAT_MAJOR;
        let result = if is_cdev { crate::entry_gate::enter() } else { crate::entry_gate::try_enter() };
        match result {
            Ok(entry) => entry,
            Err(error) => return error,
        }
    };
    #[cfg(all(nv_rs_unified, not(nv_rs_edu_guest)))]
    if !crate::rmapi_node::nv_rs_rmapi_driver_version_supported() {
        return -(b::EPROTO as i32);
    }
    unsafe {
        let device = (*inode).i_rdev;
        let minor = if device >> b::MINORBITS == COMPAT_MAJOR {
            device & b::MINORMASK
        } else {
            // The misc core passes the embedded miscdevice to open.
            let node = (*file).private_data.cast::<GpuNode>();
            node.offset_from(gpu_node(0)) as u32
        };
        if minor as usize >= MAX_GPUS {
            return ENODEV;
        }
        let context = match context_new(file, minor as i32) {
            Ok(context) => context,
            Err(error) => return error,
        };
        match attach_gpu(minor, NodeLock::uninterruptible(), false) {
            Ok(generation) => (*context).generation = generation,
            Err(error) => {
                while super::dequeue(context).is_some() {}
                b::kfree(context.cast());
                return error;
            }
        }
        (*file).private_data = context.cast();
        b::nonseekable_open(inode, file)
    }
}

fn lookup_gpu(lock: &NodeLock, gpu_id: u32) -> Result<u32, i32> {
    let state = lock.state();
    if state.is_null() {
        return Err(ENODEV);
    }
    let minor = unsafe {
        nv_rs_rmapi_gpu_minor(state.cast(), gpu_id >> 16, (gpu_id >> 8) as u8, gpu_id as u8)
    } as u32;
    if (minor as usize) >= MAX_GPUS {
        return Err(ENODEV);
    }
    Ok(minor)
}

fn external_client_count(lock: &NodeLock, minor: u32, add: bool) -> Result<(), i32> {
    #[cfg(nv_rs_unified)]
    {
        // NodeLock protects this GPU table and the registration pins the minor.
        let node = unsafe { lock.state().cast::<crate::rmapi_node::Node>().as_mut() }.ok_or(ENODEV)?;
        node.gpus.set_external_kernel_client(minor, add)
    }
    #[cfg(not(nv_rs_unified))]
    {
        let rc = unsafe { nv_rs_rmapi_gpu_external_client(lock.state(), minor, u32::from(add)) };
        if rc == 0 { Ok(()) } else { Err(rc) }
    }
}

#[cfg(not(nv_rs_unified))]
#[export_name = "nv_rs_rmapi_kernel_open_gpu"]
pub(crate) extern "C" fn fixture_kernel_open_gpu(gpu: u32, external: bool) -> i32 {
    nv_rs_rmapi_kernel_open_gpu(gpu, external)
}

pub(crate) fn nv_rs_rmapi_kernel_open_gpu(gpu_id: u32, external_client: bool) -> i32 {
    let result = (|| {
        let lock = NodeLock::uninterruptible();
        let minor = lookup_gpu(&lock, gpu_id)?;
        let generation = unsafe { attach_gpu(minor, lock, external_client) }?;
        Ok(generation)
    })();
    result.map_or_else(|error| error, |_| 0)
}

#[cfg(not(nv_rs_unified))]
#[export_name = "nv_rs_rmapi_kernel_close_gpu"]
pub(crate) extern "C" fn fixture_kernel_close_gpu(gpu: u32, external: bool) {
    nv_rs_rmapi_kernel_close_gpu(gpu, external)
}

pub(crate) fn nv_rs_rmapi_kernel_close_gpu(gpu_id: u32, external_client: bool) {
    let lock = NodeLock::uninterruptible();
    if let Ok(minor) = lookup_gpu(&lock, gpu_id) {
        unsafe { nv_rs_rmapi_gpu_release(lock.state().cast(), minor) };
        #[cfg(nv_rs_unified)]
        crate::pci_adapter_native::rtd3::close(unsafe { (*gpu_node(minor as usize)).pdev });
        if external_client {
            let _ = external_client_count(&lock, minor, false);
        }
    }
}

unsafe fn take_mapping(owner: u64) -> Option<FileMapping> {
    unsafe {
        let mut mapping = mem::MaybeUninit::<FileMapping>::uninit();
        b::mutex_lock(&raw mut nv_rs_rmapi_alloc_lock);
        let present = nv_rs_file_map_take(owner, mapping.as_mut_ptr().cast());
        b::mutex_unlock(&raw mut nv_rs_rmapi_alloc_lock);
        present.then(|| mapping.assume_init())
    }
}

unsafe extern "C" fn release(_: *mut b::inode, file: *mut b::file) -> i32 {
    #[cfg(any(nv_rs_unified, nv_rs_edu_gate))]
    let _entry = crate::entry_gate::enter_release();
    unsafe { super::rmapi_platform_mmap::release_file(file) };
    #[cfg(all(nv_rs_unified, not(nv_rs_rmapi_edu)))]
    super::rmapi_bar1_dynamic::release(file);
    unsafe {
        let context = (*file).private_data.cast::<FileContext>();
        let mut lock = NodeLock::uninterruptible();
        let owner = (*context).owner;
        nv_rs_rmapi_close(lock.state().cast(), owner);
        super::rmapi_semsurf::close(&mut lock, context);
        let gpu = (*context).gpu as u32;
        if (gpu as usize) < MAX_GPUS && nv_rs_gpu_slot_is_live_gen(gpu, (*context).generation) {
            nv_rs_rmapi_gpu_release(lock.state().cast(), gpu);
            #[cfg(nv_rs_unified)]
            crate::pci_adapter_native::rtd3::close((*gpu_node(gpu as usize)).pdev);
        }
        {
            let _revoke = super::rmapi_userd::RevokeLock::lock();
            let guard = super::rmapi_userd::UserdLock::lock();
            #[cfg(nv_rs_unified)]
            super::rmapi_sleep_io::unlink(&guard, context);
            super::rmapi_userd::unlink(&guard, context);
        }
        // Detach the mapping while its owner is serialized. Its final put may
        // unpin pages or release an external buffer, so run it outside both locks.
        #[cfg(all(nv_rs_unified, not(nv_rs_edu_guest), not(CONFIG_PREEMPT_RT)))]
        super::rmapi_nonstall::purge(owner);
        let mapping = take_mapping(owner);
        #[cfg(all(nv_rs_unified, not(nv_rs_rmapi_edu)))]
        let joins = crate::ga10x::take_pending_kcb_joins();
        drop(lock);
        #[cfg(all(nv_rs_unified, not(nv_rs_rmapi_edu)))]
        crate::ga10x::finish_pending_kcb_joins(&joins);
        if let Some(mapping) = mapping {
            if !mapping.allocation.is_null() {
                if mapping.is_io {
                    b::kvfree(mapping.allocation);
                } else {
                    nv_rs_rmapi_alloc_put(mapping.allocation.cast());
                }
            }
        }
        for file in [(*context).control, (*context).userd_control] {
            if !file.is_null() {
                b::fput(file);
            }
        }
        while super::dequeue(context).is_some() {}
        b::kfree(context.cast());
        nv_rs_rmapi_trim_page_pools_on_client_close();
    }
    0
}

const fn operations(open: unsafe extern "C" fn(*mut b::inode, *mut b::file) -> i32)
    -> b::file_operations
{
    b::file_operations {
        owner: &raw mut b::__this_module,
        open: Some(open),
        release: Some(release),
        unlocked_ioctl: Some(nv_rs_rmapi_ioctl),
        #[cfg(CONFIG_COMPAT)]
        compat_ioctl: Some(nv_rs_rmapi_compat_ioctl),
        mmap: Some(nv_rs_rmapi_mmap),
        poll: Some(nv_rs_rmapi_poll),
        // Leave llseek null to return ESPIPE.
        ..unsafe { mem::MaybeUninit::zeroed().assume_init() }
    }
}

#[no_mangle]
pub(super) static mut nv_rs_rmapi_operations: b::file_operations = operations(open_control);

#[no_mangle]
pub(super) static mut nv_rs_rmapi_gpu_operations: b::file_operations = operations(open_gpu);

/// The retained file pins the private context. Only the control device
/// publishes an export owner, never a GPU descriptor or a foreign file.
fn control_context(reference: &kernel::fs::LocalFile) -> Option<*mut FileContext> {
    let file = reference.as_ptr();
    // SAFETY: the operations pointer identifies our private-data layout and
    // release cannot free that state while the caller holds the file.
    unsafe {
        if (*file).f_op != &raw const nv_rs_rmapi_operations {
            return None;
        }
        let context = (*file).private_data.cast::<FileContext>();
        if context.is_null() || (*context).owner != context.addr() as u64 || (*context).gpu >= 0 {
            return None;
        }
        Some(context)
    }
}

pub(crate) fn retained_owner(file: &kernel::fs::LocalFile) -> Option<u64> {
    let context = control_context(file)?;
    // SAFETY: owner is immutable for the life of this file.
    Some(unsafe { (*context).owner })
}

/// Pin the fd through map publication. The allocation selects which node is legal.
pub(super) fn mapping_reference(fd: i32) -> Option<(super::FileRef, *mut FileContext)> {
    if fd < 0 { return None; }
    // SAFETY: fget retains the context. Both operation tables belong to this module.
    unsafe {
        let file = super::FileRef(b::fget(fd as u32));
        if file.0.is_null() { return None; }
        let ops = (*file.0).f_op;
        if ops != &raw const nv_rs_rmapi_operations && ops != &raw const nv_rs_rmapi_gpu_operations {
            return None;
        }
        let context = (*file.0).private_data.cast::<FileContext>();
        if context.is_null() || (*context).owner != context.addr() as u64
            || ((*context).gpu >= 0) != (ops == &raw const nv_rs_rmapi_gpu_operations) {
            return None;
        }
        Some((file, context))
    }
}

pub(super) fn control_reference(descriptor: i32) -> Option<(super::FileRef, *mut FileContext)> {
    if descriptor < 0 {
        return None;
    }
    unsafe {
        let reference = super::FileRef(b::fget(descriptor as u32));
        let file = reference.0;
        if file.is_null() { return None; }
        // SAFETY: fget above pins a file from the current task's fd table.
        let context = control_context(kernel::fs::LocalFile::from_raw_file(file))?;
        Some((reference, context))
    }
}

#[no_mangle]
pub(crate) extern "C" fn nv_rs_rmapi_os_ctl_fd_owner(descriptor: i32) -> u64 {
    let Some((_reference, context)) = control_reference(descriptor) else {
        return 0;
    };
    unsafe { (*context).owner }
}

#[cfg(nv_rs_unified)]
const _: () = assert!(core::mem::size_of::<FileMapping>() == core::mem::size_of::<crate::nv_rs_core::rmapi::alloc_registry::FileMappingRecord>() && core::mem::align_of::<FileMapping>() == core::mem::align_of::<crate::nv_rs_core::rmapi::alloc_registry::FileMappingRecord>());
