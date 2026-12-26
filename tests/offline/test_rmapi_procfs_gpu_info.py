# SPDX-License-Identifier: MIT
import unittest

from native_fixture import KERNEL, function, run_rust_case


class ProcfsGpuInfoTests(unittest.TestCase):
    def test_uuid_placeholder_before_first_open_and_real_uuid_after(self):
        src = (KERNEL / "nvidia/rmapi_proc_gpu.rs").read_text()
        self.assertIn("if let Some(uuid) = data.uuid()", src)
        self.assertIn("GPU-????????-????-????-????-????????????", src)
        run_rust_case("""
use std::ffi::c_void;
struct NodeLock;
impl NodeLock {
    fn uninterruptible() -> Self { Self }
    fn state(&self) -> *mut u8 { std::ptr::dangling_mut() }
}
unsafe fn nv_rs_rmapi_gpu_uuid(_: *mut c_void, id: u32, bytes: *mut u8) -> i32 {
    unsafe { bytes.write_bytes(0xab, 16) };
    id as i32
}
struct Snapshot { gpu_id:u32, present:bool }
impl Snapshot {
""" + function(src, "uuid", "    ") + """
}
fn main() {
    assert_eq!(Snapshot { gpu_id:0, present:true }.uuid(), None);
    assert_eq!(Snapshot { gpu_id:1, present:false }.uuid(), None);
    assert_eq!(Snapshot { gpu_id:1, present:true }.uuid(), Some([0xab;16]));
}
""", "rmapi_procfs_gpu_info")
