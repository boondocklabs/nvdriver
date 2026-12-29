// SPDX-License-Identifier: MIT
use std::cell::Cell;
use std::ffi::c_void;

const COPYOUT_ON_ERROR: u32 = 0x0073_1341;
const CONTROL: u32 = 0x2a;
const INVALID_ADDRESS: u8 = 0x1e;
const NOT_SUPPORTED: u8 = 0x56;

// The core suite checks the command flags. Here we inject both flag states
// and watch when the actual adapter samples the operation status.
mod rmapi_node {
    pub struct Node;
    impl Node {
        pub fn params_copy_out_for_block(command: u32, top: &[u8], params: &[u8], tail: bool) -> bool {
            assert_eq!(params.len(), 16);
            assert!(!tail);
            assert_eq!(command, super::CONTROL);
            top[28] == 0 || top[8..12] == super::COPYOUT_ON_ERROR.to_le_bytes()
        }
        pub fn nested_copy_out(top: &[u8]) -> bool {
            top[28] == 0
        }
    }
}

struct Buffer {
    data: *mut u8,
    len: usize,
    copies: Cell<u32>,
    fault: bool,
}

impl Buffer {
    fn reply(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.data, self.len) }
    }
    fn write(&self, _: u64) -> bool {
        self.copies.set(self.copies.get() + 1);
        !self.fault
    }
}

struct Request {
    command: u32,
}
struct Write {
    use_inline: bool,
    inline_data: [u8; 64],
    data: *const u8,
    address: u64,
    length: usize,
}

fn user(address: u64) -> *mut c_void {
    address as *mut c_void
}
mod b {
    pub fn copy_to_user(_: *mut super::c_void, _: *const super::c_void, len: usize) -> usize {
        len
    }
}

unsafe fn nv_rs_rmapi_copy_fault(_: u32, top: *mut u8, len: usize, out: bool) {
    assert!(out && len == 32);
    unsafe {
        if *top.add(28) == 0 {
            *top.add(28) = INVALID_ADDRESS;
        }
    }
}

fn run(method: u32, status: u8, nested_fault: bool, side_fault: bool) -> (u32, u32, u8, bool) {
    let mut header = [0u8; 32];
    header[28] = status;
    header[8..12].copy_from_slice(&method.to_le_bytes());
    let buf = |len, fault| Buffer {
        data: std::ptr::null_mut(),
        len,
        fault,
        copies: Cell::new(0),
    };
    let top = Buffer {
        data: header.as_mut_ptr(),
        ..buf(32, false)
    };
    let req = Request { command: CONTROL };
    let nested = buf(8, nested_fault);
    let mut payload = [0u8; 16];
    let params = Buffer { data: payload.as_mut_ptr(), ..buf(payload.len(), false) };
    let had_nonzero_tail = false;
    let (address, nested_out) = (0x2000, 0x1000);
    let writes = [Write {
        use_inline: true,
        inline_data: [0; 64],
        data: std::ptr::null(),
        address: 0x3000,
        length: 1,
    }];
    let write_count = u32::from(side_fault);
    unsafe {
        // IOCTL_TAIL
        (
            nested.copies.get(),
            params.copies.get(),
            header[28],
            reply_copied,
        )
    }
}

fn main() {
    let cmd = 0x0080_170d;
    assert_eq!(run(cmd, 0, true, false), (1, 1, INVALID_ADDRESS, false));
    assert_eq!(run(cmd, 0, false, true), (0, 1, INVALID_ADDRESS, false));
    assert_eq!(run(cmd, 0, false, false), (1, 1, 0, true));
    assert_eq!(
        run(cmd, NOT_SUPPORTED, false, false),
        (0, 0, NOT_SUPPORTED, true)
    );
    assert_eq!(
        run(COPYOUT_ON_ERROR, NOT_SUPPORTED, false, false),
        (0, 1, NOT_SUPPORTED, true)
    );
}
