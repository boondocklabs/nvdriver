// SPDX-License-Identifier: MIT

//! Resolve the RM device and subdevice pair before allocating 0x0080.

use core::sync::atomic::{AtomicU32, Ordering};
use kernel::bindings as b;
use super::{kms_rm_alloc_root, kms_rm_control, kms_rm_free};

const NO_DATA: i32 = -(b::ENODATA as i32);
const NO_MATCH: i32 = -(b::ENOENT as i32);
const IO_ERROR: i32 = -(b::EIO as i32);
const INVALID_RESPONSE: i32 = -(b::EPROTO as i32);
const GET_ID_INFO_V2: u32 = 0x0000_0205;
const MAX_GPUS: u32 = 32;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Instance {
    pub(crate) device: u32,
    pub(crate) subdevice: u32,
}

pub(crate) fn query(client: u32, gpu: u32) -> Result<Instance, i32> {
    if client == 0 {
        return Err(NO_DATA);
    }
    let mut words = [0u32; 8];
    words[0] = gpu;
    // SAFETY: The synchronous RM query takes a 32-byte in/out packet.
    let rc = unsafe { kms_rm_control(client, client, GET_ID_INFO_V2, words.as_mut_ptr().cast(), 32) };
    if rc != 0 {
        return Err(NO_DATA);
    }
    if words[2] >= MAX_GPUS {
        return Err(INVALID_RESPONSE);
    }
    Ok(Instance { device: words[2], subdevice: words[3] })
}

// FILES_LOCK serializes discovery. A failed temporary root FREE must
// not leak one new RM client per ALLOC_DEVICE retry. Reclaim the last one
// first and try again at module exit after the device files are gone.
static RETAINED: AtomicU32 = AtomicU32::new(0);

pub(crate) fn retire_probe() -> bool {
    let client = RETAINED.load(Ordering::Acquire);
    if client == 0 {
        return true;
    }
    for _ in 0..8 {
        // SAFETY: No display ever owned this temporary enumeration root.
        if unsafe { kms_rm_free(client, 0, client) } {
            RETAINED.store(0, Ordering::Release);
            return true;
        }
        // SAFETY: Both discovery and teardown run in sleepable context.
        unsafe { b::msleep(1) };
    }
    false
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Candidate {
    pub(crate) gpu: u32,
    pub(crate) allow_offline: bool,
}

impl Candidate {
    pub(crate) fn verified(self, requested: u32, open: bool, client: u32, pinned: Option<u32>) -> bool {
        if !open && client == 0 {
            return self.allow_offline;
        }
        open && client != 0 && pinned == Some(requested)
    }
}

pub(crate) fn discover(gpus: &[u32], requested: u32) -> Result<Candidate, i32> {
    if gpus.is_empty() {
        return Err(NO_DATA);
    }
    if !retire_probe() {
        return Err(IO_ERROR);
    }
    let mut client = 0;
    // SAFETY: The local slot is valid until the synchronous allocation returns.
    if unsafe { kms_rm_alloc_root(&mut client) } != 0 || client == 0 {
        return Err(IO_ERROR);
    }
    let mut answer = Err(NO_DATA);
    for &gpu in gpus {
        match query(client, gpu) {
            Ok(instance) if instance.device == requested => {
                answer = Ok(Candidate { gpu, allow_offline: false });
                break;
            }
            Ok(_) => answer = Err(NO_MATCH),
            Err(NO_DATA) => continue,
            Err(error) => {
                answer = Err(error);
                break;
            }
        }
    }
    RETAINED.store(client, Ordering::Release);
    retire_probe();
    // SD-242 applies only to one offline device with no RM answers.
    if answer == Err(NO_DATA) && requested == 0 && gpus.len() == 1 {
        return Ok(Candidate { gpu: gpus[0], allow_offline: true });
    }
    answer
}
