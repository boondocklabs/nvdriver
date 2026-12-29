# SPDX-License-Identifier: MIT
"""Runtime restore retries must yield both locks and obey generation changes."""
import unittest
from native_bar1_fixture import run_bar1_case


class AerRuntimeRestoreRetryTests(unittest.TestCase):
    def test_restore_runtime_bar1_seq_yields_locks_on_ebusy_and_stops_on_seq_bump(self):
        run_bar1_case("aer_runtime_restore_retry", r"""
fn main() {
    CALLBACK.set(Some(|gpu,op,deadline|{
        assert_eq!(gpu,GPU);
        assert_eq!(op,Operation::RestoreRuntime as u32);
        assert!(!LOCKED.load(Ordering::SeqCst));
        let d=deadline.unwrap();
        assert!(d>now());
        state(|s|{
            s.calls+=1;
            if s.calls<=s.busy {s.tick=d;Err(BUSY)} else {Ok(())}
        })
    }));
    reset(5);
    state(|s|s.busy=2);
    restore_runtime_bar1_seq(GPU,5);
    state(|s|assert_eq!((s.calls,s.sleeps,s.native,s.puts),(3,2,1,1)));

    reset(6);
    state(|s|{s.busy=3;s.bump=true;});
    restore_runtime_bar1_seq(GPU,6);
    state(|s|assert_eq!((s.calls,s.sleeps,s.native),(1,1,0)));

    // The notifier lock stays busy through an entire 50 ms slice.
    reset(7);
    state(|s|s.contention=53);
    restore_runtime_bar1_seq(GPU,7);
    state(|s|assert_eq!((s.sleeps,s.calls,s.native),(53,1,1)));
    reset(8);
    state(|s|{s.contention=50;s.bump=true;});
    restore_runtime_bar1_seq(GPU,8);
    state(|s|assert_eq!((s.calls,s.native),(0,0)));

    CALLBACK.set(None);
    reset(9);
    restore_runtime_bar1_seq(GPU,9);
    state(|s|assert_eq!((s.calls,s.native,s.puts),(0,1,1)));
    reset(10);
    restore_runtime_bar1_seq(GPU,9);
    state(|s|assert_eq!(s.native,0));

    reset(11);
    state(|s|s.refuse=2);
    restore_runtime_bar1_seq(GPU,11);
    state(|s|assert_eq!((s.native,s.sleeps),(3,2)));
    reset(12);
    state(|s|{s.refuse=5;s.bump=true;});
    restore_runtime_bar1_seq(GPU,12);
    state(|s|assert_eq!((s.native,s.sleeps),(1,1)));
}
""")
