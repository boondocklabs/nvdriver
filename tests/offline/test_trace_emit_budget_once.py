"""Timeout diagnostics send the same immutable millisecond budget to both sinks."""
import unittest

from native_fixture import KERNEL, function, run_rust


class TraceEmitBudgetOnceTests(unittest.TestCase):
    def test_timeout_trace_budget(self):
        source = (KERNEL / "nvidia-drm/drm_fence_native.rs").read_text()
        producer = (KERNEL / "nvidia/trace_native.rs").read_text()
        run_rust(r'''
#![allow(unused_unsafe)]
extern crate self as kernel;
const ETIMEDOUT:i32=-110;
struct Base { context:u64,seqno:u64 }
struct Fence { base:Base,sem_index:u64,wait_value:u64,timeout_ms:u32 }
enum Sem {FenceTimeout}
enum Failure {ForceComplete}
static CALLS:std::sync::Mutex<Vec<u32>>=std::sync::Mutex::new(Vec::new());
macro_rules! pr_warn {
    ($fmt:literal,$ctx:expr,$seq:expr,$ms:expr,$idx:expr,$value:expr,$held:expr,) => {{
        let _ = ($ctx, $seq, $idx, $value, $held);
        CALLS.lock().unwrap().push($ms)
    }};
}
pub(crate) use pr_warn;
mod b {pub fn __printk_ratelimit(_: *const i8)->i32{1}}
mod trace {
    use super::*;
    pub fn semsurf(_:Sem,_:u64,_:u64,_:u64,_:u64,_:i32){}
    pub fn timeout(value:i64,ms:u32){nv_rs_trace_timeout(value,ms);}
}
fn nv_rs_trace_failure(_:Failure,value:i64,ms:u32){
    assert_eq!(value,-110); CALLS.lock().unwrap().push(ms);
}
''' + function(producer, "nv_rs_trace_timeout") + "unsafe " + function(source, "report_timeout") + '''
fn main(){
    let mut count=0;
    let mut f=Fence{base:Base{context:1,seqno:2},sem_index:3,wait_value:4,timeout_ms:{count+=1;500+count}};
    for sample in [Ok(42),Err(-5)] {unsafe{report_timeout(&mut f,sample)};}
    assert_eq!(count,1);
    assert_eq!(*CALLS.lock().unwrap(),[501,501,501,501]);
}
''')


if __name__ == "__main__":
    unittest.main()
