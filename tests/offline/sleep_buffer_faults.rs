// SPDX-License-Identifier: MIT
// Host program sharing the mock Linux allocator with sleep_buffer_fixture.rs.
const PAGE: u64 = bindings::PAGE_SIZE as u64;

fn guards() {
    // SAFETY: the null lease is rejected before any PCI operation.
    assert!(matches!(
        unsafe { SleepBuffer::new(ptr::null_mut(), PAGE) },
        Err(-22)
    ));
    assert!(matches!(new(0), Err(-22)));
    assert!(matches!(new(u64::MAX), Err(-22)));
    for failure in 0..3 {
        state(|s| {
            s.refuse_get = failure == 0;
            s.missing = failure == 1;
            s.removed = failure == 2;
        });
        assert!(matches!(new(PAGE), Err(-19)));
        counts(0, 0);
    }
}

fn configure(order: u32, map_limit: u64, fail_at: usize) {
    state(|s| {
        *s = State {
            max_alloc: order,
            max_map: map_limit as usize,
            fail_at,
            ..State::default()
        };
    });
}

fn fallback() {
    configure(2, 2 * PAGE, 0);
    let req = (2 << 20) + 3 * PAGE + 7;
    let mut b = new(req).unwrap();
    let mut chunks = vec![];
    let mut start = 0;
    while let Some((dma, len)) = b.chunk(chunks.len()) {
        assert_ne!(dma, 0);
        assert!(len <= 2 * PAGE);
        chunks.push((dma, len as usize));
        for offset in (0..len).step_by(4096) {
            if start + offset + 4096 <= req {
                assert_eq!(
                    b.page(start + offset).unwrap().as_ptr().addr() as u64,
                    dma + offset
                );
            }
        }
        start += len;
    }
    assert_eq!(start, req.next_multiple_of(PAGE));
    assert!(chunks.len() > 1);
    assert!(b.page(1).is_err());
    assert!(b.page(req - 7).is_err());
    assert!(b.page(start).is_err());
    assert!(b.page(u64::MAX).is_err());
    b.fill(0x1234);
    assert_eq!(b.mismatches(0x1234), 0);
    assert_eq!(b.mismatches(0x5678), start / 8);
    b.page(0).unwrap()[0] ^= 1;
    b.page(req - 7 - 4096).unwrap()[1023] ^= 1;
    assert_eq!(b.mismatches(0x1234), 2);
    state(|s| s.sync_log.clear());
    for cpu in [false, true] {
        b.sync(cpu);
        let log = state(|s| std::mem::take(&mut s.sync_log));
        assert!(log
            .into_iter()
            .eq(chunks.iter().map(|&(dma, len)| (dma, len, cpu))));
    }
    drop(b);
    counts(0, 0);
}

fn failures() {
    for order in [0, 1] {
        let bytes = (2 + u64::from(order)) * PAGE;
        configure(order, PAGE << order, 0);
        drop(new(bytes).unwrap());
        counts(0, 0);
        let calls = state(|s| s.calls);
        assert!(calls >= 6);
        for at in 1..=calls {
            configure(order, PAGE << order, at);
            match new(bytes) {
                Ok(b) => {
                    // Only the higher-order page allocation and DMA map can retry.
                    assert_eq!(order, 1);
                    assert!(matches!(at, 3 | 4));
                    assert_eq!(b.chunk(2).unwrap().1, PAGE);
                }
                Err(e) => assert_eq!(e, -12),
            }
            counts(0, 0);
        }
    }
}

fn isolation() {
    configure(0, PAGE, 0);
    let mut expected = vec![];
    for gpu in [100, 200, 100, 200] {
        let b = new(PAGE).unwrap();
        if gpu == 100 {
            expected.insert(0, b.chunk(0).unwrap().0);
        }
        b.abandon(gpu);
    }
    counts(4, 4);
    after_gsp_stop(100);
    state(|s| assert_eq!(s.unmapped, expected));
    counts(2, 2);
    abandon_pci(200);
    state(|s| assert_eq!(s.retained.len(), 2));
    counts(2, 0);
    retained_native::reset();
    counts(0, 0);
}

fn concurrent_release() {
    // Each thread has its own device mocks but uses the same abandoned list.
    let start = std::sync::Barrier::new(4);
    std::thread::scope(|scope| {
        for gpu in 1000..1004 {
            let start = &start;
            scope.spawn(move || {
                configure(1, PAGE * 2, 0);
                start.wait();
                for i in 0..150 {
                    new(2 * PAGE).unwrap().abandon(gpu);
                    new(PAGE).unwrap().abandon(gpu);
                    if i % 3 == 0 {
                        abandon_pci(gpu);
                    } else {
                        after_gsp_stop(gpu);
                    }
                }
                counts(100, 0);
                retained_native::reset();
                counts(0, 0);
            });
        }
    });
}

fn main() {
    guards();
    fallback();
    failures();
    isolation();
    concurrent_release();
}
