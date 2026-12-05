// SPDX-License-Identifier: MIT

//! Freestanding i386 RM control probe. Opens software root clients only.

#![no_std]
#![no_main]

use core::{arch::global_asm, panic::PanicInfo};

const OPEN: u32 = 5;
const CLOSE: u32 = 6;
const WRITE: u32 = 4;
const IOCTL: u32 = 54;
const NV_ESC_RM_ALLOC_32: u32 = 0xc020462b;
const NV_ESC_RM_ALLOC_64: u32 = 0xc030462b;
const NV_ESC_RM_FREE: u32 = 0xc0104629;
const NV_ESC_RM_CONTROL: u32 = 0xc020462a;
const CONTROL_NODE: &str = concat!(env!("NV_RS_COMPAT_CONTROL_NODE"), "\0");
const SUCCESS: &str = concat!(
    "{\"i386_software_control_cases_passed\":5,\"node\":\"",
    env!("NV_RS_COMPAT_CONTROL_NODE"),
    "\",\"scope\":\"ROOT_NVOS21_NVOS64_NULL_FREE_only\"}\n"
);

// Align the initial stack for a normal i386 C-ABI call. The syscall thunk
// preserves EBX, a callee-saved register in that ABI and argument 1 for int80.
global_asm!(
    ".text",
    ".global _start",
    ".type _start,@function",
    "_start:",
    "and esp, -16",
    "call probe_main",
    "mov ebx, eax",
    "mov eax, 1",
    "int 0x80",
    "ud2",
    ".size _start, .-_start",
    ".global compat_int80",
    ".hidden compat_int80",
    ".type compat_int80,@function",
    "compat_int80:",
    "push ebx",
    "mov eax, [esp + 8]",
    "mov ebx, [esp + 12]",
    "mov ecx, [esp + 16]",
    "mov edx, [esp + 20]",
    "int 0x80",
    "pop ebx",
    "ret",
    ".size compat_int80, .-compat_int80",
);

unsafe extern "C" {
    fn compat_int80(number: u32, arg1: usize, arg2: usize, arg3: usize) -> i32;
}

#[repr(C, align(8))]
struct Allocation([u32; 12]);

fn request(fd: usize, cmd: u32, words: &mut [u32]) -> i32 {
    // SAFETY: Each command passes its complete writable ABI buffer. The
    // kernel borrows it only for this synchronous ioctl.
    unsafe { compat_int80(IOCTL, fd, cmd as usize, words.as_mut_ptr().addr()) }
}

fn run(fd: usize) -> i32 {
    for (cmd, status) in [(NV_ESC_RM_ALLOC_32, 7), (NV_ESC_RM_ALLOC_64, 10)] {
        let mut wrapper = Allocation([0; 12]);
        wrapper.0[3] = 0x41;
        if request(fd, cmd, &mut wrapper.0) != 0 || wrapper.0[status] != 0 || wrapper.0[2] == 0 {
            return 2;
        }
        let root = wrapper.0[2];
        let mut release = [root, 0xdeadbeef, root, u32::MAX];
        if request(fd, NV_ESC_RM_FREE, &mut release) != 0 || release[3] != 0 {
            return 3;
        }
    }

    let mut wrapper = Allocation([u32::MAX; 12]);
    wrapper.0[2] = 0x20800000;
    wrapper.0[6] = 4;
    if request(fd, NV_ESC_RM_CONTROL, &mut wrapper.0) != 0 || wrapper.0[7] != 0 {
        return 4;
    }
    0
}

#[unsafe(no_mangle)]
extern "C" fn probe_main() -> i32 {
    // SAFETY: CONTROL_NODE is a static, NUL-terminated pathname.
    let fd = unsafe { compat_int80(OPEN, CONTROL_NODE.as_ptr().addr(), 2, 0) };
    if fd < 0 {
        return 1;
    }
    let status = run(fd as usize);
    unsafe { compat_int80(CLOSE, fd as usize, 0, 0) };
    if status == 0 {
        unsafe { compat_int80(WRITE, 1, SUCCESS.as_ptr().addr(), SUCCESS.len()) };
    }
    status
}

#[panic_handler]
fn panic(_: &PanicInfo<'_>) -> ! {
    unsafe { compat_int80(1, 5, 0, 0) };
    loop {
        core::hint::spin_loop();
    }
}
