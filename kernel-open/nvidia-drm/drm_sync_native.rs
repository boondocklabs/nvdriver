// SPDX-License-Identifier: MIT

//! PRIME and semaphore fence context and sync-file ioctls.

use core::{
    ffi::c_void,
    mem::{self, offset_of},
    ptr,
    sync::atomic::{AtomicI32, Ordering},
};
use kernel::{bindings as b, static_lock_class};

use crate::{
    atomic, drm_ext as d, fence,
    gem::{self, copy_user, init_object, DeviceAccess, FenceContextLock, Gem, GemRef, FENCE_CTX, PRIME_FENCE_CTX},
    nv_rs_drm_fence_workqueue, ops, registry, trace::{self, Sem},
};

const EAGAIN: i32 = -(b::EAGAIN as i32);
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
        if kind == FENCE_CTX {
            SignalQueue::init(&raw mut (*context).signals);
        }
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
        atomic::kms_for_ioctls(dev)?;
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
    // SAFETY: DRM supplies a valid ioctl payload and lookups pin the objects.
    result((|| unsafe {
        let _access = DeviceAccess::enter(dev)?;
        atomic::kms_for_ioctls(dev)?;
        let p = &*data.cast::<SemaphoreAttach>();
        let buffer = GemRef::lookup(file, p.handle)?;
        let context = GemRef::lookup(file, p.context)?;
        let fence = FenceRef::new(fence::create_semsurf_fence(context.0, p.value, p.timeout))?;
        let status = attach(&buffer, &fence, p.shared != 0);
        trace::semsurf(
            Sem::Attach, (*fence.0).context, u64::from(p.handle), p.value, (*fence.0).seqno, status,
        );
        Ok(status)
    })())
}

struct FileDescriptor(u32);

impl Drop for FileDescriptor {
    fn drop(&mut self) {
        unsafe { b::put_unused_fd(self.0) };
    }
}

fn sync_file_fd(fence: &FenceRef) -> Result<i32, i32> {
    unsafe {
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
        Ok(fd)
    }
}

pub(super) unsafe extern "C" fn nv_rs_ioctl_semsurf_fence_create(
    dev: *mut b::drm_device,
    data: *mut c_void,
    file: *mut b::drm_file,
) -> i32 {
    result((|| unsafe {
        let _access = DeviceAccess::enter(dev)?;
        atomic::kms_for_ioctls(dev)?;
        let p = &mut *data.cast::<CreateFence>();
        let context = GemRef::lookup(file, p.context)?;
        let fence = FenceRef::new(fence::create_semsurf_fence(context.0, p.value, p.timeout))?;
        p.fd = sync_file_fd(&fence)?;
        Ok(0)
    })())
}

#[repr(C)]
pub(super) struct SignalQueue {
    lock: b::spinlock_t,
    drain_lock: b::mutex,
    pending: *mut Completion,
    head: *mut Completion,
    tail: *mut Completion,
    error: AtomicI32,
}

impl SignalQueue {
    unsafe fn init(queue: *mut Self) {
        unsafe {
            b::__spin_lock_init(&raw mut (*queue).lock, c"nv_rs_drm_signal_queue".as_ptr().cast(), static_lock_class!().as_ptr());
            b::__mutex_init(&raw mut (*queue).drain_lock, c"nv_rs_drm_signal_drain".as_ptr().cast(), static_lock_class!().as_ptr());
            (&raw mut (*queue).error).write(AtomicI32::new(0));
        }
    }

    pub(super) unsafe fn destroy(queue: *mut Self) {
        unsafe { b::mutex_destroy(&raw mut (*queue).drain_lock) };
    }

    pub(super) unsafe fn take_error(queue: *mut Self) -> i32 {
        unsafe { (*queue).error.swap(0, Ordering::AcqRel) }
    }
}

#[repr(C)]
struct Completion {
    callback: b::dma_fence_cb,
    work: b::work_struct,
    context: *mut Gem,
    value: u64,
    refs: b::refcount_t,
    next: *mut Completion,
    pending_next: *mut Completion,
    input: *mut b::dma_fence,
}

unsafe fn release(completion: *mut Completion) {
    unsafe {
        if b::refcount_dec_and_test(&raw mut (*completion).refs) {
            fence::put_base((*completion).input);
            gem::put_object((*completion).context.cast());
            b::kfree(completion.cast());
            b::module_put(&raw mut b::__this_module);
        }
    }
}

unsafe fn signal(completion: *mut Completion, queued: bool) -> i32 {
    // SAFETY: the caller owns the completion and its GEM until the signal finishes.
    unsafe {
        let context = (*completion).context;
        if (*context).fence_closing.load(Ordering::Acquire) {
            return 0;
        }
        let mut status = EAGAIN;
        for _ in 0..20 {
            status = (ops().semsurf_signal)(
                (*context).semsurf,
                (*context).fence_sem_index,
                (*completion).value,
            );
            if status != EAGAIN {
                break;
            }
            b::usleep_range_state(100, 300, b::TASK_UNINTERRUPTIBLE);
        }
        if queued {
            trace::semsurf(
                Sem::WaitFire, (*context).fence_ctx_id, (*context).fence_sem_index,
                (*completion).value, 0, status,
            );
        }
        status
    }
}

unsafe fn drain_locked(queue: *mut SignalQueue) {
    // SAFETY: the drain mutex serializes consumers and the FIFO owns each entry.
    unsafe {
        loop {
            let lock = (&raw mut (*queue).lock).cast();
            let flags = b::_raw_spin_lock_irqsave(lock);
            let next = (*queue).head;
            if !next.is_null() {
                (*queue).head = (*next).next;
                if (*queue).head.is_null() {
                    (*queue).tail = ptr::null_mut();
                }
            }
            b::_raw_spin_unlock_irqrestore(lock, flags);
            if next.is_null() {
                break;
            }
            let status = signal(next, true);
            if status < 0 {
                let _ = (*queue).error.compare_exchange(0, status, Ordering::AcqRel, Ordering::Relaxed);
            }
            release(next); // FIFO reference.
        }
    }
}

unsafe extern "C" fn complete_work(work: *mut b::work_struct) {
    unsafe {
        let completion = work.byte_sub(offset_of!(Completion, work)).cast::<Completion>();
        let queue = &raw mut (*(*completion).context).signals;
        b::mutex_lock(&raw mut (*queue).drain_lock);
        drain_locked(queue);
        b::mutex_unlock(&raw mut (*queue).drain_lock);
        release(completion); // Work reference.
    }
}

// The caller holds the signal queue spinlock.
unsafe fn remove_pending(queue: *mut SignalQueue, item: *mut Completion) {
    unsafe {
        let mut link = &raw mut (*queue).pending;
        while !(*link).is_null() {
            if *link == item {
                *link = (*item).pending_next;
                (*item).pending_next = ptr::null_mut();
                return;
            }
            link = &raw mut (**link).pending_next;
        }
    }
}

pub(super) unsafe fn cancel_waits(context: *mut Gem) {
    unsafe {
        let queue = &raw mut (*context).signals;
        let lock = (&raw mut (*queue).lock).cast();
        loop {
            let flags = b::_raw_spin_lock_irqsave(lock);
            let item = (*queue).pending;
            if !item.is_null() {
                // Keep the callback and its source fence alive across removal.
                b::refcount_inc(&raw mut (*item).refs);
                remove_pending(queue, item);
            }
            b::_raw_spin_unlock_irqrestore(lock, flags);
            if item.is_null() {
                break;
            }
            if b::dma_fence_remove_callback((*item).input, &raw mut (*item).callback) {
                release(item); // Callback reference.
            }
            release(item); // Temporary cancellation reference.
        }
    }
}

unsafe extern "C" fn complete(_: *mut b::dma_fence, callback: *mut b::dma_fence_cb) {
    unsafe {
        let completion = callback.cast::<Completion>();
        let queue = &raw mut (*(*completion).context).signals;
        let lock = (&raw mut (*queue).lock).cast();
        let flags = b::_raw_spin_lock_irqsave(lock);
        remove_pending(queue, completion);
        if (*(*completion).context).fence_closing.load(Ordering::Acquire) {
            // Transfer the callback reference to work so release never puts
            // the input fence while the dma_fence callback lock is held.
            b::queue_work_on(b::wq_misc_consts_WORK_CPU_UNBOUND as i32,
                nv_rs_drm_fence_workqueue(), &raw mut (*completion).work);
            b::_raw_spin_unlock_irqrestore(lock, flags);
            return;
        }
        b::refcount_inc(&raw mut (*completion).refs);
        if (*queue).tail.is_null() {
            (*queue).head = completion;
        } else {
            (*(*queue).tail).next = completion;
        }
        (*queue).tail = completion;
        b::queue_work_on(
            b::wq_misc_consts_WORK_CPU_UNBOUND as i32,
            nv_rs_drm_fence_workqueue(),
            &raw mut (*completion).work,
        );
        b::_raw_spin_unlock_irqrestore(lock, flags);
    }
}

pub(super) unsafe extern "C" fn nv_rs_ioctl_semsurf_fence_wait(
    dev: *mut b::drm_device,
    data: *mut c_void,
    file: *mut b::drm_file,
) -> i32 {
    // SAFETY: DRM pins the file and request. The completion takes its own GEM and fence references.
    result((|| unsafe {
        let _access = DeviceAccess::enter(dev)?;
        atomic::kms_for_ioctls(dev)?;
        let p = &*data.cast::<WaitFence>();
        // R620 returns success before looking up the fence or queuing work.
        if p.before >= p.after {
            return Ok(0);
        }
        let context = GemRef::lookup(file, p.context)?;
        if (*context.0).kind != FENCE_CTX || (*context.0).semsurf.is_null() {
            return Err(EINVAL);
        }
        let _lifecycle = FenceContextLock::active(context.0)?;
        let input = FenceRef::new(d::sync_file_get_fence(p.fd))?;
        if nv_rs_drm_fence_workqueue().is_null() || registry::nv_rs_drm_is_exiting() {
            return Err(ENODEV);
        }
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
        // The callback may release input and completion before add_callback returns.
        let awaited_context = (*input.0).context;
        let awaited = (*input.0).seqno;
        (*completion).input = input.0;
        mem::forget(input);
        (*completion).value = p.after;
        (*completion).refs.refs.counter = 1;
        b::refcount_inc(&raw mut (*context.0).base.refcount.refcount);
        b::init_work_with_key(
            &raw mut (*completion).work,
            Some(complete_work),
            false,
            c"nv_rs_drm_sync_complete".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
        let queue = &raw mut (*context.0).signals;
        let pending_lock = (&raw mut (*queue).lock).cast();
        let flags = b::_raw_spin_lock_irqsave(pending_lock);
        (*completion).pending_next = (*queue).pending;
        (*queue).pending = completion;
        b::_raw_spin_unlock_irqrestore(pending_lock, flags);
        let ret = b::dma_fence_add_callback(
            (*completion).input, &raw mut (*completion).callback, Some(complete),
        );
        trace::semsurf(
            Sem::WaitArm, (*context.0).fence_ctx_id, (*context.0).fence_sem_index,
            p.after, awaited, ret,
        );
        trace::semsurf(
            Sem::WaitOn, awaited_context, (*context.0).fence_sem_index,
            p.after, awaited, ret,
        );
        if ret != 0 {
            let flags = b::_raw_spin_lock_irqsave(pending_lock);
            remove_pending(queue, completion);
            b::_raw_spin_unlock_irqrestore(pending_lock, flags);
        }
        match ret {
            0 => Ok(0),
            ENOENT => {
                let queue = &raw mut (*context.0).signals;
                b::mutex_lock(&raw mut (*queue).drain_lock);
                drain_locked(queue);
                let status = signal(completion, false);
                let pending_error = SignalQueue::take_error(queue);
                b::mutex_unlock(&raw mut (*queue).drain_lock);
                release(completion);
                if status < 0 {
                    Err(status)
                } else if pending_error < 0 {
                    Err(pending_error)
                } else {
                    Ok(0)
                }
            }
            _ => {
                release(completion);
                Err(ret)
            }
        }
    })())
}

#[repr(C)]
struct ExportPoint {
    fence_context_handle: u32,
    syncobj_handle: u32,
    wait_value: u64,
    syncobj_point: u64,
}

#[repr(C)]
struct SyncFd {
    syncobj_handle: u32,
    fd: i32,
    syncobj_point: u64,
}

const _: () = {
    assert!(mem::size_of::<ExportPoint>() == 24);
    assert!(offset_of!(ExportPoint, wait_value) == 8);
    assert!(offset_of!(ExportPoint, syncobj_point) == 16);
    assert!(mem::size_of::<SyncFd>() == 16);
    assert!(offset_of!(SyncFd, fd) == 4);
    assert!(offset_of!(SyncFd, syncobj_point) == 8);
};

struct SyncObject(*mut d::drm_syncobj);

impl SyncObject {
    unsafe fn find(file: *mut b::drm_file, handle: u32) -> Option<Self> {
        let raw = unsafe { d::drm_syncobj_find(file, handle) };
        if raw.is_null() { None } else { Some(Self(raw)) }
    }
}

impl Drop for SyncObject {
    fn drop(&mut self) {
        // drm_syncobj_put is an inline kref_put in the kernel headers.
        unsafe {
            let refs = &raw mut (*self.0).refcount;
            if b::refcount_dec_and_test(&raw mut (*refs).refcount) {
                d::drm_syncobj_free(refs);
            }
        }
    }
}

struct PendingChain(*mut d::dma_fence_chain);

impl PendingChain {
    fn allocate() -> Result<Self, i32> {
        let size = mem::size_of::<d::dma_fence_chain>();
        let raw = unsafe { b::__kmalloc_noprof(size, b::GFP_KERNEL) };
        if raw.is_null() { Err(ENOMEM) } else { Ok(Self(raw.cast())) }
    }

    fn publish(self, object: &SyncObject, fence: &FenceRef, point: u64) {
        // DRM takes the chain and acquires its own fence reference, even at point zero.
        unsafe { d::drm_syncobj_add_point(object.0, self.0, fence.0, point) };
        mem::forget(self);
    }
}

impl Drop for PendingChain {
    fn drop(&mut self) {
        unsafe { b::kfree(self.0.cast()) };
    }
}

unsafe fn export_point(file: *mut b::drm_file, p: &ExportPoint, enabled: bool) -> Result<i32, i32> {
    unsafe {
        let context = GemRef::lookup(file, p.fence_context_handle).ok();
        let kind = context.as_ref().and_then(|ctx| {
            ((*ctx.0).kind == FENCE_CTX).then_some(crate::policy::GemObjectType::SemSurf)
        });
        let object = SyncObject::find(file, p.syncobj_handle);
        crate::policy::validate_semsurf_export_to_syncobj_point(enabled, kind, object.is_some())?;
        let context = context.ok_or(EINVAL)?;
        let object = object.ok_or(ENOENT)?;
        let chain = PendingChain::allocate()?;
        let fence = FenceRef::new(fence::create_semsurf_fence(
            context.0, p.wait_value, fence::MAX_TIMEOUT_MS,
        ))?;
        chain.publish(&object, &fence, p.syncobj_point);
        Ok(0)
    }
}

unsafe fn get_syncfd(file: *mut b::drm_file, p: &mut SyncFd, enabled: bool) -> Result<i32, i32> {
    unsafe {
        let object = SyncObject::find(file, p.syncobj_handle);
        crate::policy::validate_syncobj_get_syncfd(enabled, object.is_some())?;
        let mut raw = ptr::null_mut();
        let rc = d::drm_syncobj_find_fence(file, p.syncobj_handle, p.syncobj_point, 0, &mut raw);
        if rc != 0 {
            return Err(rc);
        }
        // A completed timeline point can have no remaining fence.
        if raw.is_null() {
            raw = b::dma_fence_get_stub();
        }
        let fence = FenceRef::new(raw)?;
        p.fd = sync_file_fd(&fence)?;
        Ok(0)
    }
}

pub(super) unsafe extern "C" fn nv_rs_ioctl_semsurf_export_to_syncobj_point(
    dev: *mut b::drm_device,
    data: *mut c_void,
    file: *mut b::drm_file,
) -> i32 {
    result((|| unsafe {
        let _access = DeviceAccess::enter(dev)?;
        atomic::kms_for_ioctls(dev)?;
        export_point(file, &*data.cast::<ExportPoint>(), true)
    })())
}

pub(super) unsafe extern "C" fn nv_rs_ioctl_syncobj_get_syncfd(
    dev: *mut b::drm_device,
    data: *mut c_void,
    file: *mut b::drm_file,
) -> i32 {
    result((|| unsafe {
        let _access = DeviceAccess::enter(dev)?;
        atomic::kms_for_ioctls(dev)?;
        get_syncfd(file, &mut *data.cast::<SyncFd>(), true)
    })())
}
