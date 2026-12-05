// SPDX-License-Identifier: MIT

use super::*;
use crate::{
    host::{self, Failure, Zap},
    publish,
};

fn trigger(vma: &mut b::vm_area_struct, pgoff: usize) -> b::vm_fault_t {
    let mut data = b::vm_fault {
        __bindgen_anon_1: b::FaultInput {
            vma,
            address: 0x10000,
            pgoff,
        },
    };
    unsafe { (*vma.vm_ops).fault.unwrap()(&mut data) }
}

#[test]
fn forks_faults_revokes_and_releases_platform_mappings() {
    let mut map = b::address_space { id: 3 };
    let mut file = b::file {
        f_mapping: &mut map,
        refs: 1,
    };
    let mut first = b::vm_area_struct::default();
    let mut second = b::vm_area_struct::default();
    nv_rs_rmapi_platform_mappings_init();
    publish(true, 7);

    assert_eq!(
        unsafe { nv_rs_rmapi_platform_mmap(&mut file, &mut first, 0, 7, 0x17000000, 0x2000) },
        0
    );
    assert!(first.vm_pgoff >= 1 << 20);
    assert!(ptr::eq(first.vm_ops, &raw const OPS));
    let pgoff = first.vm_pgoff;
    assert_eq!(trigger(&mut first, pgoff + 1), b::NOPAGE);
    assert_eq!(trigger(&mut first, pgoff - 1), SIGBUS);
    assert_eq!(trigger(&mut first, pgoff + 2), SIGBUS);

    let mut fork = first;
    unsafe {
        (*fork.vm_ops).open.unwrap()(&mut fork);
        (*first.vm_ops).close.unwrap()(&mut first);
    }
    assert_eq!(trigger(&mut fork, pgoff), b::NOPAGE);
    host::with(|s| assert_eq!(s.pfns, [0x17001, 0x17000]));

    // Remove a device with both a faulted VMA and a newly published VMA.
    assert_eq!(
        unsafe { nv_rs_rmapi_platform_mmap(&mut file, &mut second, 0, 7, 0x17004000, 0x1000) },
        0
    );
    publish(false, 7);
    revoke(0, 7);
    assert_eq!(file.refs, 1);
    host::with(|s| {
        s.zaps.sort_by_key(|zap| zap.start);
        assert_eq!(
            s.zaps,
            [
                Zap {
                    map: 3,
                    start: (pgoff as u64 * PAGE) as i64,
                    len: 0x2000
                },
                Zap {
                    map: 3,
                    start: (second.vm_pgoff as u64 * PAGE) as i64,
                    len: 0x1000
                },
            ]
        );
    });
    revoke(0, 7);
    let second_pgoff = second.vm_pgoff;
    assert_eq!(trigger(&mut fork, pgoff), SIGBUS);
    assert_eq!(trigger(&mut second, second_pgoff), SIGBUS);
    host::with(|s| assert_eq!((s.zaps.len(), s.pfns.len()), (2, 2)));

    let mut bad = b::vm_area_struct::default();
    assert_eq!(
        unsafe { nv_rs_rmapi_platform_mmap(&mut file, &mut bad, 0, 7, 0x17000000, 0x1000) },
        -19
    );
    publish(true, 8);
    assert_eq!(
        unsafe { nv_rs_rmapi_platform_mmap(&mut file, &mut bad, 0, 7, 0x17000000, 0x1000) },
        -19
    );
    assert_eq!(
        unsafe { nv_rs_rmapi_platform_mmap(&mut file, &mut bad, 0, 8, 0x17000001, 0x1000) },
        -34
    );
    host::with(|s| s.fail = Failure::Alloc);
    assert_eq!(
        unsafe { nv_rs_rmapi_platform_mmap(&mut file, &mut bad, 0, 8, 0x17000000, 0x1000) },
        -12
    );
    host::with(|s| s.fail = Failure::None);
    unsafe {
        (*fork.vm_ops).close.unwrap()(&mut fork);
        (*second.vm_ops).close.unwrap()(&mut second);
    }
    assert!(lock_mappings().head.is_null());
    assert_eq!(host::with(|s| s.allocated), 0);

    // File release also drops an orphaned entry if mmap failed after the callback.
    let mut orphan_file = b::file {
        f_mapping: &mut map,
        refs: 1,
    };
    let mut orphan = b::vm_area_struct::default();
    assert_eq!(
        unsafe {
            nv_rs_rmapi_platform_mmap(&mut orphan_file, &mut orphan, 0, 8, 0x17008000, 0x1000)
        },
        0
    );
    assert_eq!(host::with(|s| s.allocated), 1);
    orphan_file.refs = 0;
    revoke(0, 8);
    assert_eq!(orphan_file.refs, 0);
    assert_eq!(host::with(|s| s.zaps.len()), 2);
    unsafe { release_file(&mut orphan_file) };
    assert!(lock_mappings().head.is_null());
    assert_eq!(host::with(|s| s.allocated), 0);
}
