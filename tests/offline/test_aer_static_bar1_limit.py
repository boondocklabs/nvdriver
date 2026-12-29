# SPDX-License-Identifier: MIT
"""Check static BAR1 visibility across PM and runtime transitions."""
import unittest
from native_bar1_fixture import run_bar1_case


class AerStaticBar1LimitTests(unittest.TestCase):
    def test_static_limit_preserved_on_pm_commit_and_zeroed_on_runtime_commit(self):
        run_bar1_case("aer_static_bar1_limit", r"""
fn main() {
    reset(11);
    let limit=||static_limit(ptr::dangling_mut());
    assert_eq!(limit(),Some(LIMIT));
    assert_eq!(static_limit(ptr::null_mut()),None);
    let old=pm_bar1_gen(GPU);
    assert_eq!(commit_pm_bar1_suspend_bounded(GPU,until(50)),0);
    assert_eq!(with_node(GPU,|n|n.static_bar1_end),Some(Some(LIMIT)));
    assert_eq!(limit(),Some(0));
    assert!(!runtime_userd_ready_pm_gen(GPU,old));
    assert_eq!(limit(),Some(0));
    assert!(runtime_userd_ready_pm_gen(GPU,pm_bar1_gen(GPU)));
    assert_eq!(limit(),Some(LIMIT));

    // A pre-existing gate belongs to a different transaction. A failed
    // drain may only roll back the gate this quiesce newly installed.
    for held in [false,true] {
        reset(12);
        state(|s|{s.held=held;s.quiesce_busy=true;});
        let mut seq=0;
        assert_eq!(quiesce_for_retirement(GPU,&mut seq),BUSY);
        assert_eq!(state(|s|s.rollback),u32::from(!held));
    }

    reset(12);
    let mut old=0;
    assert_eq!(quiesce_for_retirement(GPU,&mut old),0);
    let seq=commit_runtime_bar1(GPU);
    assert_ne!(seq,old);
    assert_eq!(state(|s|s.revokes),1);
    assert_eq!(limit(),Some(0));
    assert!(runtime_userd_ready_pm_gen(GPU,pm_bar1_gen(GPU)));
    assert_eq!(limit(),Some(0));
    rollback_runtime_bar1_seq(GPU,seq);
    assert_eq!(state(|s|(s.native,s.rollback)),(1,0));
    assert_eq!(limit(),Some(LIMIT));
    let seq=commit_runtime_bar1(GPU);
    with_node(GPU,|n|block(n,true));
    rollback_runtime_bar1_seq(GPU,seq);
    assert_eq!(limit(),Some(0));
    assert_eq!(state(|s|(s.native,s.rollback)),(1,0));
}
""")
