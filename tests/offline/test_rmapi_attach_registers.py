"""Exercise the native attach snapshot against optional, missing and mandatory MMIO reads."""

import re
import unittest

from native_fixture import KERNEL, function, run_rust_case


class AttachRegisters(unittest.TestCase):
    def test_snapshot_only_publishes_complete_mandatory_reads(self):
        adapter = (KERNEL / "nvidia/rmapi_file.rs").read_text()
        node = (KERNEL.parent / "src/nvidia/src/rmapi/node.rs").read_text()
        count = re.search(r"const ATTACH_REGISTERS: \[u32; (\d+)\]", node)[1]
        constants = "\n".join(
            re.search(rf"const ATTACH_{name}: usize = \d+;", node)[0]
            for name in ("TEMPERATURE", "VGX_FUSE", "NVENC")
        )
        program = (
            f"const COUNT: usize = {count};\n" + constants + "\n"
            + function(node, "attach_register_optional") + "\n"
            + FIXTURE + "unsafe " + function(adapter, "read_attach_registers")
        )
        for cfg in ((), ("nv_rs_unified",)):
            with self.subTest(cfg=cfg):
                run_rust_case(program, f"rmapi_attach_registers {cfg}", cfg=cfg)


FIXTURE = r"""
use std::ffi::c_void;

const GPU: u32 = 3;
const TITAN_FUSE: usize = ATTACH_VGX_FUSE + 3;
struct GpuNode {
    read32: Option<fn(*mut c_void, u64, &mut u32) -> i32>,
    cookie: *mut c_void,
}
struct Snapshot {
    fail: &'static [usize],
    reads: usize,
    published: Option<[u32; COUNT]>,
}

fn nv_rs_rmapi_attach_register_count() -> u32 { COUNT as u32 }
fn nv_rs_rmapi_gpu_needs_registers(state: *mut Snapshot, minor: u32) -> bool {
    assert!(!state.is_null() && minor == GPU);
    true
}
fn nv_rs_rmapi_attach_register(state: *mut c_void, minor: u32, index: u32, optional: &mut bool) -> u32 {
    let index = index as usize;
    assert!(!state.is_null() && minor == GPU && index < COUNT && !*optional);
    *optional = attach_register_optional(index);
    // An inapplicable register must not cause an MMIO read.
    if index == TITAN_FUSE { u32::MAX } else { 0x20000 + index as u32 * 4 }
}
#[cfg(nv_rs_unified)]
mod rmapi_node {
    pub(super) use super::nv_rs_rmapi_attach_register;
}
unsafe fn nv_rs_rmapi_gpu_attach_registers(
    state: *mut Snapshot, minor: u32, values: *const u32, count: u32
) -> i32 {
    assert_eq!((minor, count as usize), (GPU, COUNT));
    // SAFETY: The read loop supplied COUNT initialized words and a live snapshot.
    unsafe {
        let words = values.cast::<[u32; COUNT]>().read();
        assert!((*state).published.replace(words).is_none());
    }
    0
}
fn word(index: usize) -> u32 { 0x5a00_0000 | index as u32 }
fn read32(cookie: *mut c_void, offset: u64, value: &mut u32) -> i32 {
    let index = ((offset - 0x20000) / 4) as usize;
    assert!(index < COUNT && index != TITAN_FUSE && offset % 4 == 0);
    // SAFETY: attach lends the snapshot to the synchronous callbacks.
    let snap = unsafe { &mut *cookie.cast::<Snapshot>() };
    snap.reads += 1;
    if snap.fail.contains(&index) {
        *value = 0xbadf5040; // Stale data may never reach the published snapshot.
        -34
    } else {
        *value = word(index);
        0
    }
}
fn attach(fail: &'static [usize]) -> Snapshot {
    let mut snap = Snapshot { fail, reads: 0, published: None };
    let cookie = (&raw mut snap).cast();
    let mut node = GpuNode { read32: Some(read32), cookie };
    // SAFETY: Both the node and its cookie remain live until the loop returns.
    unsafe { read_attach_registers(cookie, &mut node, GPU) };
    snap
}
fn main() {
    for failures in [&[][..], &[ATTACH_TEMPERATURE], &[ATTACH_VGX_FUSE], &[ATTACH_NVENC]] {
        let snap = attach(failures);
        assert_eq!(snap.reads, COUNT - 1);
        let expected = std::array::from_fn(|i| {
            if i == TITAN_FUSE || failures.contains(&i) { u32::MAX } else { word(i) }
        });
        assert_eq!(snap.published, Some(expected));
    }
    for (failures, reads) in [(&[0][..], 1), (&[ATTACH_VGX_FUSE-1], ATTACH_VGX_FUSE),
                              (&[ATTACH_TEMPERATURE, ATTACH_TEMPERATURE+1], ATTACH_TEMPERATURE+2)] {
        let snap = attach(failures);
        assert_eq!((snap.reads, snap.published), (reads, None));
    }
}
"""


if __name__ == "__main__":
    unittest.main()
