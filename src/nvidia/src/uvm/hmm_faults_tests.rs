//! Tests of `hmm_faults` (HMM H3b): the deferred pageable pages and the answers to the GPU's faults on them.
use super::hmm_faults::*;
use super::r620_service::Serviced;

const K: PageKey = PageKey {
    gpu: 0xd00,
    va_space: 0x1_2345_6000,
    page: 0x5500_0000_1000,
};

#[test]
fn a_fault_is_deferred_until_the_driver_answers() {
    let mut d = DeferredPages::EMPTY;
    assert_eq!(d.on_fault(K, false), Serviced::Deferred);
    assert!(d.has_queued());
    // the GPU faults again before the driver ran: still deferred, queued once
    assert_eq!(d.on_fault(K, false), Serviced::Deferred);
    assert_eq!(d.next_queued(), Some((K, false)));
    assert_eq!(d.next_queued(), None);
    assert_eq!(d.on_fault(K, false), Serviced::Deferred);
    d.resolved(K, false, true);
    assert_eq!(d.state(&K), Some(State::Mapped));
    // the next fault is replayed and the entry goes
    assert_eq!(d.on_fault(K, false), Serviced::Mapped);
    assert_eq!(d.state(&K), None);
}

#[test]
fn a_failed_page_is_cancelled_once() {
    let mut d = DeferredPages::EMPTY;
    assert_eq!(d.on_fault(K, true), Serviced::Deferred);
    assert_eq!(d.next_queued(), Some((K, true)));
    d.resolved(K, true, false);
    assert_eq!(d.on_fault(K, true), Serviced::NotManaged);
    // a later fault there is a new attempt
    assert_eq!(d.on_fault(K, true), Serviced::Deferred);
}

#[test]
fn a_write_after_a_read_is_resolved_again_for_the_write() {
    let mut d = DeferredPages::EMPTY;
    assert_eq!(d.on_fault(K, false), Serviced::Deferred);
    assert_eq!(d.next_queued(), Some((K, false)));
    // a write arrives while the read resolves: the read's result does not stand for it
    assert_eq!(d.on_fault(K, true), Serviced::Deferred);
    d.resolved(K, false, true);
    assert_eq!(d.state(&K), Some(State::Queued));
    assert_eq!(d.next_queued(), Some((K, true)));
    d.resolved(K, true, true);
    // and a write fault on a page mapped for a read only
    let r = PageKey {
        page: K.page + 0x1000,
        ..K
    };
    assert_eq!(d.on_fault(r, false), Serviced::Deferred);
    let _ = d.next_queued();
    d.resolved(r, false, true);
    assert_eq!(d.on_fault(r, true), Serviced::Deferred);
    assert_eq!(d.next_queued(), Some((r, true)));
    assert_eq!(d.on_fault(K, true), Serviced::Mapped);
}

#[test]
fn pages_of_a_gone_va_space_and_invalidated_pages_go() {
    let mut d = DeferredPages::EMPTY;
    let other = PageKey {
        va_space: 0x9_0000_0000,
        ..K
    };
    for k in [K, other] {
        assert_eq!(d.on_fault(k, false), Serviced::Deferred);
    }
    let (a, _) = d.next_queued().unwrap();
    d.forget_va_space(K.gpu, K.va_space);
    // its answer comes too late and is dropped
    d.resolved(a, false, true);
    assert_eq!(d.state(&K), None);
    assert_eq!(d.state(&other), Some(State::Queued));
    let _ = d.next_queued();
    d.resolved(other, false, true);
    d.invalidated(other);
    assert_eq!(d.on_fault(other, false), Serviced::Deferred);
}

#[test]
fn a_full_table_still_defers() {
    let mut d = DeferredPages::EMPTY;
    for i in 0..DEFERRED_PAGES as u64 {
        let k = PageKey { page: i << 12, ..K };
        assert_eq!(d.on_fault(k, false), Serviced::Deferred);
    }
    let late = PageKey {
        page: 0x7fff_f000,
        ..K
    };
    assert_eq!(d.on_fault(late, false), Serviced::Deferred);
    assert_eq!(d.state(&late), None);
}

#[test]
fn a_page_the_driver_could_not_finish_is_queued_again() {
    let mut d = DeferredPages::EMPTY;
    assert_eq!(d.on_fault(K, false), Serviced::Deferred);
    assert_eq!(d.next_queued(), Some((K, false)));
    d.requeue(K);
    assert_eq!(d.state(&K), Some(State::Queued));
    assert_eq!(d.next_queued(), Some((K, false)));
    // only a page being resolved goes back to the queue
    d.resolved(K, false, true);
    d.requeue(K);
    assert_eq!(d.state(&K), Some(State::Mapped));
    // a pass that ended without answering: all its pages are queued again
    let other = PageKey {
        page: K.page + 0x2000,
        ..K
    };
    assert_eq!(d.on_fault(other, true), Serviced::Deferred);
    assert_eq!(d.next_queued(), Some((other, true)));
    d.requeue_resolving();
    assert_eq!(d.state(&other), Some(State::Queued));
    assert_eq!(d.state(&K), Some(State::Mapped));
}

/// Every entry answered (mapped): a new page takes an answered entry's place instead of going unqueued.
#[test]
fn a_full_table_of_answered_pages_makes_room_for_a_new_one() {
    let mut pages = DeferredPages::EMPTY;
    let key = |page: u64| PageKey {
        gpu: 1,
        va_space: 2,
        page: page << 12,
    };
    for page in 0..DEFERRED_PAGES as u64 {
        assert_eq!(pages.on_fault(key(page), false), Serviced::Deferred);
        let (taken, _) = pages.next_queued().unwrap();
        pages.resolved(taken, false, true);
    }
    assert_eq!(pages.on_fault(key(1000), false), Serviced::Deferred);
    assert_eq!(pages.next_queued(), Some((key(1000), false)));
    // with every entry still queued, a new page is not queued
    let mut busy = DeferredPages::EMPTY;
    for page in 0..DEFERRED_PAGES as u64 {
        busy.on_fault(key(page), false);
    }
    assert_eq!(busy.on_fault(key(1000), false), Serviced::Deferred);
    assert_eq!(busy.state(&key(1000)), None);
}

#[test]
fn a_late_resolution_cannot_complete_a_successor_with_the_same_key() {
    let mut d = DeferredPages::EMPTY;
    d.on_fault(K, true);
    let old = d.take().unwrap();
    d.forget_va_space(K.gpu, K.va_space);
    d.on_fault(K, true);
    let next = d.take().unwrap();
    assert_eq!(old.slot(), next.slot());
    assert_ne!(old.generation(), next.generation());
    assert!(!d.finish(old, true));
    assert!(d.resolving(next));
    d.requeue_resolving();
    let retry = d.take().unwrap();
    assert!(!d.finish(next, false));
    assert!(d.finish(retry, true));
    assert_eq!(d.mapped(K), Some(retry));
}

#[test]
fn a_write_during_resolution_needs_another_attempt() {
    let mut d = DeferredPages::EMPTY;
    d.on_fault(K, false);
    let read = d.take().unwrap();
    d.on_fault(K, true);
    assert!(d.finish(read, true));
    assert_eq!(d.mapped(K), None);
    let write = d.take().unwrap();
    assert!(write.write());
    assert!(d.finish(write, true));
    assert_eq!(d.on_fault(K, true), Serviced::Mapped);
}

#[test]
fn contended_resolution_cannot_starve_other_pages() {
    let mut pages = DeferredPages::EMPTY;
    let other = PageKey {
        page: K.page + 4096,
        ..K
    };
    pages.on_fault(K, false);
    pages.on_fault(other, true);
    let old = pages.take().unwrap();
    assert_eq!(old.key(), K);
    pages.requeue_resolving();
    let next = pages.take().unwrap();
    assert_eq!(next.key(), other);
    assert!(pages.finish(next, true));
    let retry = pages.take().unwrap();
    assert_eq!(retry.key(), K);
    assert!(!pages.finish(old, true));
    assert!(pages.finish(retry, true));
}
