// SPDX-License-Identifier: MIT

//! PRIME and semaphore fence context and sync-file ioctls.

use core::{
    ffi::c_void,
    mem::{self, offset_of},
    ptr,
};
use kernel::{bindings as b, static_lock_class};

use crate::{
    atomic, drm_ext as d, fence,
    gem::{self, copy_user, init_object, DeviceAccess, Gem, GemRef, FENCE_CTX, PRIME_FENCE_CTX},
    nv_rs_drm_fence_workqueue, ops,
};

const ENOMEM: i32 = -(b::ENOMEM as i32);
const ENODEV: i32 = -(b::ENODEV as i32);
const ENOENT: i32 = -(b::ENOENT as i32);
const EINVAL: i32 = -(b::EINVAL as i32);
const EOPNOTSUPP: i32 = -(b::EOPNOTSUPP as i32);

#[repr(C)]
struct PrimeContext {
    handle: u32,
    index: u32,
    size: u64,
    params: u64,
    params_size: u64,
    event: u64,
    event_size: u64,
}

#[repr(C)]
struct PrimeAttach {
    handle: u32,
    context: u32,
    threshold: u32,
    pad: u32,
}

#[repr(C)]
struct SemaphoreContext {
    index: u64,
    params: u64,
    params_size: u64,
    handle: u32,
    pad: u32,
}

#[repr(C)]
struct CreateFence {
    context: u32,
    timeout: u32,
    value: u64,
    fd: i32,
    pad: u32,
}

#[repr(C)]
struct WaitFence {
    context: u32,
    fd: i32,
    before: u64,
    after: u64,
}

#[repr(C)]
struct SemaphoreAttach {
    handle: u32,
    context: u32,
    timeout: u32,
    shared: u32,
    value: u64,
}

fn result(result: Result<i32, i32>) -> i32 {
    result.unwrap_or_else(|error| error)
}

unsafe fn context(
    device: *mut atomic::Device,
    kind: u32,
    memory: *mut gem::Memory,
    semaphore: *mut c_void,
    index: u64,
) -> Result<GemRef, i32> {
    unsafe {
        let context = init_object(device, b::PAGE_SIZE, kind, memory, ptr::null_mut())?;
        (*context).semsurf = semaphore;
        (*context).fence_ctx_id = b::dma_fence_context_alloc(1);
        (*context).fence_sem_index = index;
        Ok(GemRef(context))
    }
}

pub(super) unsafe extern "C" fn nv_rs_ioctl_prime_fence_ctx_create(
    dev: *mut b::drm_device,
    data: *mut c_void,
    file: *mut b::drm_file,
) -> i32 {
    result((|| unsafe {
        let _access = DeviceAccess::enter(dev)?;
        let kms = atomic::kms_for_ioctls(dev)?;
        let p = &mut *data.cast::<PrimeContext>();
        let index = u64::from(p.index);
        let end = (index + 1) * 16;
        if p.params == 0 || end > p.size {
            return Err(EINVAL);
        }

        let memory = match p.params_size {
            8 => (ops().import_memory)(kms, u64::from_ne_bytes(copy_user::<8>(p.params)?), p.size),
            28 => {
                let import = ops().import_memory_fd.ok_or(EOPNOTSUPP)?;
                let raw = copy_user::<28>(p.params)?;
                let fd = u32::from_ne_bytes([raw[0], raw[1], raw[2], raw[3]]);
                import(kms, fd, p.size, raw[24])
            }
            _ => return Err(EINVAL),
        };
        if memory.is_null() {
            return Err(ENOMEM);
        }
        let initialized = (|| {
            if end > (*memory).size {
                return Err(EINVAL);
            }
            gem::map_memory(memory)?;
            context(
                atomic::device(dev),
                PRIME_FENCE_CTX,
                memory,
                ptr::null_mut(),
                index,
            )
        })();
        match initialized {
            Ok(ctx) => Ok(ctx.create_handle(file, &mut p.handle)),
            Err(ret) => {
                (ops().free_memory)(kms, memory);
                Err(ret)
            }
        }
    })())
}

pub(super) unsafe extern "C" fn nv_rs_ioctl_semsurf_fence_ctx_create(
    dev: *mut b::drm_device,
    data: *mut c_void,
    file: *mut b::drm_file,
) -> i32 {
    result((|| unsafe {
        let _access = DeviceAccess::enter(dev)?;
        let kms = atomic::kms_for_ioctls(dev)?;
        let p = &mut *data.cast::<SemaphoreContext>();
        let semaphore = if p.params != 0 && p.params_size == 16 {
            let raw = copy_user::<16>(p.params)?;
            let client = u32::from_ne_bytes([raw[0], raw[1], raw[2], raw[3]]);
            let object = u32::from_ne_bytes([raw[4], raw[5], raw[6], raw[7]]);
            let size = u64::from_ne_bytes([
                raw[8], raw[9], raw[10], raw[11], raw[12], raw[13], raw[14], raw[15],
            ]);
            let size = if size == 0 { b::PAGE_SIZE as u64 } else { size };
            (ops().semsurf_import)(kms, client, object, size)
        } else {
            (ops().semsurf_create)(kms, b::PAGE_SIZE as u64)
        };
        if semaphore.is_null() {
            return Err(ENOMEM);
        }
        match context(
            atomic::device(dev),
            FENCE_CTX,
            ptr::null_mut(),
            semaphore,
            p.index,
        ) {
            Ok(ctx) => Ok(ctx.create_handle(file, &mut p.handle)),
            Err(ret) => {
                (ops().semsurf_destroy)(kms, semaphore);
                Err(ret)
            }
        }
    })())
}

struct FenceRef(*mut b::dma_fence);

impl FenceRef {
    fn new(raw: *mut b::dma_fence) -> Result<Self, i32> {
        let status = raw.addr() as isize;
        if (-4095..0).contains(&status) {
            Err(status as i32)
        } else if raw.is_null() {
            Err(EINVAL)
        } else {
            Ok(Self(raw))
        }
    }
}

impl Drop for FenceRef {
    fn drop(&mut self) {
        unsafe { fence::put_base(self.0) };
    }
}

unsafe fn attach(buffer: &GemRef, fence: &FenceRef, shared: bool) -> i32 {
    unsafe {
        let reservation = (*buffer.0).base.resv;
        let lock = &raw mut (*reservation).lock;
        let ret = b::ww_mutex_lock(lock, ptr::null_mut());
        if ret != 0 {
            return ret;
        }
        let ret = b::dma_resv_reserve_fences(reservation, 1);
        if ret == 0 {
            let usage = if shared {
                b::dma_resv_usage_DMA_RESV_USAGE_READ
            } else {
                b::dma_resv_usage_DMA_RESV_USAGE_WRITE
            };
            b::dma_resv_add_fence(reservation, fence.0, usage);
        }
        b::ww_mutex_unlock(lock);
        ret
    }
}

pub(super) unsafe extern "C" fn nv_rs_ioctl_gem_prime_fence_attach(
    dev: *mut b::drm_device,
    data: *mut c_void,
    file: *mut b::drm_file,
) -> i32 {
    result((|| unsafe {
        let _access = DeviceAccess::enter(dev)?;
        let p = &*data.cast::<PrimeAttach>();
        let buffer = GemRef::lookup(file, p.handle)?;
        let context = GemRef::lookup(file, p.context)?;
        let fence = FenceRef::new(fence::create_prime_fence(context.0, p.threshold))?;
        Ok(attach(&buffer, &fence, false))
    })())
}

pub(super) unsafe extern "C" fn nv_rs_ioctl_semsurf_fence_attach(
    dev: *mut b::drm_device,
    data: *mut c_void,
    file: *mut b::drm_file,
) -> i32 {
    result((|| unsafe {
        let _access = DeviceAccess::enter(dev)?;
        let p = &*data.cast::<SemaphoreAttach>();
        let buffer = GemRef::lookup(file, p.handle)?;
        let context = GemRef::lookup(file, p.context)?;
        let fence = FenceRef::new(fence::create_semsurf_fence(context.0, p.value, p.timeout))?;
        Ok(attach(&buffer, &fence, p.shared != 0))
    })())
}

struct FileDescriptor(u32);

impl Drop for FileDescriptor {
    fn drop(&mut self) {
        unsafe { b::put_unused_fd(self.0) };
    }
}

pub(super) unsafe extern "C" fn nv_rs_ioctl_semsurf_fence_create(
    dev: *mut b::drm_device,
    data: *mut c_void,
    file: *mut b::drm_file,
) -> i32 {
    result((|| unsafe {
        let _access = DeviceAccess::enter(dev)?;
        let p = &mut *data.cast::<CreateFence>();
        let context = GemRef::lookup(file, p.context)?;
        let fence = FenceRef::new(fence::create_semsurf_fence(context.0, p.value, p.timeout))?;
        let fd = b::get_unused_fd_flags(b::O_CLOEXEC);
        if fd < 0 {
            return Err(fd);
        }
        let descriptor = FileDescriptor(fd as u32);
        let sync = d::sync_file_create(fence.0);
        if sync.is_null() {
            return Err(ENOMEM);
        }
        b::fd_install(descriptor.0, (*sync).file);
        mem::forget(descriptor);
        p.fd = fd;
        Ok(0)
    })())
}

#[repr(C)]
struct Completion {
    callback: b::dma_fence_cb,
    work: b::work_struct,
    context: *mut Gem,
    value: u64,
}

unsafe fn release(completion: *mut Completion) {
    unsafe {
        gem::put_object((*completion).context.cast());
        b::kfree(completion.cast());
        b::module_put(&raw mut b::__this_module);
    }
}

unsafe fn signal(completion: *mut Completion) {
    unsafe {
        let context = (*completion).context;
        (ops().semsurf_signal)(
            (*context).semsurf,
            (*context).fence_sem_index,
            (*completion).value,
        );
    }
}

unsafe extern "C" fn complete_work(work: *mut b::work_struct) {
    unsafe {
        let completion = work
            .byte_sub(offset_of!(Completion, work))
            .cast::<Completion>();
        signal(completion);
        release(completion);
    }
}

unsafe extern "C" fn complete(_: *mut b::dma_fence, callback: *mut b::dma_fence_cb) {
    unsafe {
        let completion = callback.cast::<Completion>();
        let queue = nv_rs_drm_fence_workqueue();
        let queue = if queue.is_null() { b::system_wq } else { queue };
        // Fence callbacks run under the input fence's spinlock. Complete
        // the semaphore from workqueue context, outside that lock.
        b::queue_work_on(
            b::wq_misc_consts_WORK_CPU_UNBOUND as i32,
            queue,
            &raw mut (*completion).work,
        );
    }
}

pub(super) unsafe extern "C" fn nv_rs_ioctl_semsurf_fence_wait(
    dev: *mut b::drm_device,
    data: *mut c_void,
    file: *mut b::drm_file,
) -> i32 {
    result((|| unsafe {
        let _access = DeviceAccess::enter(dev)?;
        let p = &*data.cast::<WaitFence>();
        let context = GemRef::lookup(file, p.context)?;
        if (*context.0).kind != FENCE_CTX || (*context.0).semsurf.is_null() {
            return Err(EINVAL);
        }
        let input = FenceRef::new(d::sync_file_get_fence(p.fd))?;
        if !b::try_module_get(&raw mut b::__this_module) {
            return Err(ENODEV);
        }
        let completion =
            b::__kmalloc_noprof(mem::size_of::<Completion>(), b::GFP_KERNEL | b::__GFP_ZERO)
                .cast::<Completion>();
        if completion.is_null() {
            b::module_put(&raw mut b::__this_module);
            return Err(ENOMEM);
        }
        (*completion).context = context.0;
        (*completion).value = p.after;
        b::refcount_inc(&raw mut (*context.0).base.refcount.refcount);
        b::init_work_with_key(
            &raw mut (*completion).work,
            Some(complete_work),
            false,
            c"nv_rs_drm_sync_complete".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
        let ret =
            b::dma_fence_add_callback(input.0, &raw mut (*completion).callback, Some(complete));
        match ret {
            0 => Ok(0),
            ENOENT => {
                signal(completion);
                release(completion);
                Ok(0)
            }
            _ => {
                release(completion);
                Err(ret)
            }
        }
    })())
}
