# SPDX-License-Identifier: MIT
"""Exercise the Rust HSHUB requester with controlled worker completion order."""
import unittest

from native_fixture import KERNEL, function, run_rust_case


FIXTURE = r"""
use std::{cell::UnsafeCell, ptr, sync::{atomic::{AtomicBool, AtomicUsize, Ordering}, Mutex, OnceLock}};
const EIO: i32 = -5;
const ENODEV: i32 = -19;
const EINPROGRESS: i32 = -115;
const ETIMEDOUT: i32 = -110;
mod pci_adapter_native { pub struct Lease; }

#[derive(Default)]
struct Completion {done: u32}
#[derive(Default)]
struct Handle<T>(UnsafeCell<T>);
impl<T> Handle<T> {fn get(&self) -> *mut T {self.0.get()}}
// SAFETY: the requester mutex serializes completion access in this fixture.
unsafe impl<T:Send> Sync for Handle<T> {}
struct MutexGuard;
impl MutexGuard {
    fn lock<'a>(raw:*mut Mutex<()>) -> std::sync::MutexGuard<'a,()> {
        // SAFETY: the requester lock is allocated in the static owner.
        unsafe {&*raw}.lock().unwrap()
    }
}
#[derive(Default)]
struct Wait;
impl Wait { fn wake(&self, _: i32) {} }
#[derive(Default)]
struct Owner {runtime: Runtime}
#[derive(Default)]
struct Runtime {
    parked: AtomicBool,
    stop_requested: AtomicBool,
    hshub_request_lock: Handle<Mutex<()>>,
    hshub_done: Handle<Completion>,
    hshub: Mutex<HshubState>,
    wait: Wait,
    step: AtomicUsize,
}
impl Runtime {
    fn with_hshub<T>(&self, op: impl FnOnce(&mut HshubState)->T) -> T {
        op(&mut self.hshub.lock().unwrap())
    }
}
fn owner()-> &'static Owner {
    static OWNER: OnceLock<Owner> = OnceLock::new();
    OWNER.get_or_init(Owner::default)
}
fn find_owner(_: *mut ()) -> *const Owner {owner()}
fn timeout(ms:u32)->u32 {ms}
mod bindings {
    use super::*;
    pub unsafe fn wait_for_completion_timeout(done:*mut Completion, ms:u32)->u32 {
        assert_eq!(ms, 5000);
        let runtime = &owner().runtime;
        // SAFETY: the requester owns the mock completion while executing this callback.
        assert_eq!(unsafe {(*done).done}, 0);
        // SAFETY: the module-lifetime lock is pinned in the static owner.
        assert!(unsafe {&*runtime.hshub_request_lock.get()}.try_lock().is_err());
        let step = runtime.step.fetch_add(1,Ordering::SeqCst);
        runtime.with_hshub(|s| match step {
            0 => 0, // No claim, so timeout must leave the words queued.
            1 => {assert!(s.claim()); assert_eq!(s.active,[2;4]); 0},
            2 => 0, // Worker is still running after the second wait.
            3 => {
                assert_eq!(s.active,[2;4]);
                assert_eq!(s.queued,[3;4]);
                assert!(!s.claim());
                assert!(!s.finish(-5)); // Must not wake the new request.
                0
            }
            4 => {
                assert!(s.claim());
                assert_eq!(s.active,[3;4]);
                assert!(s.finish(-7));
                assert!(!s.finish(0));
                1
            }
            _ => {
                assert!(s.claim());
                let [id,b,c,d] = s.active;
                assert_eq!([b,c,d],[id;3]);
                assert!(s.finish(-(id as i32)));
                1
            }
        })
    }
}
fn request(id:u32)->Result<(),i32> {
    // SAFETY: find_owner always returns the pinned test owner.
    unsafe {request_hshub_update(ptr::dangling_mut(),[id;4])}
}
"""


class GpuOwnerHshubRaceTests(unittest.TestCase):
    def probe(self, main):
        source = (KERNEL / "nvidia/gpu_runtime_native.rs").read_text()
        state = source[source.index("#[derive(Default)]\nstruct HshubState"):
                       source.index("pub(super) struct Runtime")]
        program = FIXTURE + state + "unsafe " + function(source, "request_hshub_update")
        run_rust_case(program + main, "hshub_request")

    def test_timeouts_and_ordering_preserve_claimed_and_latest_words(self):
        self.probe("""
fn main(){
    let r = &owner().runtime;
    assert_eq!(request(1),Err(ENODEV));
    r.parked.store(true,Ordering::Release);
    assert_eq!(request(1),Err(ETIMEDOUT));
    r.with_hshub(|s| {assert_eq!(s.queued,[1;4]);assert_ne!(s.done,s.pending);});
    assert_eq!(request(2),Err(EINPROGRESS));
    assert_eq!(request(3),Err(-7));
    r.with_hshub(|s| assert_eq!(s.done,s.pending));
    r.stop_requested.store(true,Ordering::Release);
    assert_eq!(request(4),Err(ENODEV));
}
""")

    def test_concurrent_hshub_callers_serialized_without_clobber(self):
        self.probe("""
fn main(){
    let r = &owner().runtime;
    r.parked.store(true,Ordering::Release);
    r.step.store(5,Ordering::SeqCst);
    let start = std::sync::Barrier::new(4);
    std::thread::scope(|scope| {
        for id in 1..=4 {
            let start = &start;
            scope.spawn(move || {
                start.wait();
                for _ in 0..100 {assert_eq!(request(id),Err(-(id as i32)));}
            });
        }
    });
    r.with_hshub(|s| assert_eq!((s.done,s.pending),(400,400)));
}
""")
