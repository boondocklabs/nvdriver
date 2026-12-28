"""Compile the native per-GPU procfs callback and check its text and lock scope."""

import unittest
from native_fixture import KERNEL, function, run_rust_case


REPORT = """\
Total:              8388608 kB
Free:               3145728 kB
LargestFree:        1048576 kB
Movable:         {movable:>10} kB
MoveMaxRequest:     1048576 kB
"""
REASONS = """\
StaysRequested:        1024 kB
StaysPageKind:            0 kB
StaysCpuMapped:           0 kB
StaysOtherUser:           0 kB
StaysUnmapped:            0 kB
StaysMapping:             0 kB
StaysDriver:              0 kB
StaysSpaceShared:         0 kB
StaysTooLarge:            0 kB
StaysLibrary:             0 kB
StaysInUse:            7168 kB
"""


class GpuMemoryReport(unittest.TestCase):
    def test_lines(self):
        source = (KERNEL / "nvidia/rmapi_proc_gpu.rs").read_text()
        show = 'unsafe extern "C" ' + function(source, "memory_show")
        self.assertIn('text(c"memory"), 0o444, entry, memory_show', source)
        program = FIXTURE.replace("SHOW", show.replace('b::seq_printf(file, text(c"%-17s', 'b::reason(file, text(c"%-17s'))
        output = run_rust_case(program, "memory_report")
        full = REPORT.format(movable=5120)
        busy = full.replace("         5120 kB\nMove", "      unknown\nMove", 1)
        self.assertEqual(output, full + REASONS + busy + "# unavailable\n" * 2)


FIXTURE = r"""
#![allow(non_camel_case_types, unsafe_op_in_unsafe_fn)]
use core::ffi::{CStr, c_void};
use std::cell::Cell;
thread_local! {
    static LOCK: Cell<i32> = const { Cell::new(0) };
    static CASE: Cell<i32> = const { Cell::new(0) };
}
struct NodeLock;
impl NodeLock { fn uninterruptible() -> Self { assert_eq!(LOCK.replace(1), 0); Self } }
impl Drop for NodeLock { fn drop(&mut self) { assert_eq!(LOCK.replace(0), 1); } }
struct DeviceLock;
impl DeviceLock { fn lock() -> Self { assert_eq!(LOCK.replace(2), 1); Self } }
impl Drop for DeviceLock { fn drop(&mut self) { assert_eq!(LOCK.replace(1), 2); } }
struct GpuNode { gpu_id: u32, live: bool }
mod kernel { pub mod task {
    pub struct Task { pub tgid: i32 }
    impl Task { pub fn current_raw() -> *const Self { &Task { tgid: 77 } } }
} }
mod rmapi_node {
    pub struct Report {
        pub total:u64, pub free:u64, pub largest_free:u64, pub stay:[u64;12],pub stay_known:bool, pub move_max:u64
    }
    pub fn memory_report(gpu:u32, pid:u32) -> Option<Report> {
        assert_eq!((super::LOCK.get(), gpu, pid), (1, 0x100, 77));
        match super::CASE.get() {
            2 => panic!("queried a removed GPU"),
            3 => None,
            n => Some(Report { total:8<<30, free:3<<30, largest_free:1<<30,
                                stay_known:n==0, stay:[5<<20,1<<20,0,0,0,0,0,0,0,0,0,7<<20], move_max:1<<30 }),
        }
    }
}
fn text(s:&CStr) -> &CStr { s }
fn __seq_puts(_: *mut b::seq_file, s:&CStr) {
    assert_eq!(LOCK.get(), 0);
    print!("{}", s.to_str().unwrap());
}
mod b {
    pub struct seq_file { pub private: *mut super::c_void }
    pub fn reason(_: *mut seq_file, s:&super::CStr, label:&super::CStr, v:u64) {
        assert_eq!(super::LOCK.get(), 0);
        assert_eq!(s.to_bytes(), b"%-17s%10llu kB\n");
        println!("{:<17}{v:10} kB", label.to_str().unwrap());
    }
    pub fn seq_printf(_: *mut seq_file, s:&super::CStr, v:u64) {
        assert_eq!(super::LOCK.get(), 0);
        print!("{}", s.to_str().unwrap().replace("%10llu", &format!("{v:10}")));
    }
}
SHOW
fn main() {
    for n in 0..4 {
        CASE.set(n);
        let mut node = GpuNode { live:n != 2, gpu_id:0x100 };
        let mut file = b::seq_file { private: (&raw mut node).cast() };
        assert_eq!(unsafe { memory_show(&mut file, core::ptr::null_mut()) }, 0);
        assert_eq!(LOCK.get(), 0);
    }
}
"""

if __name__ == "__main__":
    unittest.main()
