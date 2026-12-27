// SPDX-License-Identifier: MIT

//! NVKMS surface backing and cross-file grants.

use super::*;
use kernel::alloc::{flags::GFP_KERNEL, KBox};

unsafe extern "C" {
    fn nv_rs_nvkms_surface_register(
        file: u64,
        device: u32,
        gpu: u32,
        use_fd: u8,
        plane_fd: i32,
        offset: u64,
        pitch: u32,
        size: u64,
        width: u32,
        height: u32,
        layout: u32,
        format: u32,
        backing: u64,
        out_surface: *mut u32,
    ) -> i32;
    fn nv_rs_nvkms_surface_unregister(file: u64, device: u32, surface: u32, skip_sync: u8) -> i32;
    fn nv_rs_nvkms_surface_grant(file: u64, device: u32, surface: u32, grant_file: u64) -> i32;
    fn nv_rs_nvkms_surface_grant_rm_device(grant_file: u64, out_gpu: *mut u32) -> i32;
    fn nv_rs_nvkms_surface_acquire(
        file: u64,
        device: u32,
        gpu: u32,
        grant_file: u64,
        out_surface: *mut u32,
    ) -> i32;
    fn nv_rs_nvkms_surface_release(file: u64, device: u32, surface: u32) -> i32;
    fn nv_rs_nvkms_surface_pop_reaped_backing() -> u64;
}

struct FileRef(*mut bindings::file);

impl FileRef {
    fn get(fd: i32) -> Status<Self> {
        if fd < 0 {
            return Err(EBADF);
        }
        let file = unsafe { bindings::fget(fd as u32) };
        if file.is_null() {
            Err(EBADF)
        } else {
            Ok(Self(file))
        }
    }
}

impl Drop for FileRef {
    fn drop(&mut self) {
        unsafe { bindings::fput(self.0) };
    }
}

pub(super) struct ModesetFd {
    _file: FileRef,
    data: *const File,
}

impl ModesetFd {
    pub(super) fn get(fd: i32) -> Status<Self> {
        let file = FileRef::get(fd)?;
        let inner = unsafe { &*file.0 };
        if !ptr::eq(inner.f_op, &raw const FOPS) || inner.private_data.is_null() {
            return Err(EINVAL);
        }
        Ok(Self {
            _file: file,
            data: inner.private_data.cast(),
        })
    }

    pub(super) fn into_raw(self) -> *mut bindings::file {
        let raw = self._file.0;
        core::mem::forget(self);
        raw
    }

    pub(super) fn data(&self) -> &File {
        // fget pins this VFS file and release cannot free private_data until fput.
        unsafe { &*self.data }
    }
}

struct DmaBuf(*mut bindings::dma_buf);

impl Drop for DmaBuf {
    fn drop(&mut self) {
        unsafe { bindings::dma_buf_put(self.0) };
    }
}

enum Backing {
    DmaBuf { _reference: DmaBuf },
    RmFile { file: FileRef, size: u64 },
}

impl Backing {
    fn get(fd: i32, size: u64) -> Status<Self> {
        let raw = unsafe { bindings::dma_buf_get(fd) };
        if !(-4095..0).contains(&(raw as isize)) && !raw.is_null() {
            let dmabuf = DmaBuf(raw);
            if size > unsafe { (*raw).size } as u64 {
                return Err(EINVAL);
            }
            return Ok(Self::DmaBuf { _reference: dmabuf });
        }
        let file = FileRef::get(fd)?;
        let inode = unsafe { &*(*file.0).f_inode };
        if u32::from(inode.i_mode) & bindings::S_IFMT != bindings::S_IFCHR
            || inode.i_rdev >> bindings::MINORBITS != 195
        {
            return Err(EINVAL);
        }
        Ok(Self::RmFile { file, size })
    }
}

#[cfg(nv_rs_modeset_unified)]
unsafe extern "Rust" {
    fn nv_rs_nvkms_surface_backing(file: u64, device: u32, surface: u32) -> Option<u64>;
}

/// # Safety
/// Hold the owner lock across this call and the callback. Unregister and
/// drain may free the backing as soon as that lock drops.
#[cfg(nv_rs_modeset_unified)]
pub(super) unsafe fn with_rm_file<T>(
    owner: &File, device: u32, surface: u32, offset: u64,
    use_file: impl FnOnce(&kernel::fs::LocalFile, u64) -> Status<T>,
) -> Status<T> {
    // SAFETY: Registration stores a KBox<Backing> and the lookup is
    // serialized with every release by the caller's owner guard.
    unsafe {
        let token = nv_rs_nvkms_surface_backing(owner.id(), device, surface).ok_or(EINVAL)?;
        let Some(Backing::RmFile { file, size }) = (token as *const Backing).as_ref() else {
            return Err(EINVAL);
        };
        if !crate::modeset_vblank_native::policy::vblank_sem_offset_ok(offset, *size) {
            return Err(EINVAL);
        }
        use_file(kernel::fs::LocalFile::from_raw_file(file.0), *size)
    }
}

pub(super) fn drain() {
    loop {
        let token = unsafe { nv_rs_nvkms_surface_pop_reaped_backing() };
        if token == 0 {
            break;
        }
        // The surface table returns each retired allocation exactly once.
        drop(unsafe { KBox::<Backing>::from_raw(token as *mut Backing) });
    }
}

#[repr(C)]
struct Register {
    device: u32,
    use_fd: u8,
    reserved: [u8; 11],
    fd: i32,
    pad: u32,
    offset: u64,
    pitch: u32,
    pad2: u32,
    size: u64,
    other_planes: [u8; 64],
    width: u32,
    height: u32,
    layout: u32,
    format: u32,
    tail: [u8; 24],
}

// SAFETY: All fields are integer scalars or arrays; every bit pattern is valid.
unsafe impl FromBytes for Register {}

const _: () = {
    assert!(size_of::<Register>() == 152);
    assert!(core::mem::offset_of!(Register, fd) == 16);
    assert!(core::mem::offset_of!(Register, offset) == 24);
    assert!(core::mem::offset_of!(Register, size) == 40);
    assert!(core::mem::offset_of!(Register, width) == 112);
};

pub(super) fn register(file: &File, request: &Request) -> Status {
    request.exact(152)?;
    let args = request.read::<Register>()?;
    if args.use_fd == 0 || args.fd < 0 {
        return Err(EINVAL);
    }
    let backing = KBox::new(Backing::get(args.fd, args.size)?, GFP_KERNEL).map_err(|_| ENOMEM)?;
    let token = ptr::from_ref(&*backing) as u64;
    let mut surface = 0;
    {
        let _owner = owner_lock();
        file.with_state(|state| {
            let dev = state.device(args.device).ok_or(EINVAL)?;
            check(unsafe {
                nv_rs_nvkms_surface_register(
                    file.id(),
                    args.device,
                    dev.gpu,
                    args.use_fd,
                    args.fd,
                    args.offset,
                    args.pitch,
                    args.size,
                    args.width,
                    args.height,
                    args.layout,
                    args.format,
                    token,
                    &mut surface,
                )
            })
        })?;
        let _ = KBox::into_raw(backing);
    }
    if let Err(error) = request.write(144, &surface) {
        let _owner = owner_lock();
        unsafe { nv_rs_nvkms_surface_unregister(file.id(), args.device, surface, 0) };
        drain();
        return Err(error);
    }
    Ok(())
}

#[repr(C)]
struct Unregister {
    device: u32,
    surface: u32,
    skip_sync: u8,
    pad: [u8; 3],
}

// SAFETY: All fields are integer scalars or arrays; every bit pattern is valid.
unsafe impl FromBytes for Unregister {}

pub(super) fn unregister(file: &File, request: &Request) -> Status {
    request.exact(16)?;
    let args = request.read::<Unregister>()?;
    {
        let _owner = owner_lock();
        file.with_state(|state| {
            state.device(args.device).ok_or(EINVAL)?;
            check(unsafe {
                nv_rs_nvkms_surface_unregister(file.id(), args.device, args.surface, args.skip_sync)
            })?;
            drain();
            Ok::<(), i32>(())
        })?;
    }
    request.write(12, &0u32)
}

#[repr(C)]
struct Grant {
    device: u32,
    surface: u32,
    fd: i32,
}

// SAFETY: All fields are integer scalars or arrays; every bit pattern is valid.
unsafe impl FromBytes for Grant {}

pub(super) fn grant(file: &File, request: &Request) -> Status {
    request.exact(16)?;
    let args = request.read::<Grant>()?;
    let recipient = ModesetFd::get(args.fd)?;
    let recipient = recipient.data();
    if recipient
        .role
        .compare_exchange(FRESH, GRANT, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return Err(EINVAL);
    }
    let status = {
        let _owner = owner_lock();
        file.with_state(|state| {
            state.device(args.device).ok_or(EINVAL)?;
            check(unsafe {
                nv_rs_nvkms_surface_grant(file.id(), args.device, args.surface, recipient.id())
            })
        })
    };
    if let Err(error) = status {
        recipient.role.store(FRESH, Ordering::Release);
        return Err(error);
    }
    request.write(12, &0u32)
}

pub(super) fn acquire(file: &File, request: &Request) -> Status {
    request.exact(12)?;
    let grant = ModesetFd::get(request.read::<i32>()?)?;
    let grant = grant.data();
    let (device, surface) = {
        let _owner = owner_lock();
        let mut gpu = 0;
        check(unsafe { nv_rs_nvkms_surface_grant_rm_device(grant.id(), &mut gpu) })?;
        file.with_state(|state| {
            let dev = state
                .devices
                .iter()
                .find(|dev| dev.handle != 0 && dev.gpu == gpu)
                .ok_or(EINVAL)?;
            let mut surface = 0;
            check(unsafe {
                nv_rs_nvkms_surface_acquire(file.id(), dev.handle, gpu, grant.id(), &mut surface)
            })?;
            Ok::<(u32, u32), i32>((dev.handle, surface))
        })?
    };
    if let Err(error) = request.write(4, &[device, surface]) {
        let _owner = owner_lock();
        unsafe { nv_rs_nvkms_surface_release(file.id(), device, surface) };
        drain();
        return Err(error);
    }
    Ok(())
}

pub(super) fn release(file: &File, request: &Request) -> Status {
    request.exact(12)?;
    let [device, surface] = request.read::<[u32; 2]>()?;
    {
        let _owner = owner_lock();
        file.with_state(|state| {
            state.device(device).ok_or(EINVAL)?;
            check(unsafe { nv_rs_nvkms_surface_release(file.id(), device, surface) })?;
            drain();
            Ok::<(), i32>(())
        })?;
    }
    request.write(8, &0u32)
}
