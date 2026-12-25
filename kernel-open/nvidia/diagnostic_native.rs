// SPDX-License-Identifier: MIT

//! Module lifecycle and isolated nvdriver diagnostic control device.

use core::{
    ffi::c_void,
    mem::{offset_of, size_of, MaybeUninit},
    ptr,
};
use kernel::{
    bindings,
    ffi::{c_long, c_ulong},
    module_param::KernelParam,
    static_lock_class,
    types::Opaque,
};

mod file_cleanup;
mod ioctl_envelope;
use file_cleanup::{Attempt, Cleanup};
use ioctl_envelope::Request;

const EINVAL: i32 = -(bindings::EINVAL as i32);
const ENOMEM: i32 = -(bindings::ENOMEM as i32);
const EFAULT: i32 = -(bindings::EFAULT as i32);
const ERESTARTSYS: i32 = -(bindings::ERESTARTSYS as i32);
const NESTED_MAX: usize = 1024 * 1024;
type Status<T = ()> = Result<T, i32>;

unsafe extern "C" {
    fn nv_rs_gpu_module_init_commit();
    fn nv_rs_runtime_engines() -> bool;
    fn nv_rs_protocol_version() -> u32;
    fn nv_rs_gpu_capabilities() -> u64;
    fn nv_rs_event_selftest() -> i32;
    fn nv_rs_device_size() -> usize;
    fn nv_rs_file_size() -> usize;
    fn nv_rs_state_align() -> usize;
    fn nv_rs_device_init(state: *mut c_void) -> i32;
    fn nv_rs_file_open(device: *mut c_void, file: *mut c_void) -> i32;
    fn nv_rs_file_close(device: *mut c_void, file: *mut c_void) -> i32;
    fn nv_rs_nested_copy_error(command: u32, bytes: *mut u8, length: usize, output: bool) -> i32;
    fn nv_rs_rm_preflight(
        device: *mut c_void,
        file: *mut c_void,
        command: u32,
        bytes: *mut u8,
        length: usize,
    ) -> i32;
    fn nv_rs_nested_plan(
        command: u32,
        bytes: *const u8,
        length: usize,
        pointer: *mut u64,
        size: *mut usize,
    ) -> i32;
    fn nv_rs_rm_ioctl(
        device: *mut c_void,
        file: *mut c_void,
        command: u32,
        bytes: *mut u8,
        length: usize,
        nested: *mut u8,
        nested_length: usize,
    ) -> i32;
    fn nv_rs_ioctl(
        device: *mut c_void,
        file: *mut c_void,
        command: u32,
        bytes: *mut u8,
        length: usize,
    ) -> i32;





    fn nv_rs_software_manager_init() -> i32;
    fn nv_rs_software_manager_shutdown() -> i32;
    fn nv_rs_vram_export_init();
    fn nv_rs_vram_export_flush();
    fn nv_rs_rmapi_node_init() -> i32;
    fn nv_rs_rmapi_node_exit();

fn nv_rs_uvm_node_exit();
    fn nv_rs_hwmon_init();



}

static mut PROTOCOL_VERSION: u32 = 0;
static mut RUN_SELFTEST: bool = true;
static mut DEVICE_LOCK: Opaque<bindings::mutex> = Opaque::uninit();
static mut DEVICE_STATE: *mut c_void = ptr::null_mut();
static mut CLOSE_QUEUE: *mut bindings::workqueue_struct = ptr::null_mut();

macro_rules! info {
    ($name:ident, $value:literal) => {
        #[used(compiler)]
        #[link_section = ".modinfo"]
        static $name: [u8; concat!($value, "\0").len()] =
            unsafe { *concat!($value, "\0").as_bytes().as_ptr().cast() };
    };
}

macro_rules! param {
    ($id:ident, $name:literal, $ops:ident, $storage:ident) => {
        #[used(compiler)]
        #[link_section = "__param"]
        static $id: KernelParam = KernelParam::new(bindings::kernel_param {
            name: concat!($name, "\0").as_ptr().cast(),
            mod_: &raw mut bindings::__this_module,
            ops: &raw const bindings::$ops,
            perm: 0o444,
            level: -1,
            flags: 0,
            __bindgen_anon_1: bindings::kernel_param__bindgen_ty_1 {
                arg: (&raw mut $storage).cast(),
            },
        });
    };
}

info!(LICENSE, "license=Dual MIT/GPL");
info!(
    DESCRIPTION,
    "description=Clean-room Rust NVIDIA GPU driver (Maxwell-Blackwell)"
);
info!(AUTHOR, "author=nvidia-driver-rs reconstruction project");
info!(VERSION, "version=0.4.0");

// Materialize the registry in the module itself so installers can check the
// staged binary even when it came from a different checkout.
#[cfg(nv_rs_unified)]
mod profile_info {
    use crate::nv_rs_core::profile::PROFILES;

    const PREFIX: &[u8] = b"nv_rs_profiles=";
    const LEN: usize = {
        let mut len = PREFIX.len() + 1;
        let mut index = 0;
        while index < PROFILES.len() {
            len += PROFILES[index].version.len() + (index != 0) as usize;
            index += 1;
        }
        len
    };

    #[used(compiler)]
    #[link_section = ".modinfo"]
    static RELEASES: [u8; LEN] = {
        let mut bytes = [0; LEN];
        let mut at = 0;
        let mut index = 0;
        while index <= PROFILES.len() {
            let part = if index == 0 {
                PREFIX
            } else {
                if index > 1 {
                    bytes[at] = b' ';
                    at += 1;
                }
                PROFILES[index - 1].version.as_bytes()
            };
            let mut i = 0;
            while i < part.len() {
                bytes[at] = part[i];
                at += 1;
                i += 1;
            }
            index += 1;
        }
        bytes
    };
}
info!(PROTOCOL_TYPE, "parmtype=protocol_version:uint");
info!(
    PROTOCOL_DESC,
    "parm=protocol_version:Control protocol version; no GPU/CUDA support"
);
info!(SELFTEST_TYPE, "parmtype=run_selftest:bool");
param!(
    PROTOCOL_PARAM,
    "protocol_version",
    param_ops_uint,
    PROTOCOL_VERSION
);
param!(SELFTEST_PARAM, "run_selftest", param_ops_bool, RUN_SELFTEST);

#[used(compiler)]
static __IS_RUST_MODULE: () = ();

struct Buffer(*mut c_void);

impl Buffer {
    fn new(size: usize, zero: bool) -> Status<Self> {
        let flags = bindings::GFP_KERNEL | if zero { bindings::__GFP_ZERO } else { 0 };
        let buffer = unsafe { bindings::__kmalloc_noprof(size, flags) };
        if buffer.is_null() {
            return Err(ENOMEM);
        }
        Ok(Self(buffer))
    }

    fn bytes(&self) -> *mut u8 {
        self.0.cast()
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        unsafe { bindings::kfree(self.0) };
    }
}

struct Lock(*mut bindings::mutex);

impl Lock {
    unsafe fn acquire(lock: *mut bindings::mutex) -> Self {
        unsafe { bindings::mutex_lock(lock) };
        Self(lock)
    }

    unsafe fn interruptible(lock: *mut bindings::mutex) -> Status<Self> {
        if unsafe { bindings::mutex_lock_interruptible(lock) } != 0 {
            return Err(ERESTARTSYS);
        }
        Ok(Self(lock))
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        unsafe { bindings::mutex_unlock(self.0) };
    }
}

#[repr(C)]
struct FileContext {
    retry: bindings::delayed_work,
    lock: bindings::mutex,
    state: *mut c_void,
}

fn status(code: i32) -> Status {
    if code == 0 {
        Ok(())
    } else {
        Err(code)
    }
}

unsafe fn close_context(ctx: *mut FileContext) -> i32 {
    let _file = unsafe { Lock::acquire(&raw mut (*ctx).lock) };
    let _device = unsafe { Lock::acquire(Opaque::cast_into(&raw const DEVICE_LOCK)) };
    unsafe { nv_rs_file_close(DEVICE_STATE.cast(), (*ctx).state.cast()) }
}

unsafe fn destroy_context(ctx: *mut FileContext) {
    unsafe {
        bindings::mutex_destroy(&raw mut (*ctx).lock);
        bindings::kfree((*ctx).state);
        bindings::kfree(ctx.cast());
    }
}

unsafe fn requeue(ctx: *mut FileContext) {
    unsafe {
        if !bindings::queue_delayed_work_on(
            bindings::wq_misc_consts_WORK_CPU_UNBOUND as i32,
            CLOSE_QUEUE,
            &raw mut (*ctx).retry,
            bindings::__msecs_to_jiffies(100),
        ) {
            bindings::_printk(
                c"\x014nvidia_rs: diagnostic close already queued\n"
                    .as_ptr()
                    .cast(),
            );
        }
    }
}

struct PendingFile(*mut FileContext);

struct DiagnosticCleanup;

impl Cleanup for DiagnosticCleanup {
    type File = PendingFile;

    fn close(&self, file: &mut PendingFile) -> i32 {
        // Both entry points pass the unique, live cleanup owner.
        unsafe { close_context(file.0) }
    }

    fn destroy(&self, file: PendingFile) {
        unsafe { destroy_context(file.0) };
    }

    fn pin(&self) {
        // The VFS owns a pin until release returns.
        unsafe { bindings::__module_get(&raw mut bindings::__this_module) };
    }

    fn unpin(&self) {
        unsafe { bindings::module_put(&raw mut bindings::__this_module) };
    }

    fn requeue(&self, file: PendingFile, attempt: Attempt, error: i32) {
        unsafe {
            if attempt == Attempt::Retry {
                warn(
                    c"\x014nvidia_rs: retaining RM file for failed-close retry (%d)\n"
                        .as_ptr().cast(),
                    error,
                );
            }
            requeue(file.0);
        }
    }
}

unsafe extern "C" fn close_worker(work: *mut bindings::work_struct) {
    // The embedded work and timer stay alive with the deferred close owner.
    let ctx = unsafe {
        work.cast::<u8>()
            .sub(offset_of!(FileContext, retry) + offset_of!(bindings::delayed_work, work))
            .cast::<FileContext>()
    };
    file_cleanup::close(&DiagnosticCleanup, PendingFile(ctx), Attempt::Retry);
}

unsafe extern "C" fn open(inode: *mut bindings::inode, file: *mut bindings::file) -> i32 {
    let result: Status = (|| {
        let context = Buffer::new(size_of::<FileContext>(), true)?;
        let state = Buffer::new(unsafe { nv_rs_file_size() }, true)?;
        let ctx = context.0.cast::<FileContext>();
        let rc = {
            let _device = unsafe { Lock::acquire(Opaque::cast_into(&raw const DEVICE_LOCK)) };
            unsafe { nv_rs_file_open(DEVICE_STATE.cast(), state.0.cast()) }
        };
        status(rc)?;
        unsafe {
            (*ctx).state = state.0;
            bindings::__mutex_init(
                &raw mut (*ctx).lock,
                c"nv_rs_diagnostic_file_lock".as_ptr().cast(),
                static_lock_class!().as_ptr(),
            );
            bindings::init_work_with_key(
                &raw mut (*ctx).retry.work,
                Some(close_worker),
                false,
                c"nv_rs_diagnostic_close_work".as_ptr().cast(),
                static_lock_class!().as_ptr(),
            );
            bindings::timer_init_key(
                &raw mut (*ctx).retry.timer,
                Some(bindings::delayed_work_timer_fn),
                bindings::TIMER_IRQSAFE,
                c"nv_rs_diagnostic_close_timer".as_ptr().cast(),
                static_lock_class!().as_ptr(),
            );
            (*file).private_data = ctx.cast();
        }
        core::mem::forget(context);
        core::mem::forget(state);
        Ok(())
    })();
    match result {
        Ok(()) => unsafe { bindings::nonseekable_open(inode, file) },
        Err(code) => code,
    }
}

unsafe extern "C" fn release(_: *mut bindings::inode, file: *mut bindings::file) -> i32 {
    let ctx = unsafe { (*file).private_data.cast::<FileContext>() };
    unsafe { (*file).private_data = ptr::null_mut() };
    if ctx.is_null() {
        return 0;
    }
    file_cleanup::close(&DiagnosticCleanup, PendingFile(ctx), Attempt::Release)
}

fn request(command: u32, argument: c_ulong) -> Status<Request> {
    Request::decode(command, argument as u64, |pointer, header| unsafe {
        bindings::copy_from_user(header.as_mut_ptr().cast(), user_ptr(pointer), header.len()) == 0
    })
}

fn user_ptr(address: u64) -> *mut c_void {
    ptr::with_exposed_provenance_mut(address as usize)
}

struct Call {
    ctx: *mut FileContext,
    request: Request,
    data: Buffer,
}

impl Call {
    fn execute(
        &self,
        action: impl FnOnce(*mut c_void, *mut c_void, u32, *mut u8, usize) -> i32,
    ) -> Status<i32> {
        // All user copies occur outside these locks. Both preflight and
        // dispatch use file-before-device ordering.
        let _file = unsafe { Lock::interruptible(&raw mut (*self.ctx).lock)? };
        let _device = unsafe { Lock::interruptible(Opaque::cast_into(&raw const DEVICE_LOCK))? };
        Ok(unsafe {
            action(
                DEVICE_STATE,
                (*self.ctx).state,
                self.request.command,
                self.data.bytes(),
                self.request.size as usize,
            )
        })
    }

    fn copy_error(&self, output: bool) -> i32 {
        unsafe {
            nv_rs_nested_copy_error(
                self.request.command,
                self.data.bytes(),
                self.request.size as usize,
                output,
            )
        }
    }

    fn rm_ioctl(&self) -> Status<i32> {
        // Preflight preserves invalid-client and metadata errors before any
        // nested copy. The dispatch rechecks the state after dropping locks.
        let preflight = self.execute(|dev, file, cmd, data, size| unsafe {
            nv_rs_rm_preflight(dev.cast(), file.cast(), cmd, data, size)
        })?;
        if preflight < 0 {
            return Err(preflight);
        }
        if preflight == 1 {
            return Ok(0);
        }

        let mut nested_ptr = 0;
        let mut nested_size = 0;
        let result = unsafe {
            nv_rs_nested_plan(
                self.request.command,
                self.data.bytes(),
                self.request.size as usize,
                &mut nested_ptr,
                &mut nested_size,
            )
        };
        if result == -(bindings::EOVERFLOW as i32) {
            return Ok(self.copy_error(false));
        }
        status(result)?;
        if nested_size > NESTED_MAX {
            return Err(ENOMEM);
        }

        let nested = if nested_size == 0 {
            None
        } else {
            let payload = Buffer::new(nested_size, false)?;
            if unsafe { bindings::copy_from_user(payload.0, user_ptr(nested_ptr), nested_size) }
                != 0
            {
                return Ok(self.copy_error(false));
            }
            Some(payload)
        };
        let data = nested.as_ref().map_or(ptr::null_mut(), Buffer::bytes);
        let rc = self.execute(|dev, file, cmd, outer, size| unsafe {
            nv_rs_rm_ioctl(dev.cast(), file.cast(), cmd, outer, size, data, nested_size)
        })?;
        if nested_size != 0
            && unsafe { bindings::copy_to_user(user_ptr(nested_ptr), data.cast(), nested_size) }
                != 0
        {
            return Ok(self.copy_error(true));
        }
        Ok(rc)
    }
}

unsafe extern "C" fn ioctl(file: *mut bindings::file, command: u32, argument: c_ulong) -> c_long {
    let result: Status<i32> = (|| {
        let ctx = unsafe { (*file).private_data.cast::<FileContext>() };
        if ctx.is_null() {
            return Err(-(bindings::EBADFD as i32));
        }
        let request = request(command, argument)?;
        let size = request.size as usize;
        let user = user_ptr(request.pointer);
        let data = Buffer::new(size.max(1), false)?;
        if unsafe { bindings::copy_from_user(data.0, user, size) } != 0 {
            return Err(EFAULT);
        }

        let call = Call { ctx, request, data };
        let result = if matches!(call.request.command, 0x29..=0x2b) {
            call.rm_ioctl()?
        } else {
            call.execute(|dev, file, cmd, bytes, length| unsafe {
                nv_rs_ioctl(dev.cast(), file.cast(), cmd, bytes, length)
            })?
        };
        // Version mismatches return a reply even when the ioctl returns EINVAL.
        // A failed outer copy overrides any earlier protocol result.
        if unsafe { bindings::copy_to_user(user, call.data.0, size) } != 0 {
            return Err(EFAULT);
        }
        Ok(result)
    })();
    result.unwrap_or_else(|error| error) as c_long
}

#[cfg(CONFIG_COMPAT)]
unsafe extern "C" fn compat_ioctl(file: *mut bindings::file, command: u32, arg: c_ulong) -> c_long {
    let compat_arg = if cfg!(target_arch = "s390x") {
        arg & 0x7fff_ffff
    } else {
        arg & 0xffff_ffff
    };
    // Only the syscall argument is a compat pointer. Nested wire pointers are 64-bit.
    unsafe { ioctl(file, command, compat_arg) }
}

static mut FOPS: bindings::file_operations = bindings::file_operations {
    owner: &raw mut bindings::__this_module,
    open: Some(open),
    release: Some(release),
    unlocked_ioctl: Some(ioctl),
    #[cfg(CONFIG_COMPAT)]
    compat_ioctl: Some(compat_ioctl),
    ..unsafe { MaybeUninit::zeroed().assume_init() }
};

static mut CONTROL: bindings::miscdevice = bindings::miscdevice {
    minor: bindings::MISC_DYNAMIC_MINOR as i32,
    name: c"nvidia-rsctl".as_ptr().cast(),
    fops: &raw const FOPS,
    mode: 0o600,
    ..unsafe { MaybeUninit::zeroed().assume_init() }
};

unsafe fn warn(format: *const kernel::ffi::c_char, error: i32) {
    unsafe {
        if bindings::__printk_ratelimit(c"nvidia_rs_diagnostic".as_ptr().cast()) != 0 {
            bindings::_printk(format, error);
        }
    }
}

unsafe fn drain_software_manager() {
    loop {
        let error = unsafe { nv_rs_software_manager_shutdown() };
        if error == 0 {
            return;
        }
        unsafe {
            warn(
                c"\x014nvidia_rs: retaining software manager until cleanup succeeds (%d)\n"
                    .as_ptr()
                    .cast(),
                error,
            );
            bindings::msleep(20);
        }
    }
}

unsafe fn destroy_close_queue() {
    unsafe {
        bindings::destroy_workqueue(CLOSE_QUEUE);
        CLOSE_QUEUE = ptr::null_mut();
    }
}

#[derive(PartialEq, PartialOrd)]
enum Startup {
    Queue,
    Events,
    Software,
    Rmapi,
    Uvm,
    Pci,
}

impl Startup {
    unsafe fn unwind(self) {
        // On init failure only tear down subsystems that reached publication.
        unsafe {
            if self >= Self::Pci {
                nv_rs_pci_driver_unregister();
            }
            if self >= Self::Uvm {
                nv_rs_uvm_node_exit();
            }
            if self >= Self::Rmapi {
                nv_rs_rmapi_node_exit();
            }
            if self >= Self::Software {
                drain_software_manager();
            }
            if self >= Self::Events {
                nv_rs_event_workqueue_destroy();
            }
            destroy_close_queue();
        }
    }
}

unsafe fn start() -> Status {
    unsafe extern "C" {
}
    unsafe { nv_rs_gpu_owner_init_globals() };
    let version = unsafe { nv_rs_protocol_version() };
    unsafe { PROTOCOL_VERSION = version };
    let state_size = unsafe { nv_rs_device_size() };
    if unsafe { nv_rs_gpu_capabilities() } != 0
        || unsafe { nv_rs_state_align() } > bindings::ARCH_KMALLOC_MINALIGN
        || state_size > NESTED_MAX
        || unsafe { nv_rs_file_size() } > 65536
    {
        return Err(EINVAL);
    }
    if unsafe { RUN_SELFTEST } {
        status(unsafe { nv_rs_event_selftest() })?;
    }

    let state = Buffer::new(state_size, true)?;
    status(unsafe { nv_rs_device_init(state.0.cast()) })?;
    let queue = unsafe {
        bindings::alloc_workqueue_noprof(
            c"nvidia_rs_file_cleanup".as_ptr().cast(),
            bindings::wq_flags_WQ_UNBOUND
                | bindings::wq_flags___WQ_ORDERED
                | bindings::wq_flags_WQ_MEM_RECLAIM,
            1,
        )
    };
    if queue.is_null() {
        return Err(ENOMEM);
    }
    unsafe { CLOSE_QUEUE = queue };
    let mut startup = Startup::Queue;
    let result = (|| {
        status(unsafe { nv_rs_event_workqueue_init() })?;
        startup = Startup::Events;
        unsafe { nv_rs_software_manager_lock_init() };
        let rc = unsafe { nv_rs_software_manager_init() };
        if rc != 0 {
            let unwind = unsafe { nv_rs_software_manager_shutdown() };
            if unwind != 0 {
                unsafe {
                    bindings::_printk(
                        c"\x014nvidia_rs: partial software manager unwind failed (%d)\n"
                            .as_ptr()
                            .cast(),
                        unwind,
                    );
                }
            }
            return Err(rc);
        }
        startup = Startup::Software;
        unsafe { nv_rs_hwmon_init() };
        status(unsafe { nv_rs_rmapi_node_init() })?;
        startup = Startup::Rmapi;
        unsafe { nv_rs_vram_export_init() };
        status(unsafe { nv_rs_uvm_node_init() })?;
        startup = Startup::Uvm;
        status(unsafe { nv_rs_pci_driver_register() })?;
        startup = Startup::Pci;

        unsafe {
            bindings::__mutex_init(
                Opaque::cast_into(&raw const DEVICE_LOCK),
                c"nv_rs_diagnostic_device_lock".as_ptr().cast(),
                static_lock_class!().as_ptr(),
            );
            DEVICE_STATE = state.0;
        }
        let rc = unsafe { bindings::misc_register(&raw mut CONTROL) };
        if rc != 0 {
            unsafe {
                DEVICE_STATE = ptr::null_mut();
                bindings::mutex_destroy(Opaque::cast_into(&raw const DEVICE_LOCK));
            }
            return Err(rc);
        }
        unsafe { nv_rs_gpu_module_init_commit() };
        Ok(())
    })();
    if result.is_err() {
        unsafe { startup.unwind() };
        return result;
    }
    core::mem::forget(state);
    unsafe {
        bindings::_printk(
            c"\x016nvidia_rs: /dev/nvidia-rsctl protocol %u (runtime_engines=%u)\n"
                .as_ptr()
                .cast(),
            version,
            u32::from(nv_rs_runtime_engines()),
        );
    }
    Ok(())
}

// This composite external module keeps the raw errno returned by each
// subsystem, using the same named entry points Linux modpost consumes from C.
#[no_mangle]
#[link_section = ".init.text"]
unsafe extern "C" fn init_module() -> i32 {
    unsafe { start() }.err().unwrap_or(0)
}

#[no_mangle]
#[link_section = ".exit.text"]
unsafe extern "C" fn cleanup_module() {
    unsafe {
        bindings::misc_deregister(&raw mut CONTROL);
        #[cfg(nv_rs_unified)]
        crate::gpu_owner_native::params::overrides::stop();
        nv_rs_pci_driver_unregister();
        nv_rs_vram_export_flush();
        nv_rs_uvm_node_exit();
        nv_rs_rmapi_node_exit();
        nv_rs_event_workqueue_destroy();
        // A returning worker may just have released the final module pin.
        destroy_close_queue();
        drain_software_manager();
        bindings::mutex_destroy(Opaque::cast_into(&raw const DEVICE_LOCK));
        bindings::kfree(DEVICE_STATE);
        DEVICE_STATE = ptr::null_mut();
        #[cfg(nv_rs_unified)]
        {
            let retained = crate::dma_native::retained_context_count();
            if retained != 0 {
                bindings::_printk(c"\x014nvidia_rs: %u DMA contexts still retained at module exit\n".as_ptr().cast(), retained);
            }
        }
    }
}

// Keep the entry points addressable for objtool's IBT validation, as the
// kernel's Rust module macro does for loadable modules.
#[used(compiler)]
#[link_section = ".init.data"]
static INIT_ENTRY: unsafe extern "C" fn() -> i32 = init_module;

#[used(compiler)]
#[link_section = ".exit.data"]
static EXIT_ENTRY: unsafe extern "C" fn() = cleanup_module;

// Direct same-crate calls to native Rust modules.
#[cfg(nv_rs_unified)]
use crate::event_work_native::nv_rs_event_workqueue_destroy;
#[cfg(nv_rs_unified)]
use crate::gpu_owner_native::nv_rs_gpu_owner_init_globals;
#[cfg(nv_rs_unified)]
use crate::pci_driver_native::nv_rs_pci_driver_unregister;
#[cfg(nv_rs_unified)]
use crate::uvm_device_native::nv_rs_uvm_node_init;

// Direct same-crate calls to native Rust modules.
#[cfg(nv_rs_unified)]
use crate::event_work_native::nv_rs_event_workqueue_init;
#[cfg(nv_rs_unified)]
use crate::pci_driver_native::nv_rs_pci_driver_register;
#[cfg(nv_rs_unified)]
use crate::software_manager_native::nv_rs_software_manager_lock_init;

// Standalone FFI declarations for individually compiled oracle and guest modules.
#[cfg(not(nv_rs_unified))]
unsafe extern "C" {
    fn nv_rs_event_workqueue_destroy();
    fn nv_rs_gpu_owner_init_globals();
    fn nv_rs_pci_driver_unregister();
    fn nv_rs_uvm_node_init() -> i32;
    fn nv_rs_event_workqueue_init() -> i32;
    fn nv_rs_pci_driver_register() -> i32;
    fn nv_rs_software_manager_lock_init();
}
