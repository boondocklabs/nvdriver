"""A stock UVM module must keep its procfs name, even when already loading."""
import unittest
from uvm_procfs_fixture import run_procfs


class StockUvmOwnerTest(unittest.TestCase):
    def test_stock_uvm_loading_before_the_notifier_keeps_the_path(self):
        run_procfs("""
    unsafe {
        b::MEMBER = &raw mut b::STOCK.mkobj.kobj;
        b::STOCK.mkobj.mod_ = &raw mut b::STOCK;
        b::STOCK.state = b::module_state_MODULE_STATE_COMING;
    }
    assert_eq!(register(1), 0);
    assert_eq!(MADE.load(SeqCst), 0);
    unsafe { b::STOCK.state = 0 }; // Live
    assert_eq!(register(1), 0);
    assert_eq!(MADE.load(SeqCst), 0);
    unsafe { b::STOCK.state = b::module_state_MODULE_STATE_GOING };
    assert_eq!(register(1), 0);
    assert_eq!(count(0), 3);
    for _ in 0..3 { release(1); }
    flush();
    // A kset member without a module is just built-in parameters.
    unsafe {
        b::STOCK.state = 0;
        b::STOCK.mkobj.mod_ = ptr::null_mut();
    }
    assert_eq!(register(2), 0);
    assert_eq!(count(0), 1);
    assert_eq!(REFS.load(SeqCst), 0);
    event(b::module_state_MODULE_STATE_COMING);
    assert_eq!(locked(|t| (t.live, t.retiring(), t.yielding)), (0, false, true));
    let before = MADE.load(SeqCst);
    assert_eq!(register(3), 1);
    assert_eq!(MADE.load(SeqCst), before);
    event(b::module_state_MODULE_STATE_GOING);
    assert_eq!(register(3), 1);
    assert_eq!((count(0), count(1)), (1, 2));
    unsafe {
        WATCHING = true;
        shutdown();
        assert!(!WATCHING);
    }
    assert!(!locked(|t| t.retiring()));
""")


if __name__ == "__main__":
    unittest.main()
