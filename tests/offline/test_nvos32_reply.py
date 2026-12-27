"""Exercise NVOS32 admission, output page identity and nofault copyout."""

import unittest

from native_fixture import KERNEL, run_rust_case


class DescriptorReply(unittest.TestCase):
    def test_reply_admission_precedes_dispatch(self):
        text = (KERNEL / "nvidia/rmapi_ioctl_native.rs").read_text()
        start = text.index("fn pin_descriptor(")
        pin = text.index("pin.status = rmapi_pins::nv_rs_rmapi_os_lock_user_pages(", start)
        admit = text.index("rmapi_pins::DescriptorReply::admit(", pin)
        dispatch_pin = text.index("pin_descriptor(req, top, control, desc_reply)", admit)
        lock = text.index("NodeLock::lock()?", dispatch_pin)
        self.assertLess(text.index("rmapi_pins::descriptor_status(", pin), admit)
        self.assertIn("os_desc_request(req.command, top.reply(), control)?", text[start:pin])
        self.assertLess(admit, lock)
        self.assertLess(lock, text.index("result = nv_rs_rmapi_execute(", lock))
        copy = text.index("let copied = reply.copy(top.reply());")
        self.assertIn("if !copied && created_id != 0", text[copy:text.index("rollback_descriptor(&top", copy)])
        self.assertIn("reply.created_id = pin.0.created_id;", text)
        self.assertIn("req.command, req.pointer, top.len, &mut pin.status,", text[admit:lock])
        self.assertIn("Some(PinnedDescriptor(pin))", text[admit:lock])
        self.assertIn("pin.token != 0 && !pin.taken", text)

    def test_copy_across_pages_and_partial_pin(self):
        text = (KERNEL / "nvidia/rmapi_pins.rs").read_text()
        start = text.index("pub(super) struct DescriptorReply")
        helpers = text[start:text.index("struct PinAttempt", start)]
        program = FIXTURE.replace("HELPERS", helpers.replace("pub(super)", "pub(crate)"))
        run_rust_case(program, "nvos32_reply_copy")


FIXTURE = r"""
use std::{ptr, ffi::c_void};
const PAGE_SIZE: usize = 4096;
const INVALID_ADDRESS: u32 = 0x1e;
const CROSS: u64 = (2 * PAGE_SIZE - 4) as u64;
const BLOCK: [u8; 0xb8] = [0x5a; 0xb8];

struct Task { mm: *mut u8 }
impl Task {
    fn current_raw() -> *mut Self {
        static mut TASK: Task = Task { mm: ptr::dangling_mut() };
        &raw mut TASK
    }
}
struct MapReadLock;
impl MapReadLock {
    fn lock(mm: *mut u8) -> Self {
        assert!(!mm.is_null());
        unsafe { assert!(!LOCKED); LOCKED = true; }
        Self
    }
}
impl Drop for MapReadLock {
    fn drop(&mut self) {
        unsafe { assert!(LOCKED); LOCKED = false; }
    }
}
static mut LOCKED: bool = false;
static mut AVAILABLE: isize = 2;
static mut PINS: usize = 0;
static mut CALLS: usize = 0;
static mut REMAP: isize = -1;
static mut DISCARD: bool = false;
static mut MEMORY: [u8; PAGE_SIZE * 2] = [0; PAGE_SIZE * 2];
static mut COPIES: usize = 0;

mod b {
    use super::*;
    pub const FOLL_WRITE: u32 = 1;
    #[allow(non_camel_case_types)]
    pub type page = u8;
    pub unsafe fn pin_user_pages(start:usize,count:usize,flags:u32,pages:*mut *mut page)->isize {
        unsafe {
            assert!(LOCKED && flags == FOLL_WRITE && start == PAGE_SIZE && count <= 2);
            CALLS += 1;
            let got = AVAILABLE.min(count as isize);
            for i in 0..got {
                pages.add(i as usize).write(ptr::without_provenance_mut(
                    if i == REMAP { 3 } else { 1 + i as usize }
                ));
                PINS += 1;
            }
            got
        }
    }
    pub unsafe fn unpin_user_pages(pages:*mut *mut page, count:usize) {
        unsafe {
            assert!(!LOCKED && !(*pages).is_null() && PINS >= count);
            PINS -= count;
        }
    }
    pub unsafe fn copy_to_user_nofault(dst:*mut c_void, src:*const c_void, n:usize)->isize {
        unsafe {
            assert!(LOCKED);
            if DISCARD { return -14; }
            let offset = dst.addr() - PAGE_SIZE;
            assert!(offset + n <= 2 * PAGE_SIZE);
            ptr::copy_nonoverlapping(src.cast::<u8>(), (&raw mut MEMORY).cast::<u8>().add(offset), n);
            COPIES += 1;
            0
        }
    }
}
HELPERS
fn pin(address:u64) -> DescriptorReply {
    let mut status = 0;
    let reply = DescriptorReply::admit(0x4a,address,BLOCK.len(),&mut status).unwrap();
    assert_eq!(status,0);
    assert_eq!(reply.created_id,0);
    reply
}

fn main() {
    unsafe {
        for (command,initial) in [(0x27,0), (0x4a,0x51)] {
            let mut status = initial;
            assert!(DescriptorReply::admit(command,CROSS,BLOCK.len(),&mut status).is_none());
            assert_eq!(status,initial);
            assert!(CALLS == 0);
        }
        for (address,size) in [(0,1),(u64::MAX,2),(CROSS,0),(CROSS,PAGE_SIZE+1)] {
            let mut status = 0;
            assert!(DescriptorReply::admit(0x4a,address,size,&mut status).is_none());
            assert!(status == INVALID_ADDRESS && CALLS == 0);
        }
        for count in -1..2 {
            AVAILABLE = count;
            let mut status = 0;
            assert!(DescriptorReply::admit(0x4a,CROSS,BLOCK.len(),&mut status).is_none());
            assert!(status == INVALID_ADDRESS && !LOCKED && PINS == 0);
        }
        AVAILABLE = 2;
        drop(pin(CROSS)); // interrupted before dispatch
        assert!(!LOCKED && PINS == 0);
        let reply = pin(CROSS);
        assert!(PINS == 2 && reply.copy(&BLOCK));
        assert!(PINS == 0 && !LOCKED);
        assert!(MEMORY[PAGE_SIZE-4..PAGE_SIZE-4+BLOCK.len()] == BLOCK);
        assert!(MEMORY[PAGE_SIZE-5] == 0 && MEMORY[PAGE_SIZE-4+BLOCK.len()] == 0);
        let reply = pin(PAGE_SIZE as u64);
        assert!(PINS == 1 && reply.copy(&BLOCK));
        assert!(MEMORY[..BLOCK.len()] == BLOCK && PINS == 0 && COPIES == 2);
        MEMORY = [0; PAGE_SIZE*2];
        for fault in -3..2 {
            let reply = pin(CROSS);
            match fault {
                -3 => DISCARD = true,
                -2 => AVAILABLE = -14,
                -1 => AVAILABLE = 1,
                i => REMAP = i,
            }
            assert!(!reply.copy(&BLOCK));
            assert!(PINS == 0 && !LOCKED && COPIES == 2);
            assert!(MEMORY[PAGE_SIZE-4] == 0 && MEMORY[PAGE_SIZE] == 0);
            AVAILABLE = 2;
            REMAP = -1;
            DISCARD = false;
        }
    }
}
"""


if __name__ == "__main__":
    unittest.main()
