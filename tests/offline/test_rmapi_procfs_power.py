# SPDX-License-Identifier: MIT
import unittest

from native_fixture import KERNEL, function, run_rust


class ProcfsPowerTest(unittest.TestCase):
    def test_native_governor_and_power_limit(self):
        src = (KERNEL / "nvidia/rmapi_proc_gpu.rs").read_text()
        show = function(src, "nv_rs_proc_gpu_power_show")
        shown = run_rust("""
use std::{ffi::{c_char, c_void, CStr}, sync::atomic::{AtomicI64, Ordering}};
struct GpuNode {
    idle_pstate_mode:AtomicI64, idle_pstate_transitions:AtomicI64,
    idle_pstate_total_secs:AtomicI64, power_cap_mw:AtomicI64,
}
mod b {
    use super::*;
    #[allow(non_camel_case_types)]
    pub struct seq_file { pub private:*mut c_void }
    unsafe extern "C" { pub fn printf(fmt:*const c_char, ...) -> i32; }
}
fn text(s:&CStr) -> *const c_char { s.as_ptr() }
unsafe fn __seq_puts(_: *mut b::seq_file, s:*const c_char) { unsafe { b::printf(c"%s".as_ptr(), s) }; }
static mut ENABLED: bool = false;
fn nv_rs_idle_pstate() -> bool { unsafe { ENABLED } }
fn main() {
    let mut file = b::seq_file { private:std::ptr::null_mut() };
    let mut gpu = GpuNode {
        idle_pstate_mode:1.into(), idle_pstate_transitions:7.into(),
        idle_pstate_total_secs:42.into(), power_cap_mw:35250.into(),
    };
    unsafe {
        nv_rs_proc_gpu_power_show(&mut file, std::ptr::null_mut());
        ENABLED = true;
        file.private = (&raw mut gpu).cast();
        nv_rs_proc_gpu_power_show(&mut file, std::ptr::null_mut());
        gpu.idle_pstate_mode.store(0, Ordering::Relaxed);
        nv_rs_proc_gpu_power_show(&mut file, std::ptr::null_mut());
    }
}
unsafe """ + show.replace("b::seq_printf(file, ", "b::printf("))
        expected = ""
        for governor, count, seconds, limit in [
            ("disabled", 0, 0, "Default"),
            ("low-power", 7, 42, "35.250 W (35250 mW)"),
            ("active", 7, 42, "35.250 W (35250 mW)"),
        ]:
            expected += (
                "Runtime D3 status:          Not supported\nVideo Memory:               Active\n"
                f"Idle P-State Governor:      {governor}\nIdle P-State Transitions:   {count}\n"
                f"Idle P-State Total Seconds: {seconds}\nPower Limit Override:       {limit}\n\n"
                "GPU Hardware Support:\n Video Memory Self Refresh: Supported\n"
                " Video Memory Off:          Supported\n"
            )
        self.assertEqual(shown, expected)
