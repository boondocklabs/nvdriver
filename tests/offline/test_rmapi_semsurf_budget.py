"""Exercise the production Rust semaphore-surface credit table with fake RM files."""
import unittest
from native_fixture import KERNEL, run_rust_case

FIXTURE = r"""
use core::sync::atomic::{AtomicUsize, Ordering};
struct NodeLock;
#[derive(Default)]
struct FileContext {
    semsurf_ready: AtomicUsize,
    wakes: AtomicUsize,
}
unsafe fn wake_rmapi_file(file: *mut FileContext) {
    unsafe { (*file).wakes.fetch_add(1, Ordering::Relaxed); }
}
mod rmapi_task_native {
    use core::sync::atomic::{AtomicU32, Ordering};
    pub static UID: AtomicU32 = AtomicU32::new(0);
    pub fn current_uid() -> u32 { UID.load(Ordering::Relaxed) }
}
#[path = "SOURCE"] mod queue;
fn main() {
    let mut guard = NodeLock;
    let lock = &mut guard;
    let mut files: [FileContext; 5] = core::array::from_fn(|_| FileContext::default());
    let owners = files.each_mut().map(|f| (f as *mut FileContext).expose_provenance() as u64);
    let reserve = |lock: &mut NodeLock, owner| unsafe { queue::reserve(lock, owner) };
    assert!(reserve(lock, 0).is_none());
    let mut unused = None;
    for i in 0..4 {
        rmapi_task_native::UID.store(i as u32, Ordering::Relaxed);
        for j in 0..128 {
            let ticket = reserve(lock, owners[i]).unwrap();
            if i == 0 && j == 0 {
                unused = Some(ticket);
            } else {
                queue::post(lock, ticket, j, u64::from(j) + 100, 0x21);
            }
        }
        assert!(reserve(lock, owners[4]).is_none()); // per UID
        rmapi_task_native::UID.store(9, Ordering::Relaxed);
        assert!(reserve(lock, owners[i]).is_none()); // per file
    }
    assert!(reserve(lock, owners[4]).is_none()); // global
    queue::release(lock, unused.unwrap());
    let ticket = reserve(lock, owners[4]).unwrap();
    queue::post(lock, ticket, 1, 1, 2);
    for (i, file) in files.iter_mut().enumerate() {
        let count = [127,128,128,128,1][i];
        assert_eq!(file.wakes.load(Ordering::Relaxed), count);
        assert_eq!(file.semsurf_ready.load(Ordering::Acquire), count);
        for j in 0..count {
            let handle = (j + usize::from(i == 0 || i == 4)) as u32;
            let status = if i == 4 {2} else {0x21};
            assert_eq!(queue::dequeue(lock, file), Some([handle, 0, status, 0]));
        }
        assert!(queue::dequeue(lock, file).is_none());
        assert_eq!(file.semsurf_ready.load(Ordering::Acquire), 0);
    }
    let file = &mut files[0];
    let reserve_here = |lock: &mut NodeLock| reserve(lock, owners[0]).unwrap();
    let stale = reserve_here(lock);
    let reused = reserve_here(lock);
    let other = reserve_here(lock);
    queue::post(lock, stale, 17, 1, 99);
    queue::post(lock, other, 18, 2, 99);
    queue::purge(lock, owners[0], 1);
    queue::post(lock, reused, 17, 3, 100);
    queue::purge(lock, owners[0], 0);
    assert_eq!(file.semsurf_ready.load(Ordering::Acquire), 2);
    assert_eq!(queue::dequeue(lock, file), Some([18, 0, 99, 0]));
    assert_eq!(queue::dequeue(lock, file), Some([17, 0, 100, 0]));
    let revoked = reserve_here(lock);
    queue::close(lock, file);
    let replacement = reserve_here(lock);
    queue::post(lock, revoked, 17, 4, 101);
    assert!(queue::dequeue(lock, file).is_none());
    queue::post(lock, replacement, 17, 5, 102);
    assert_eq!(queue::dequeue(lock, file), Some([17, 0, 102, 0]));
}
"""


class RmapiSemsurfBudgetTests(unittest.TestCase):
    def test_semsurf_event_budget_fifo_and_purge(self):
        source = KERNEL / "nvidia/rmapi_semsurf.rs"
        run_rust_case(FIXTURE.replace("SOURCE", str(source)), "rmapi_semsurf_budget", cfg=("nv_rs_unified",))


if __name__ == "__main__":
    unittest.main()
