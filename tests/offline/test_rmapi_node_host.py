"""Host checks for the typed RM node, GPU lookup and fault queue."""
import unittest
from native_fixture import KERNEL, function, run_rust_case


class RmapiNodeHostTests(unittest.TestCase):
    def test_gpu_address_minor_round_trip(self):
        node = (KERNEL / "nvidia/rmapi_pci_node.rs").read_text()
        files = (KERNEL / "nvidia/rmapi_file.rs").read_text()
        address = node[node.index("struct Address {"):node.index("impl Address {")]
        run_rust_case(address + "impl Address {\n" + function(node, "id", "    ") + "}\n" +
                      function(files, "lookup_gpu") + """
const MAX_GPUS: usize = 32;
const ENODEV:i32 = -19;
struct NodeLock(*mut i32);
impl NodeLock { fn state(&self)->*mut i32 {self.0} }
unsafe fn nv_rs_rmapi_gpu_minor(state: *mut i32, domain:u32, bus:u8, slot:u8)->i32 {
    assert_eq!((domain,bus,slot), (0xabc,0x5d,0x1e));
    unsafe { *state }
}
fn main() {
    let address = Address{domain:0xabc,bus:0x5d,slot:0x1e,function:1};
    assert_eq!(address.function, 1);
    let id = address.id();
    assert_eq!(id, 0x0abc5d1e);
    let lock = NodeLock(core::ptr::null_mut());
    assert_eq!(lookup_gpu(&lock, id), Err(ENODEV));
    for mut minor in [-19, 0, 31, 32] {
        let lock = NodeLock(&mut minor);
        assert_eq!(lookup_gpu(&lock, id),
            if (0..32).contains(&minor) { Ok(minor as u32) } else { Err(ENODEV) });
    }
}
""", "rmapi_gpu_lookup")

    def test_pgraph_reservations_cancellation_and_diagnostic_overflow(self):
        source = (KERNEL / "nvidia/rmapi_pgraph_rc.rs").read_text()
        types = source[source.index("static GV100:"):source.index("static mut LOCK:")]
        queue = source[source.index("pub(crate) fn reserve("):source.index("/// The deferred worker")]
        run_rust_case("""
#![allow(dead_code)]
use std::sync::atomic::{AtomicU32, Ordering};
const MAX_GPUS:usize = 2;
static STATE:std::sync::Mutex<State> = std::sync::Mutex::new(State {
    queues: [const {Queue::EMPTY}; MAX_GPUS], epoch: 0, cursor: 0, live: true,
});
fn with_state<T>(f:impl FnOnce(&mut State)->T)->T { f(&mut STATE.lock().unwrap()) }
fn kick() {}
""" + types.replace("pub(super) fn publish_chip", "fn publish_chip") + queue + """
fn main() {
    let gpu=0x5d00;
    assert_eq!(reserve(0, true), 0);
    let epoch=reserve(gpu,true);
    assert_ne!(epoch, 0);
    for _ in 1..CAPACITY { assert_eq!(reserve(gpu, true), epoch); }
    assert_eq!(reserve(gpu,true), 0);
    assert!(with_state(State::next).is_none());
    release(gpu,epoch,1);
    assert!(with_state(State::next).unwrap().3);
    let fault=Fault { generation:1, xid:31, detail:0x1000, ..Fault::EMPTY };
    let other=Fault { detail:0x2000, ..fault };
    submit(gpu,0,fault);
    submit(gpu,0,Fault{restarts:2,..fault});
    submit(gpu,0,other);
    submit(gpu,0,Fault{xid:13,..other});
    let (_,_,request,_,diag,overflow,dropped)=with_state(State::next).unwrap();
    assert!(request.is_none() && dropped.is_none());
    assert_eq!(diag.unwrap().detail,0x1000);
    let (count,last)=overflow.unwrap();
    assert_eq!((count,last.xid,last.detail),(2,13,0x2000));
    submit(gpu,epoch,Fault{instance:7,..fault});
    submit(gpu,epoch,Fault{instance:7,..other});
    submit(gpu,epoch,Fault{instance:8,..other});
    assert_eq!(with_state(|s|s.queue(gpu,false).unwrap().count),3);
    let (_,_,request,_,_,_,_)=with_state(State::next).unwrap();
    assert_eq!(request.unwrap().fault.detail,0x1000);
    cancel_instance(gpu,7);
    with_state(|s| {
        let q=s.queue(gpu,false).unwrap();
        assert!(q.in_flight_stale);
        assert_eq!(q.count,1);
    });
    purge(gpu);
    assert!(with_state(State::next).is_none());
    let next=reserve(gpu,false);
    assert_ne!(next,epoch);
    submit(gpu,epoch,Fault{instance:8,..fault});
    assert!(with_state(State::next).is_none());
    release(gpu,next,1);
}
""", "rmapi_node_host")


if __name__ == "__main__":
    unittest.main()
