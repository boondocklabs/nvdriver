"""Check scheduling flags, delay dispatch and thread snapshots with mock CPUs."""
import unittest

from native_fixture import KERNEL, function, run_rust


class SchedulingAndThreadAdapterHostTests(unittest.TestCase):
    def test_scheduling_and_thread_adapters(self):
        native = (KERNEL / "nvidia/scheduling_native.rs").read_text()
        thread = (KERNEL / "nvidia/thread_native.rs").read_text()
        routines = "\n".join(function(native, name) for name in (
            "nv_rs_os_context", "nv_rs_os_busy_ms", "busy_us", "nv_rs_os_busy_us",
            "nv_rs_os_schedule_tick", "nv_rs_os_illegal_yield"))
        run_rust(r'''
#![allow(unused_unsafe)]
use core::{ptr,sync::atomic::{AtomicU32,Ordering::*}};
const HARDIRQ_MASK:u32=0xf0000;
const NMI_MASK:u32=0x100000;
const SOFTIRQ_MASK:u32=0xff00;
static COUNT:AtomicU32=AtomicU32::new(0);
static DISABLED:AtomicU32=AtomicU32::new(0);
static PIN:AtomicU32=AtomicU32::new(0);
fn preempt_count()->u32{COUNT.load(Relaxed)}
fn irqs_disabled()->bool{DISABLED.load(Relaxed)!=0}
static TOKEN: u8 = 0;
struct Task;
impl Task {
    fn current()->Self{Self}
    fn current_raw()->*const u8 { &raw const TOKEN }
    fn pid(&self)->i32{assert_eq!(PIN.load(Relaxed),1);123}
}
mod cpu {
    pub struct CpuId;
    impl CpuId {
        pub fn current()->Self{Self}
        pub fn as_u32(&self)->u32{7}
    }
    pub fn nr_cpu_ids()->u32{32}
}
mod bindings {
    use super::*;
    pub const EINVAL:u32=22;
    pub static DELAYS:std::sync::Mutex<Vec<u32>>=std::sync::Mutex::new(Vec::new());
    pub fn __udelay(us:u32){DELAYS.lock().unwrap().push(us)}
    pub fn schedule_timeout_interruptible(n:i32){assert_eq!(n,1);DELAYS.lock().unwrap().push(1)}
    pub fn _printk(_: *const i8){DELAYS.lock().unwrap().push(0)}
    pub fn migrate_disable(){assert_eq!(PIN.swap(1,Relaxed),0)}
    pub fn migrate_enable(){assert_eq!(PIN.swap(0,Relaxed),1)}
}
''' + routines + thread[thread.index("#[repr(C)]"):thread.index('#[no_mangle]')]
                 + "unsafe " + function(thread, "nv_rs_thread_current")
                 + function(thread, "nv_rs_thread_cpu_id_limit") + '''
fn main(){
    assert_eq!(current_thread_token(), (&raw const TOKEN).addr() as u64);
    assert_eq!(nv_rs_thread_cpu_id_limit(),32);
    assert_eq!(unsafe{nv_rs_thread_current(ptr::null_mut())},-22);
    for (count,disabled,context) in [(0,0,0),(0,1,4),(1,0,8),(0x100,0,10),(0x10000,0,11),(0x100000,1,14)] {
        COUNT.store(count,Relaxed);DISABLED.store(disabled,Relaxed);
        assert_eq!(nv_rs_os_context(),context);
        let mut t=ThreadContext::default();
        assert_eq!(unsafe{nv_rs_thread_current(&mut t)},0);
        let irq=context&2!=0;
        assert_eq!((t.cpu,t.thread_id,t.in_interrupt),(7,if irq{0}else{123},u32::from(irq)));
        assert_eq!(PIN.load(Relaxed),0);
    }
    nv_rs_os_busy_ms(0);nv_rs_os_busy_ms(2);nv_rs_os_busy_us(37);
    nv_rs_os_schedule_tick();nv_rs_os_illegal_yield();
    assert_eq!(*bindings::DELAYS.lock().unwrap(),[1000,1000,37,1,0]);
}
''')


if __name__ == "__main__":
    unittest.main()
