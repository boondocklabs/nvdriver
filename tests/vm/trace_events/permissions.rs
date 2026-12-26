// SPDX-License-Identifier: MIT
//! Exercise delegated permissions through the actual R580 ioctl boundary.
use std::{
    fs::{File, OpenOptions},
    io,
    os::fd::AsRawFd,
};

unsafe extern "C" {
    fn ioctl(fd: i32, request: usize, ...) -> i32;
}

#[repr(C)]
struct Request {
    command: u32,
    size: u32,
    address: u64,
}

fn call(file: &File, command: u32, data: &mut [u32]) -> i32 {
    let mut req = Request {
        command,
        size: size_of_val(data) as u32,
        address: data.as_mut_ptr() as u64,
    };
    // SAFETY: The request points to a live writable slice of exactly size bytes.
    if unsafe { ioctl(file.as_raw_fd(), 0xc010_6d00, &mut req) } == 0 {
        0
    } else {
        io::Error::last_os_error().raw_os_error().unwrap()
    }
}

fn open() -> File {
    OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/nvidia-rs-modeset")
        .unwrap()
}

fn device() -> (File, u32) {
    let f = open();
    let mut words = [0; 169];
    words[0] = u32::from_ne_bytes(*b"580.");
    assert_eq!(call(&f, 0, &mut words), 0);
    assert_ne!(words[157], 0);
    assert_ne!(words[159], 0);
    (f, words[157])
}

fn grant(issuer: &File, handle: u32, recipient: &File, kind: u32, mask: u32) -> i32 {
    let mut words = [0; 36];
    words[..4].copy_from_slice(&[recipient.as_raw_fd() as u32, handle, kind, mask]);
    call(issuer, 40, &mut words)
}

fn main() {
    let (owner, dev) = device();
    let (delegate, delegated) = device();
    let token = open();
    assert_eq!(call(&owner, 38, &mut [dev, 0]), 0);
    assert_eq!(grant(&owner, dev, &token, 3, 8), 0);
    let mut acquire = [0; 35];
    acquire[0] = token.as_raw_fd() as u32;
    assert_eq!(call(&delegate, 41, &mut acquire), 0);
    assert_eq!(&acquire[1..4], &[delegated, 3, 8]);
    let child = open();
    assert_eq!(grant(&delegate, delegated, &child, 2, 9), 1);
    assert_eq!(grant(&delegate, delegated, &child, 2, 8), 0);
    let mut cursor = [0; 13];
    cursor[..2].copy_from_slice(&[delegated, 1]);
    assert_eq!(call(&delegate, 10, &mut cursor), 1);
    cursor[0] = dev;
    assert_eq!(call(&owner, 10, &mut cursor), 19);
    let mut revoke = [0; 36];
    revoke[..2].copy_from_slice(&[dev, 1 << 3]);
    assert_eq!(call(&owner, 42, &mut revoke), 0);
    assert_eq!(grant(&delegate, delegated, &open(), 2, 8), 1);
    println!("NVKMS_DELEGATION_PASS");
}
