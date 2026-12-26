"""UVM procfs readers must never stall GPU registration or hold driver locks."""
import unittest
from pathlib import Path
from uvm_procfs_fixture import run_procfs


class DeferredRemoveTest(unittest.TestCase):
    def test_pagemap_exit_after_cleanup_without_driver_locks(self):
        workers = Path(__file__).resolve().parents[2] / "kernel-open/nvidia/uvm_workers.rs"
        body = workers.read_text().split("fn nv_rs_uvm_node_exit()", 1)[1].split("\n}", 1)[0]
        self.assertLess(body.index("nv_rs_uvm_node_cleanup()"), body.index("nv_rs_rm_api_unlock()"))
        unlocked = body.split("nv_rs_rm_api_unlock()", 1)[1].split("pagemap::reclaim(true)", 1)
        self.assertEqual(len(unlocked), 2)
        self.assertNotRegex(unlocked[0], r"(?:RmapiGuard|UvmGuard)::|nv_rs_rm_api_lock\(")

    def test_proc_remove_runs_without_driver_locks(self):
        run_procfs("""
    CHANGE_GEN.store(true, SeqCst);
    assert_eq!(register(0), 0);
    assert_eq!(LOOKUPS.load(SeqCst), 2);
    assert_eq!(register(1), 1);
    release(0);
    assert_eq!(count(0), 0);
    assert_eq!(REMOVED.load(SeqCst), 0);
    locked(|tree| {
        tree.remove(0); // The slot is already retiring.
        assert_eq!((tree.live, tree.dying), (2, 1));
    });
    for _ in 0..3 { assert_eq!(register(2), 0); }
    assert_eq!(count(0), 0);
    assert_eq!(locked(|tree| tree.deferred_from), 0);
    flush();
    assert_eq!(REMOVED.load(SeqCst), 3);
    assert_eq!((count(0), count(1)), (3, 1));
    assert_eq!(locked(|tree| tree.deferred_from), PARENT_SLOTS);
    for _ in 0..3 { release(2); }
    flush();
    assert_eq!(REMOVED.load(SeqCst), 6);
    release(1);
    assert!(locked(|tree| tree.root.is_null() && tree.retiring()));
    assert_eq!(register(3), 0);
    FOREIGN.store(true, SeqCst);
    flush();
    assert_eq!(REMOVED.load(SeqCst), 10);
    assert!(locked(|tree| tree.foreign && tree.root.is_null() && !tree.retiring()));
    FOREIGN.store(false, SeqCst);
    assert_eq!(register(3), 0);
    assert_eq!(count(0), 2);
    release(3);
    release(3);
    // A partial failure schedules only later GPUs, never the failed GPU.
    assert_eq!(register(4), 0);
    assert_eq!(register(5), 1);
    FAIL_LINKS.store(1, SeqCst);
    flush();
    assert_eq!(locked(|t| (t.live, t.retiring(), t.deferred_from)), (2, false, PARENT_SLOTS));
    assert_eq!((count(0), count(1)), (0, 1));
    release(4);
    release(5);
    assert_eq!(register(6), 0);
    assert_eq!(register(7), 1);
    FAIL_LINKS.store(100, SeqCst);
    flush();
    assert_eq!(FAIL_LINKS.load(SeqCst), 98);
    assert!(locked(|t| t.root.is_null() && !t.retiring() && !t.publication_due()));
""")

    def test_register_gpu_ioctl_does_not_wait_for_a_held_removal(self):
        run_procfs("""
    assert_eq!(register(1), 0);
    release(1);
    HOLD.store(true, SeqCst);
    let worker = std::thread::spawn(flush);
    BARRIER.wait(); // Worker blocked inside proc_remove on a simulated reader.
    let before = MADE.load(SeqCst);
    assert_eq!(register(2), 0);
    assert_eq!(MADE.load(SeqCst), before);
    assert_eq!(locked(|tree| tree.deferred_from), 0);
    assert_eq!(unsafe { INFO[0].uuid }, [1; 16]);
    assert_eq!(count(0), 0);
    BARRIER.wait();
    worker.join().unwrap();
    assert_eq!(locked(|t| (t.live, t.retiring(), t.deferred_from)), (1, false, PARENT_SLOTS));
    assert_eq!(unsafe { INFO[0].uuid }, [2; 16]);
    assert_eq!(count(0), 1);
""")


if __name__ == "__main__":
    unittest.main()
