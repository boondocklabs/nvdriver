// SPDX-License-Identifier: MIT
//! Drive the actual RM ioctl completion path without a GPU.
use std::{fs::OpenOptions, os::fd::AsRawFd};

unsafe extern "C" {
    fn ioctl(fd: i32, request: usize, ...) -> i32;
}

fn main() {
    let ctl = OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/nvidia-rs-rmapi-ctl")
        .unwrap();
    let mut op = [0x1234u32, 0x456, 0x2080_0101, 0, 0, 0, 0, 0];
    // SAFETY: The encoded size matches the writable 32-byte control block.
    let rc = unsafe { ioctl(ctl.as_raw_fd(), 0xc020_462a, op.as_mut_ptr()) };
    assert_eq!(rc, 0);
    assert_ne!(op[7], 0);
}
