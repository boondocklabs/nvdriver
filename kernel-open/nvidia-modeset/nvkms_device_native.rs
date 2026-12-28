// SPDX-License-Identifier: MIT

//! The standalone NVKMS character devices and their per-open state.

use core::{
    cell::UnsafeCell,
    mem::{self, size_of, MaybeUninit},
    ptr,
    sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering},
};
use kernel::{
    bindings,
    ffi::{c_long, c_ulong},
    static_lock_class,
    transmute::FromBytes,
    types::Opaque,
    uaccess::{UserPtr, UserSlice, UserSliceWriter},
};

#[path = "nvkms_attributes_native.rs"]
mod attributes;
#[path = "nvkms_controls_native.rs"]
mod controls;
#[path = "nvkms_modes_native.rs"]
mod modes;
#[path = "nvkms_queries_native.rs"]
mod queries;
#[path = "nvkms_display_controls_native.rs"]
mod display_controls;
#[path = "nvkms_events_native.rs"]
mod events;
#[path = "nvkms_groups_native.rs"]
mod groups;
#[path = "nvkms_permissions_native.rs"]
mod permissions;
#[path = "nvkms_surface_native.rs"]
mod surface;

type Status<T = ()> = Result<T, i32>;

const EINVAL: i32 = -(bindings::EINVAL as i32);
const ENOMEM: i32 = -(bindings::ENOMEM as i32);
const ENOSPC: i32 = -(bindings::ENOSPC as i32);
const EBADF: i32 = -(bindings::EBADF as i32);
const EPERM: i32 = -(bindings::EPERM as i32);
const ENOTTY: i32 = -(bindings::ENOTTY as i32);
const EOPNOTSUPP: i32 = -(bindings::EOPNOTSUPP as i32);
const POLLERR: u32 = 0x0008;
const FRESH: i32 = 0;
const CLIENT: i32 = 1;
const GRANT: i32 = 2;
const RESERVING: i32 = 3;
const PERMISSION_GRANT: i32 = 4;
const UNICAST_EVENT: i32 = 5;
const SWAP_GROUP_GRANT: i32 = 6;
const IOCTL: u32 = kernel::ioctl::_IOWR::<Request>(b'm' as u32, 0);
const DEVICE_REPLY: usize = 624;
const MAX_REQUEST: usize = 65_536;

unsafe extern "Rust" {
    fn nv_rs_nvkms_ownership_is_owner(gpu: u32, file: u64, device: u32) -> bool;
}

unsafe extern "C" {
    fn nv_rs_device_file_initial_mode() -> u16;
    fn nv_rs_nvkms_validate_alloc_device(address: u64, size: u32, gpu: u32, mig: u32) -> i32;
    fn nv_rs_nvkms_validate_free_device(address: u64, size: u32, device: u32) -> i32;
    fn nv_rs_nvkms_validate_query_disp(
        address: u64,
        size: u32,
        device_exists: u8,
        display: u32,
        displays: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_query_framelock(
        address: u64,
        size: u32,
        handle: u32,
        boards: u32,
    ) -> i32;
    fn nv_rs_nvkms_validate_get_next_event(address: u64, size: u32) -> i32;
    fn nv_rs_nvkms_validate_fbcon_disabled_userspace(address: u64, size: u32, exists: u8) -> i32;
    fn nv_rs_nvkms_ownership_grab(gpu: u32, file: u64, device: u32) -> i32;
    fn nv_rs_nvkms_ownership_release(gpu: u32, file: u64, device: u32) -> i32;
    fn nv_rs_nvkms_ownership_release_device(file: u64, device: u32);
    fn nv_rs_nvkms_ownership_release_file(file: u64);
    fn nv_rs_nvkms_state_rel_dev(file: u64, device: u32);
    fn nv_rs_nvkms_state_rel_file(file: u64);
    fn nv_rs_nvkms_surface_release_device(file: u64, device: u32);
    fn nv_rs_nvkms_surface_release_file(file: u64);
}

struct Lock(*mut bindings::mutex);

impl Lock {
    fn acquire(lock: *mut bindings::mutex) -> Self {
        unsafe { bindings::mutex_lock(lock) };
        Self(lock)
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        unsafe { bindings::mutex_unlock(self.0) };
    }
}

static mut OWNER_LOCK: Opaque<bindings::mutex> = Opaque::uninit();

fn owner_lock() -> Lock {
    Lock::acquire(Opaque::cast_into(&raw const OWNER_LOCK))
}

#[derive(Clone, Copy)]
struct Device {
    handle: u32,
    gpu: u32, // RM device instance
    gpu_id: u32, // physical GPU identity
    display: *mut events::Display,
    heads: u32,
}

#[path = "nvkms_wire.rs"]
mod wire;

struct State {
    abi: wire::FileAbi,
    next_device: u32,
    devices: [Device; 16],
    hotplug: [wire::Hotplug; 16],
    events: wire::Events,
}

fn next_handle(next: &mut u32) -> u32 {
    let handle = *next;
    *next = handle.wrapping_add(1).max(1);
    handle
}

impl State {
    fn device(&self, handle: u32) -> Option<Device> {
        self.devices
            .iter()
            .copied()
            .find(|dev| dev.handle == handle && handle != 0)
    }

}

// List membership pins the file against final release during GPU removal.
// Lock order is FILES_LOCK -> OWNER_LOCK -> file state. No user copies
// are allowed under FILES_LOCK.
static mut FILES_LOCK: Opaque<bindings::mutex> = Opaque::uninit();
// A hotplug worker cannot take FILES_LOCK: remove_gpu holds it while
// joining workers. List writers take both locks, readers need only one.
static mut EVENT_FILES: Opaque<bindings::mutex> = Opaque::uninit();
static mut FILES: *mut File = ptr::null_mut();

pub(crate) fn init_files() {
    unsafe {
        bindings::__mutex_init(
            Opaque::cast_into(&raw const EVENT_FILES),
            c"nv_rs_modeset_event_files".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
        bindings::__mutex_init(
            Opaque::cast_into(&raw const FILES_LOCK),
            c"nv_rs_modeset_files".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
    }
}

fn files_lock() -> Lock {
    Lock::acquire(Opaque::cast_into(&raw const FILES_LOCK))
}

#[cfg(nv_rs_modeset_unified)]
pub(crate) fn remove_gpu(gpu: u32) {
    let _files = files_lock();
    crate::modeset_hw_commit_native::backend::begin_remove(gpu);
    // SAFETY: release must unlink under FILES_LOCK before destroying any file.
    let mut current = unsafe { FILES };
    while let Some(file) = unsafe { current.as_ref() } {
        let handles = file.with_state(|state| {
            state.devices.map(|slot| {
                // Only the file mutex protects the standalone display pointer.
                match unsafe { slot.display.as_ref() } {
                    Some(display) if display.gpu_id() == gpu => slot.handle,
                    _ => 0,
                }
            })
        });
        for handle in handles {
            if handle != 0 {
                // A concurrent FREE_DEVICE may already have closed the slot.
                let _ = file.release_device(handle);
            }
        }
        current = unsafe { *file.next.get() };
    }
}

fn event_files_lock() -> Lock {
    Lock::acquire(Opaque::cast_into(&raw const EVENT_FILES))
}

/// Called from the hotplug worker after it has dropped the display locks.
pub(crate) fn hotplug(gpu: u32, mask: u32) {
    if gpu == 0 {
        return;
    }
    let _list = event_files_lock();
    // SAFETY: The list lock excludes final release and link changes.
    let mut current = unsafe { FILES };
    while let Some(file) = unsafe { current.as_ref() } {
        let wake = file.with_state(|state| {
            let pending = state.events.pending();
            for (slot, changes) in state.devices.iter().zip(&mut state.hotplug) {
                if slot.handle != 0 && slot.gpu_id == gpu {
                    changes.changed(&mut state.events, slot.handle, mask);
                }
            }
            !pending && state.events.pending()
        });
        if wake {
            events::wake(file);
        }
        current = unsafe { *file.next.get() };
    }
}

struct File {
    next: UnsafeCell<*mut File>,
    lock: Opaque<bindings::mutex>,
    role: AtomicI32,
    grant_gpu_id: AtomicU32,
    event_pending: AtomicBool,
    event_wait: Opaque<bindings::wait_queue_head>,
    state: UnsafeCell<State>,
}

impl File {
    fn id(&self) -> u64 {
        ptr::from_ref(self) as u64
    }

    fn with_state<T>(&self, f: impl FnOnce(&mut State) -> T) -> T {
        let _lock = Lock::acquire(self.lock.get());
        // The file mutex covers every access to State.
        f(unsafe { &mut *self.state.get() })
    }

    fn release_device(&self, handle: u32) -> Status {
        let display = {
            let _owner = owner_lock();
            self.with_state(|state| {
                let dev = state
                    .devices
                    .iter_mut()
                    .find(|dev| dev.handle == handle && handle != 0)
                    .ok_or(EINVAL)?;
                let display = mem::replace(&mut dev.display, ptr::null_mut());
                dev.handle = 0;
                unsafe {
                    nv_rs_nvkms_ownership_release_device(self.id(), handle);
                    nv_rs_nvkms_surface_release_device(self.id(), handle);
                    nv_rs_nvkms_state_rel_dev(self.id(), handle);
                }
                surface::drain();
                Ok::<_, i32>(display)
            })?
        };
        // Closing joins vblank work. The device is already detached from this file.
        unsafe { events::kms_standalone_close(display) };
        Ok(())
    }
}

#[repr(C)]
struct Request {
    command: u32,
    size: u32,
    address: u64,
}

// SAFETY: All fields are integer scalars or arrays; every bit pattern is valid.
unsafe impl FromBytes for Request {}

const _: () = assert!(size_of::<Request>() == 16);

impl Request {
    fn read<T: FromBytes>(&self) -> Status<T> {
        let size = size_of::<T>();
        if self.address == 0 || (self.size as usize) < size {
            return Err(EINVAL);
        }
        read_user(self.address as usize, size)
    }

    fn exact(&self, size: u32) -> Status {
        if self.size != size || self.address == 0 {
            Err(EINVAL)
        } else {
            Ok(())
        }
    }

    fn writer(&self, offset: usize, size: usize) -> UserSliceWriter {
        let ptr = UserPtr::from_addr(self.address as usize).wrapping_byte_add(offset);
        UserSlice::new(ptr, size).writer()
    }

    fn write<T: kernel::transmute::AsBytes>(&self, offset: usize, value: &T) -> Status {
        self.writer(offset, size_of::<T>())
            .write(value)
            .map_err(|err| err.to_errno())
    }
}

fn read_user<T: FromBytes>(address: usize, size: usize) -> Status<T> {
    UserSlice::new(UserPtr::from_addr(address), size)
        .reader()
        .read::<T>()
        .map_err(|err| err.to_errno())
}

fn check(rc: i32) -> Status {
    if rc == 0 {
        Ok(())
    } else {
        Err(rc)
    }
}

fn allocate_device(file: &File, request: &Request) -> Status {
    let size = request.size as usize;
    if size < DEVICE_REPLY + size_of::<[u32; 13]>()
        || size > MAX_REQUEST
        || request
            .address
            .checked_add(u64::from(request.size))
            .is_none()
    {
        return Err(EINVAL);
    }
    let data = request.read::<[u32; 10]>()?;
    let abi = wire::Abi::from_version(data[0]);
    let gpu = data[8];
    check(unsafe {
        nv_rs_nvkms_validate_alloc_device(request.address, request.size, gpu, data[9])
    })?;
    let files = files_lock();
    let (display, heads, gpu_id) = crate::modeset_hw_commit_native::backend::standalone_open(gpu)?;
    let handle = match file.with_state(|state| {
        if state.devices.iter().any(|d| d.handle != 0 && d.gpu == gpu && d.gpu_id != gpu_id) {
            return Err(EINVAL);
        }
        let (slot, changes) = state
            .devices
            .iter_mut()
            .zip(&mut state.hotplug)
            .find(|(dev, _)| dev.handle == 0)
            .ok_or(ENOSPC)?;
        state.abi.begin(abi)?;
        let handle = next_handle(&mut state.next_device);
        *changes = wire::Hotplug::default();
        *slot = Device {
            handle,
            gpu,
            gpu_id,
            display,
            heads,
        };
        Ok::<u32, i32>(handle)
    }) {
        Ok(handle) => handle,
        Err(error) => {
            unsafe { events::kms_standalone_close(display) };
            return Err(error);
        }
    };
    drop(files);
    // Emit the fixed header followed by zeros through the entire caller-supplied reply.
    let header = abi.device_header(handle, heads);
    let reply_size = size.wrapping_sub(DEVICE_REPLY);
    let mut writer = request.writer(DEVICE_REPLY, reply_size);
    let result = (|| {
        writer.write(&header)?;
        let zero = [0u8; 128];
        while writer.len() >= zero.len() {
            writer.write(&zero)?;
        }
        if let Some(tail) = zero.get(..writer.len()) {
            writer.write_slice(tail)?;
        }
        Ok::<(), kernel::error::Error>(())
    })();
    if let Err(error) = result {
        let _ = file.release_device(handle);
        file.with_state(|state| state.abi.finish(false));
        return Err(error.to_errno());
    }
    let wake = file.with_state(|state| {
        state.abi.finish(true);
        let pending = state.events.pending();
        if let Some(index) = state.devices.iter().position(|d| d.handle == handle) {
            state.hotplug[index].publish(&mut state.events, handle);
        }
        !pending && state.events.pending()
    });
    if wake {
        events::wake(file);
    }
    Ok(())
}

fn free_device(file: &File, request: &Request) -> Status {
    let handle = request.read::<u32>()?;
    check(unsafe { nv_rs_nvkms_validate_free_device(request.address, request.size, handle) })?;
    file.release_device(handle)
}

fn ownership(file: &File, request: &Request, grab: bool) -> Status {
    request.exact(8)?;
    let device = request.read::<u32>()?;
    {
        let _owner = owner_lock();
        file.with_state(|state| {
            let dev = state.device(device).ok_or(EINVAL)?;
            if grab {
                check(unsafe { nv_rs_nvkms_ownership_grab(dev.gpu, file.id(), device) })
            } else {
                check(unsafe { nv_rs_nvkms_ownership_release(dev.gpu, file.id(), device) })?;
                unsafe { nv_rs_nvkms_state_rel_dev(file.id(), device) };
                Ok(())
            }
        })?;
    }
    request.write(4, &0u32)
}

fn require_owner(state: &State, file: &File, device: u32) -> Status {
    let dev = state.device(device).ok_or(EINVAL)?;
    // SAFETY: The caller holds the owner and file locks.
    if !unsafe { nv_rs_nvkms_ownership_is_owner(dev.gpu, file.id(), device) } {
        return Err(EPERM);
    }
    Ok(())
}

fn ioctl_request(file: &File, request: &Request, abi: wire::Abi) -> Status {
    let address = request.address;
    let size = request.size;
    match request.command {
        0 => allocate_device(file, request),
        1 => free_device(file, request),
        2 => events::query_display(file, request),
        3..=6 => queries::ioctl(file, request, abi),
        7..=9 => modes::ioctl(file, request, abi),
        10..=16 | 43 => display_controls::ioctl(file, request, abi),
        17 => surface::register(file, request),
        18 => surface::unregister(file, request),
        19 => surface::grant(file, request),
        20 => surface::acquire(file, request),
        21 => surface::release(file, request),
        22..=27 => attributes::ioctl(file, request, abi),
        28 => {
            request.exact(20)?;
            let handle = request.read::<u32>()?;
            check(unsafe { nv_rs_nvkms_validate_query_framelock(address, size, handle, 0) })
        }
        32 => {
            check(unsafe { nv_rs_nvkms_validate_get_next_event(address, size) })?;
            let reply = file.with_state(|state| state.events.pop(abi));
            request.write(8, &reply)
        }
        33 => {
            request.exact(8)?;
            let mask = request.read::<u32>()?;
            wire::protocol::validate_event_interest_mask(address, size, abi.since_615(), mask)?;
            file.with_state(|state| state.events.mask = mask);
            request.write(4, &0u32)
        }
        34 => events::clear(request),
        38 => ownership(file, request, true),
        39 => ownership(file, request, false),
        40 => permissions::grant(file, request, abi),
        41 => permissions::acquire(file, request, abi),
        42 => permissions::revoke(file, request, abi),
        44..=53 => groups::ioctl(file, request, abi),
        59 => events::notify(file, request),
        65 => {
            request.exact(8)?;
            let device = request.read::<u32>()?;
            let exists = file.with_state(|state| state.device(device).is_some());
            check(unsafe {
                nv_rs_nvkms_validate_fbcon_disabled_userspace(address, size, u8::from(exists))
            })
        }
        _ => controls::ioctl(file, request),
    }
}

unsafe extern "C" fn open(_: *mut bindings::inode, file: *mut bindings::file) -> i32 {
    let raw = unsafe {
        bindings::__kmalloc_noprof(
            size_of::<File>(),
            bindings::GFP_KERNEL | bindings::__GFP_ZERO,
        )
    }
    .cast::<File>();
    if raw.is_null() {
        return ENOMEM;
    }
    unsafe {
        (*(*raw).state.get()).next_device = 1;
        bindings::__mutex_init(
            (*raw).lock.get(),
            c"nv_rs_modeset_file".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
        bindings::__init_waitqueue_head(
            (*raw).event_wait.get(),
            c"nv_rs_nvkms_event".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
        let _files = files_lock();
        let _events = event_files_lock();
        *(*raw).next.get() = FILES;
        FILES = raw;
        (*file).private_data = raw.cast();
    }
    0
}

unsafe extern "C" fn release(_: *mut bindings::inode, file: *mut bindings::file) -> i32 {
    let raw = unsafe { (*file).private_data }.cast::<File>();
    if let Some(file) = unsafe { raw.as_ref() } {
        {
            let _files = files_lock();
            let _events = event_files_lock();
            unsafe {
                let mut link = &raw mut FILES;
                while let Some(entry) = (*link).as_ref() {
                    if ptr::eq(entry, file) {
                        *link = *entry.next.get();
                        break;
                    }
                    link = entry.next.get();
                }
            }
        }
        {
            let _owner = owner_lock();
            unsafe {
                nv_rs_nvkms_ownership_release_file(file.id());
                nv_rs_nvkms_surface_release_file(file.id());
                nv_rs_nvkms_state_rel_file(file.id());
            }
            surface::drain();
        }
        // Final fput prevents new ioctls and poll calls on this file.
        let state = unsafe { &mut *file.state.get() };
        for device in &state.devices {
            unsafe { events::kms_standalone_close(device.display) };
        }
        unsafe { bindings::mutex_destroy(file.lock.get()) };
    }
    unsafe {
        (*file).private_data = ptr::null_mut();
        bindings::kfree(raw.cast());
    }
    0
}

unsafe extern "C" fn ioctl(file: *mut bindings::file, command: u32, arg: c_ulong) -> c_long {
    let Some(file) = (unsafe { (*file).private_data.cast::<File>().as_ref() }) else {
        return EINVAL as c_long;
    };
    let event_fd =
        match file
            .role
            .compare_exchange(FRESH, CLIENT, Ordering::AcqRel, Ordering::Acquire)
        {
            Ok(_) | Err(CLIENT) => false,
            Err(UNICAST_EVENT) => true,
            Err(_) => return EINVAL as c_long,
        };
    if command != IOCTL {
        return ENOTTY as c_long;
    }
    let result = read_user::<Request>(arg as usize, size_of::<Request>()).and_then(|mut request| {
        let abi = file.with_state(|state| state.abi.for_request(request.command, request.size));
        request.command = abi.translate(request.command)?;
        // An event file may be pinned by other files' waiters. Keeping it
        // event-only prevents cycles between files that each own a waiter.
        if event_fd && !matches!(request.command, 32..=34) {
            return Err(EINVAL);
        }
        ioctl_request(file, &request, abi)
    });
    result.err().unwrap_or(0) as c_long
}

unsafe extern "C" fn poll(raw: *mut bindings::file, wait: *mut bindings::poll_table_struct) -> u32 {
    let Some(file) = (unsafe { (*raw).private_data.cast::<File>().as_ref() }) else {
        return POLLERR;
    };
    if let Some(queue) = unsafe { wait.as_ref().and_then(|table| table._qproc) } {
        unsafe { queue(raw, file.event_wait.get(), wait) };
        core::sync::atomic::fence(Ordering::SeqCst);
    }
    if file.event_pending.load(Ordering::SeqCst) || file.with_state(|state| state.events.pending()) {
        bindings::POLLIN | bindings::POLLRDNORM
    } else {
        0
    }
}

static mut FOPS: bindings::file_operations = bindings::file_operations {
    owner: &raw mut bindings::__this_module,
    open: Some(open),
    release: Some(release),
    poll: Some(poll),
    unlocked_ioctl: Some(ioctl),
    #[cfg(CONFIG_COMPAT)]
    compat_ioctl: bindings::compat_ptr_ioctl,
    ..unsafe { MaybeUninit::zeroed().assume_init() }
};

static mut PRIMARY: bindings::miscdevice = bindings::miscdevice {
    minor: bindings::MISC_DYNAMIC_MINOR as i32,
    name: c"nvidia-rs-modeset".as_ptr().cast(),
    fops: &raw const FOPS,
    mode: 0o666,
    ..unsafe { MaybeUninit::zeroed().assume_init() }
};

static mut COMPAT: bindings::miscdevice = bindings::miscdevice {
    name: c"nvidia-modeset".as_ptr().cast(),
    minor: bindings::MISC_DYNAMIC_MINOR as i32,
    fops: &raw const FOPS,
    mode: 0o666,
    ..unsafe { MaybeUninit::zeroed().assume_init() }
};

static mut COMPAT_REGISTERED: bool = false;

#[no_mangle]
extern "C" fn nv_rs_modeset_nodes_init() -> i32 {
    #[cfg(not(nv_rs_modeset_unified))]
    init_files();
    unsafe {
        bindings::__mutex_init(
            Opaque::cast_into(&raw const OWNER_LOCK),
            c"nv_rs_modeset_owner".as_ptr().cast(),
            static_lock_class!().as_ptr(),
        );
        PRIMARY.mode = nv_rs_device_file_initial_mode();
        COMPAT.mode = PRIMARY.mode;
        let ret = bindings::misc_register(&raw mut PRIMARY);
        if ret != 0 {
            bindings::mutex_destroy(Opaque::cast_into(&raw const OWNER_LOCK));
            return ret;
        }
        COMPAT_REGISTERED = bindings::misc_register(&raw mut COMPAT) == 0;
        i32::from(COMPAT_REGISTERED)
    }
}

#[no_mangle]
extern "C" fn nv_rs_modeset_nodes_exit() {
    unsafe {
        if COMPAT_REGISTERED {
            bindings::misc_deregister(&raw mut COMPAT);
            COMPAT_REGISTERED = false;
        }
        bindings::misc_deregister(&raw mut PRIMARY);
        bindings::mutex_destroy(Opaque::cast_into(&raw const OWNER_LOCK));
    }
}
