"""Run the driver's PCI owner handoff and verify failure diagnostics and lease release."""

import unittest
from native_fixture import KERNEL, function, run_rust_case


class ProbeRefusalLogTests(unittest.TestCase):
    def test_a_refused_gpu_is_named_in_the_log(self):
        source = (KERNEL / "nvidia/pci_driver_native.rs").read_text()
        handoff = function(source, "create_owner", "    ")
        drop = function(source, "drop", "    ")
        program = (FIXTURE.replace("HANDOFF", handoff)
                   .replace("DROP_LEASE", drop)
                   .replace("STATUS", function(source, "status")))
        logs = run_rust_case(program, "probe_refusal_log").splitlines()
        self.assertEqual(len(logs), 2)
        for error, line in zip((-19, -12), logs):
            for part in ("10de:13bd", "10de:1160", "0x117000a2", f"error {error}"):
                self.assertIn(part, line)


FIXTURE = r"""
use core::{ffi::c_void, ptr};
use std::cell::Cell;
mod kernel { pub(crate) use std::print as pr_warn; }
struct ProbeInfo {
    vendor: u16, device: u16, subvendor: u16, subdevice: u16, boot0: u32,
}
struct ProbeLease(*mut c_void);
impl ProbeLease { HANDOFF }
impl Drop for ProbeLease { DROP_LEASE }
STATUS
thread_local! {
    static ERROR: Cell<i32> = const { Cell::new(0) };
    static REMOVED: Cell<bool> = const { Cell::new(false) };
    static RELEASED: Cell<i32> = const { Cell::new(0) };
}
unsafe fn nv_rs_gpu_owner_create(_: *mut c_void, _: &ProbeInfo, owner: &mut *mut u8) -> i32 {
    if ERROR.get() == 0 { *owner = ptr::dangling_mut(); }
    ERROR.get()
}
unsafe fn nv_rs_pci_mark_removed(_: *mut c_void) {
    assert!(!REMOVED.replace(true));
}
unsafe fn nv_rs_pci_put(_: *mut c_void) {
    assert!(REMOVED.replace(false));
    RELEASED.set(RELEASED.get() + 1);
}
fn main() {
    let info = ProbeInfo { vendor:0x10de, device:0x13bd, subvendor:0x10de,
                           subdevice:0x1160, boot0:0x117000a2 };
    let lease = ptr::dangling_mut();
    for (err, expected) in [(-19, 1), (-12, 2), (0, 2)] {
        ERROR.set(err);
        let result = ProbeLease(lease).create_owner(&info);
        if err == 0 { assert_eq!(result.unwrap().1, lease); }
        else { assert_eq!(result.unwrap_err(), err); }
        assert_eq!(RELEASED.get(), expected);
    }
}
"""

if __name__ == "__main__":
    unittest.main()
