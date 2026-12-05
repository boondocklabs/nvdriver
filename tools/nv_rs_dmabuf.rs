// SPDX-License-Identifier: MIT
//! CUDA VA dma-buf export on the process's existing UVM and RM file descriptors.

use std::{
    ffi::{c_int, c_ulong},
    fs, io,
    os::{
        fd::{FromRawFd, OwnedFd, RawFd},
        unix::fs::FileTypeExt,
    },
};

const EXPORT: c_ulong = 0x4e520001;
pub const ALLOW_MMAP: u32 = 1;
const MAX_FDS: usize = 32;
const UVM_NODES: &[&str] = &["nvidia-uvm", "nvidia-rs-uvm"];
const RM_NODES: &[&str] = &["nvidiactl", "nvidia-rs-rmapi-ctl"];

pub const EFAULT: i32 = 14;
pub const EINVAL: i32 = 22;
const ENODEV: i32 = 19;
const EINTR: i32 = 4;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Request {
    va: u64,
    size: u64,
    flags: u32,
    fd: i32,
    status: u32,
    rm_fd: i32,
}

const _: () = {
    assert!(size_of::<Request>() == 32);
    assert!(std::mem::offset_of!(Request, fd) == 20);
    assert!(std::mem::offset_of!(Request, rm_fd) == 28);
};

unsafe extern "C" {
    fn ioctl(fd: c_int, request: c_ulong, ...) -> c_int;
}

fn find_fds(names: &[&str]) -> Vec<RawFd> {
    let Ok(entries) = fs::read_dir("/proc/self/fd") else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let fd = entry.file_name().to_str()?.parse().ok()?;
            let path = entry.path();
            let target = fs::read_link(&path).ok()?;
            let name = target.file_name()?.to_str()?;
            if !names.contains(&name) || !fs::metadata(&path).ok()?.file_type().is_char_device() {
                return None;
            }
            Some(fd)
        })
        .take(MAX_FDS)
        .collect()
}

pub fn count_fds() -> isize {
    let Ok(entries) = fs::read_dir("/proc/self/fd") else {
        return -1;
    };
    // The listing includes the directory descriptor used to read it.
    entries.flatten().count() as isize - 1
}

pub unsafe fn submit(uvm: RawFd, request: *mut Request) -> (i32, i32) {
    let result = unsafe { ioctl(uvm, EXPORT, request) };
    let errno = if result == 0 {
        0
    } else {
        io::Error::last_os_error().raw_os_error().unwrap_or(0)
    };
    (result, errno)
}

fn find_export(va: u64, size: usize, flags: u32) -> Result<(OwnedFd, RawFd, Request), (u32, i32)> {
    let uvm = find_fds(UVM_NODES);
    let rm = find_fds(RM_NODES);
    let mut refused = None;
    for uvm in uvm {
        for &rm_fd in &rm {
            let mut request = Request {
                va,
                size: size as u64,
                flags,
                fd: -1,
                status: 0,
                rm_fd,
            };
            let (result, errno) = unsafe { submit(uvm, &raw mut request) };
            if result != 0 {
                if errno == EINTR {
                    return Err((0, EINTR));
                }
                break;
            }
            if request.status == 0 && request.fd >= 0 {
                let fd = unsafe { OwnedFd::from_raw_fd(request.fd) };
                request.fd = -1;
                return Ok((fd, uvm, request));
            }
            refused = Some(request.status);
        }
    }
    Err(refused.map_or((0, ENODEV), |status| (status, EINVAL)))
}

/// Return the exported dma-buf, or the driver's status together with the ioctl errno.
pub fn export(va: u64, size: usize, flags: u32) -> Result<OwnedFd, (u32, i32)> {
    find_export(va, size, flags).map(|(fd, _, _)| fd)
}

/// Find the UVM/RM pair that accepts this allocation for the failed-reply test.
pub fn reply_probe(va: u64, size: usize) -> Option<(RawFd, Request)> {
    let (fd, uvm, request) = find_export(va, size, 0).ok()?;
    drop(fd);
    Some((uvm, request))
}
