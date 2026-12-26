// SPDX-License-Identifier: MIT
//! Run in a Linux R580 guest without libcuda. Exercise the three two-phase UVM
//! routes through the actual device, including successful reuse after UVM_FREE.
//! Build with rustc --edition 2024 tools/vm/uvm_local_ioctl.rs -o target/uvm-local-ioctl
use std::{fs::OpenOptions, os::fd::AsRawFd};

unsafe extern "C" {
    fn ioctl(fd: i32, cmd: std::ffi::c_ulong, ...) -> i32;
}

fn main() {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/nvidia-uvm")
        .unwrap();
    let check = |cmd: u32, fields: &[u64], expected: u32| {
        // R580 has a 32-bit status and four bytes of padding after these fields.
        let mut block = [0u64; 6];
        block[..fields.len()].copy_from_slice(fields);
        block[fields.len()] = u64::MAX;
        // SAFETY: The file is live and the aligned mutable block covers all five ioctl layouts.
        let rc = unsafe { ioctl(file.as_raw_fd(), cmd.into(), block.as_mut_ptr()) };
        assert_eq!(rc, 0, "ioctl {cmd:#x}: {}", std::io::Error::last_os_error());
        assert_eq!(&block[..fields.len()], fields, "input changed for {cmd:#x}");
        assert_eq!(
            block[fields.len()],
            0xffff_ffff_0000_0000 | u64::from(expected),
            "unexpected status or padding for {cmd:#x}"
        );
    };
    check(0x3000_0001, &[0], 0);
    let base = 0x4000_0000;
    let size = 0x20_0000;
    for _ in 0..32 {
        check(0x49, &[base, size], 0); // Create an empty external range.
        check(0x1f, &[0, base, size], 0x1e); // External ranges cannot join a range group.
        check(0x42, &[base, size, 0, 0], 0x26); // No GPU registered.
        check(0x22, &[base, size], 0);
        check(0x22, &[base, size], 0x1e); // Range was removed once.
    }
    println!("UVM local ioctls passed 32 create, validate, free and reuse cycles");
}
