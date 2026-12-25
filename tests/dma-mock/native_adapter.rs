// SPDX-License-Identifier: MIT

//! Exercise the real Rust DMA adapter with a host PCI/coherent allocation model.

use super::*;

const EINVAL: i32 = -22;
const ENODEV: i32 = -19;
const ENOMEM: i32 = -12;
const ERANGE: i32 = -34;
const EBUSY: i32 = -16;
const ENOSPC: i32 = -28;
const PAGE: u64 = 4096;

unsafe extern "C" {
    fn fixture_pci_create() -> *mut c_void;
    fn fixture_pci_close(pci: *mut c_void) -> i32;
    fn fixture_live_dma() -> u32;
    fn fixture_full_barriers() -> u32;
    fn fixture_dma_acquires() -> u32;
    fn fixture_dma_releases() -> u32;
    fn fixture_dma_bad_address(address: u64);
    fn fixture_dma_sequence(address: u64);
    fn fixture_fail_nth_dma(nth: u32);
    fn fixture_dma_remove_during_allocate(remove: bool);
    fn fixture_dma_fail_allocate(fail: bool);
    fn fixture_dma_set_removed(pci: *mut c_void, removed: bool);
    fn fixture_dma_ref_count(pci: *mut c_void) -> u32;
    fn fixture_dma_user_count(pci: *mut c_void) -> u32;
    fn fixture_set_dma_pending(pending: bool);
    fn fixture_dma_leak_reports() -> u32;
    fn fixture_dma_leak_count() -> u32;
    fn fixture_dma_alloc_calls() -> u32;
    fn fixture_dma_free_calls() -> u32;
}

unsafe fn open_context(pci: *mut c_void) -> *mut c_void {
    let mut ctx = ptr::null_mut();
    assert_eq!(unsafe { nv_rs_dma_context_create(pci, 40, &mut ctx) }, 0);
    assert!(!ctx.is_null());
    ctx
}

unsafe fn allocate_page(ctx: *mut c_void) -> Backing {
    let mut backing = core::mem::MaybeUninit::uninit();
    unsafe {
        assert_eq!(nv_rs_dma_allocate(ctx, PAGE, PAGE, backing.as_mut_ptr()), 0);
        backing.assume_init()
    }
}

unsafe fn platform_device(pci: *mut c_void) {
    use core::sync::atomic::{AtomicU32, Ordering};
    let mut mask = (1u64 << 40) - 1;
    let mut dev = bindings::device {
        dma_mask: &mut mask,
        coherent_dma_mask: mask,
        refs: AtomicU32::new(0),
    };
    let mut ctx = ptr::dangling_mut::<c_void>();
    let refs = |dev: &bindings::device| dev.refs.load(Ordering::Relaxed);
    unsafe {
        assert_eq!(nv_rs_dma_context_create_dev(&mut dev, 40, ptr::null_mut()), EINVAL);
        assert_eq!(nv_rs_dma_context_create_dev(ptr::null_mut(), 40, &mut ctx), ENODEV);
        assert!(ctx.is_null());
        for (bits, status) in [(0, EINVAL), (65, EINVAL), (41, ERANGE)] {
            assert_eq!(nv_rs_dma_context_create_dev(&mut dev, bits, &mut ctx), status);
            assert!(ctx.is_null());
            assert_eq!(refs(&dev), 0);
        }
        dev.coherent_dma_mask = (1u64 << 32) - 1;
        assert_eq!(nv_rs_dma_context_create_dev(&mut dev, 40, &mut ctx), ERANGE);
        dev.coherent_dma_mask = mask;
        dev.dma_mask = ptr::null_mut();
        assert_eq!(nv_rs_dma_context_create_dev(&mut dev, 40, &mut ctx), EINVAL);
        assert_eq!(refs(&dev), 0);
        dev.dma_mask = &mut mask;

        assert_eq!(nv_rs_dma_context_create_dev(&mut dev, 40, &mut ctx), 0);
        assert_eq!(refs(&dev), 1);
        fixture_dma_set_removed(pci, true);
        let backing = allocate_page(ctx);
        fixture_dma_set_removed(pci, false);
        assert_eq!(nv_rs_dma_context_close(ctx), EBUSY);
        assert_eq!(refs(&dev), 1);
        assert_eq!(nv_rs_dma_release(ctx, &backing), 0);
        assert_eq!(nv_rs_dma_context_close(ctx), 0);
        assert_eq!(refs(&dev), 0);

        assert_eq!(nv_rs_dma_context_create_dev(&mut dev, 32, &mut ctx), 0);
        let _ = allocate_page(ctx);
        let mut freed = 0;
        assert_eq!(nv_rs_dma_context_force_close(ctx, &mut freed), 0);
        assert_eq!(freed, 1);
        assert_eq!(refs(&dev), 0);
        assert_eq!((fixture_dma_ref_count(pci), fixture_dma_user_count(pci)), (1, 0));
    }
}

unsafe fn lease_negotiation(pci: *mut c_void) {
    unsafe {
        let first = open_context(pci);
        let mut invalid = ptr::dangling_mut::<c_void>();
        for (bits, error) in [(31, EINVAL), (65, EINVAL), (32, EBUSY)] {
            assert_eq!(nv_rs_dma_context_create(pci, bits, &mut invalid), error);
            assert!(invalid.is_null());
            assert_eq!(
                (fixture_dma_ref_count(pci), fixture_dma_user_count(pci)),
                (2, 1)
            );
        }
        let second = open_context(pci);
        assert_eq!(
            (fixture_dma_ref_count(pci), fixture_dma_user_count(pci)),
            (3, 2)
        );
        assert_eq!(nv_rs_dma_context_close(second), 0);
        assert_eq!(nv_rs_dma_context_close(first), 0);

        for bits in [32, 64] {
            let mut context = ptr::null_mut();
            assert_eq!(nv_rs_dma_context_create(pci, bits, &mut context), 0);
            let device = nv_rs_pci_device(pci).cast::<bindings::device>();
            let mask = u64::MAX >> (64 - bits);
            assert_eq!(*(*device).dma_mask, mask);
            assert_eq!((*device).coherent_dma_mask, mask);
            assert_eq!(nv_rs_dma_context_close(context), 0);
        }
    }
}

unsafe fn lifecycle(pci: *mut c_void) {
    // The context owns its PCI reference and releases it on successful close.
    unsafe {
        let ctx = open_context(pci);
        assert_eq!(
            (fixture_dma_ref_count(pci), fixture_dma_user_count(pci)),
            (2, 1)
        );
        let backing = allocate_page(ctx);
        assert_eq!(
            (backing.coherent, backing.reserved, backing.cpu_token),
            (1, 0, backing.token)
        );
        {
            let ctx = &*ctx.cast::<Context>();
            let mut locked = ctx.lock();
            let cpu = locked.slots()[0].cpu.cast::<u8>();
            assert!(core::slice::from_raw_parts(cpu, PAGE as usize)
                .iter()
                .all(|&byte| byte == 0));
        }

        let mut map = Mapping {
            token: 0,
            address: 0,
            bytes: 0,
        };
        assert_eq!(nv_rs_dma_context_close(ctx), EBUSY);
        assert_eq!(nv_rs_dma_flush_sysmem(ctx, &backing), EINVAL);
        assert_eq!(nv_rs_dma_map(ctx, &backing, &mut map), 0);
        assert_eq!(nv_rs_dma_flush_sysmem(ptr::null_mut(), &backing), EINVAL);
        assert_eq!(nv_rs_dma_flush_sysmem(ctx, &backing), 0);
        assert_eq!(fixture_full_barriers(), 1);
        assert_eq!(nv_rs_dma_map(ctx, &backing, &mut map), EBUSY);
        assert_eq!(nv_rs_dma_release(ctx, &backing), EBUSY);
        assert_eq!(nv_rs_dma_sync_device(ctx, &backing, &map, 0, PAGE), 0);
        assert_eq!(nv_rs_dma_sync_cpu(ctx, &backing, &map, PAGE - 1, 1), 0);
        assert_eq!((fixture_dma_releases(), fixture_dma_acquires()), (2, 1));
        assert_eq!(nv_rs_dma_sync_cpu(ctx, &backing, &map, PAGE - 1, 2), EINVAL);
        assert_eq!(
            nv_rs_dma_sync_device(ctx, &backing, &map, u64::MAX, 2),
            EINVAL
        );
        let forged = Backing {
            bytes: backing.bytes + 1,
            ..ptr::read(&backing)
        };
        assert_eq!(nv_rs_dma_flush_sysmem(ctx, &forged), EINVAL);
        assert_eq!(nv_rs_dma_release(ctx, &forged), EINVAL);
        assert_eq!(nv_rs_dma_unmap(ctx, &backing, &map), 0);
        assert_eq!(nv_rs_dma_flush_sysmem(ctx, &backing), EINVAL);
        assert_eq!(nv_rs_dma_unmap(ctx, &backing, &map), EINVAL);
        assert_eq!(nv_rs_dma_release(ctx, &backing), 0);
        assert_eq!(nv_rs_dma_release(ctx, &backing), EINVAL);
        assert_eq!(nv_rs_dma_context_close(ctx), 0);
        assert_eq!(
            (
                fixture_dma_ref_count(pci),
                fixture_dma_user_count(pci),
                fixture_live_dma()
            ),
            (1, 0, 0)
        );
    }
}

unsafe fn failures(pci: *mut c_void) {
    unsafe {
        let ctx = open_context(pci);
        let mut out = core::mem::MaybeUninit::uninit();
        let before = fixture_live_dma();
        assert_eq!(nv_rs_dma_allocate(ctx, 0, PAGE, out.as_mut_ptr()), EINVAL);
        assert_eq!(nv_rs_dma_allocate(ctx, PAGE, 3, out.as_mut_ptr()), EINVAL);
        fixture_dma_fail_allocate(true);
        assert_eq!(
            nv_rs_dma_allocate(ctx, PAGE, PAGE, out.as_mut_ptr()),
            ENOMEM
        );
        fixture_dma_fail_allocate(false);
        for (address, tries) in [(0xbacf_f000, 1), (0xbadf_e000, 3), (0xbae0_0000, 1),
                                 (0x1_badf_f000, 2), (0xbad0_0000, 257)] {
            fixture_dma_sequence(address);
            let calls = fixture_dma_alloc_calls();
            let backing = allocate_page(ctx);
            assert_eq!(fixture_dma_alloc_calls() - calls, tries);
            assert_eq!(fixture_live_dma(), before + 1);
            assert_eq!(nv_rs_dma_release(ctx, &backing), 0);
            assert_eq!(fixture_live_dma(), before);
        }
        fixture_dma_bad_address(0xbad0_0000);
        let calls = fixture_dma_alloc_calls();
        assert_eq!(nv_rs_dma_allocate(ctx, 65536, PAGE, out.as_mut_ptr()), ENOMEM);
        assert_eq!(fixture_dma_alloc_calls() - calls, 17);
        assert_eq!(fixture_live_dma(), before);
        fixture_dma_sequence(0xbadf_d000);
        fixture_fail_nth_dma(3);
        assert_eq!(nv_rs_dma_allocate(ctx, PAGE, PAGE, out.as_mut_ptr()), ENOMEM);
        fixture_fail_nth_dma(0);
        assert_eq!(fixture_live_dma(), before);
        fixture_dma_remove_during_allocate(true);
        assert_eq!(nv_rs_dma_allocate(ctx, PAGE, PAGE, out.as_mut_ptr()), ENODEV);
        fixture_dma_remove_during_allocate(false);
        fixture_dma_set_removed(pci, false);
        assert_eq!(fixture_live_dma(), before);
        for invalid in [1, 1 << 40] {
            fixture_dma_bad_address(invalid);
            assert_eq!(
                nv_rs_dma_allocate(ctx, PAGE, PAGE, out.as_mut_ptr()),
                ERANGE
            );
        }
        fixture_dma_bad_address(0);
        assert_eq!(fixture_live_dma(), before);
        fixture_dma_remove_during_allocate(true);
        assert_eq!(
            nv_rs_dma_allocate(ctx, PAGE, PAGE, out.as_mut_ptr()),
            ENODEV
        );
        assert_eq!(fixture_live_dma(), before);
        fixture_dma_remove_during_allocate(false);
        fixture_dma_set_removed(pci, false);
        let backing = allocate_page(ctx);
        fixture_dma_set_removed(pci, true);
        let mut map = core::mem::MaybeUninit::uninit();
        assert_eq!(nv_rs_dma_map(ctx, &backing, map.as_mut_ptr()), ENODEV);
        assert_eq!(
            nv_rs_dma_allocate(ctx, PAGE, PAGE, out.as_mut_ptr()),
            ENODEV
        );
        assert_eq!(nv_rs_dma_release(ctx, &backing), 0);
        assert_eq!(nv_rs_dma_context_close(ctx), 0);
        fixture_dma_set_removed(pci, false);
    }
}

unsafe fn copy_and_cross_context(pci: *mut c_void) {
    unsafe {
        let ctx = open_context(pci);
        let other = open_context(pci);
        let backing = allocate_page(ctx);
        let second = allocate_page(other);
        assert_ne!(backing.token, second.token);
        let mut map = core::mem::MaybeUninit::uninit();
        assert_eq!(nv_rs_dma_map(other, &backing, map.as_mut_ptr()), EINVAL);
        assert_eq!(nv_rs_dma_release(ctx, &second), EINVAL);
        assert_eq!(nv_rs_dma_flush_sysmem(ctx, &second), EINVAL);
        let input = [1_u8, 2, 3, 4];
        let mut output = [0xff_u8; 8];
        assert_eq!(
            nv_rs_dma_write(ctx, &backing, PAGE - 4, input.as_ptr().cast(), 4),
            0
        );
        assert_eq!(
            nv_rs_dma_read(
                ctx,
                &backing,
                PAGE - 4,
                output.as_mut_ptr().add(2).cast(),
                4
            ),
            0
        );
        assert_eq!(output, [0xff, 0xff, 1, 2, 3, 4, 0xff, 0xff]);
        assert_eq!(
            nv_rs_dma_write(ctx, &backing, PAGE - 3, input.as_ptr().cast(), 4),
            EINVAL
        );
        assert_eq!(
            nv_rs_dma_read(ctx, &backing, u64::MAX, output.as_mut_ptr().cast(), 2),
            EINVAL
        );
        assert_eq!(nv_rs_dma_read(ctx, &backing, 0, ptr::null_mut(), 1), EINVAL);
        assert_eq!(nv_rs_dma_write(ctx, &backing, PAGE, ptr::null(), 0), 0);
        assert_eq!(
            nv_rs_dma_read(ctx, &backing, PAGE + 1, ptr::null_mut(), 0),
            EINVAL
        );
        let forged = Backing {
            token: backing.token + 1,
            ..ptr::read(&backing)
        };
        assert_eq!(
            nv_rs_dma_read(ctx, &forged, 0, output.as_mut_ptr().cast(), 1),
            EINVAL
        );
        assert_eq!(nv_rs_dma_release(ctx, &backing), 0);
        assert_eq!(nv_rs_dma_release(other, &second), 0);
        assert_eq!(nv_rs_dma_context_close(ctx), 0);
        assert_eq!(nv_rs_dma_context_close(other), 0);
    }
}

unsafe fn shared_words(pci: *mut c_void) {
    unsafe {
        let ctx = open_context(pci);
        let other = open_context(pci);
        let backing = allocate_page(ctx);
        let mut map = Mapping {
            token: 0,
            address: 0,
            bytes: 0,
        };
        let mut word = 0xfeedface;
        assert_eq!(
            nv_rs_dma_read_word(ctx, &backing, &map, 0, &mut word),
            EINVAL
        );
        assert_eq!(word, 0xfeedface);
        assert_eq!(nv_rs_dma_map(ctx, &backing, &mut map), 0);
        let barriers = (fixture_dma_acquires(), fixture_dma_releases());
        assert_eq!(
            nv_rs_dma_write_word(ctx, &backing, &map, PAGE - 4, 0x81234567),
            0
        );
        assert_eq!(
            nv_rs_dma_read_word(ctx, &backing, &map, PAGE - 4, &mut word),
            0
        );
        assert_eq!(word, 0x81234567);
        assert_eq!((fixture_dma_acquires(), fixture_dma_releases()), barriers);
        for offset in [PAGE - 3, PAGE] {
            assert_eq!(nv_rs_dma_write_word(ctx, &backing, &map, offset, 0), EINVAL);
        }
        assert_eq!(
            nv_rs_dma_read_word(ctx, &backing, &map, u64::MAX - 3, &mut word),
            EINVAL
        );
        assert_eq!(
            nv_rs_dma_read_word(ctx, &backing, &map, 0, ptr::null_mut()),
            EINVAL
        );
        assert_eq!(
            nv_rs_dma_read_word(other, &backing, &map, 0, &mut word),
            EINVAL
        );
        let forged = Backing {
            bytes: backing.bytes + 1,
            ..ptr::read(&backing)
        };
        assert_eq!(
            nv_rs_dma_read_word(ctx, &forged, &map, 0, &mut word),
            EINVAL
        );
        let bad_map = Mapping {
            address: map.address + 1,
            ..ptr::read(&map)
        };
        assert_eq!(nv_rs_dma_write_word(ctx, &backing, &bad_map, 0, 0), EINVAL);
        fixture_dma_set_removed(pci, true);
        assert_eq!(
            nv_rs_dma_read_word(ctx, &backing, &map, 0, &mut word),
            ENODEV
        );
        assert_eq!(nv_rs_dma_write_word(ctx, &backing, &map, 0, 0), ENODEV);
        assert_eq!(nv_rs_dma_unmap(ctx, &backing, &map), 0);
        assert_eq!(nv_rs_dma_release(ctx, &backing), 0);
        assert_eq!(nv_rs_dma_context_close(ctx), 0);
        assert_eq!(nv_rs_dma_context_close(other), 0);
        fixture_dma_set_removed(pci, false);
    }
}

unsafe fn forced_close(pci: *mut c_void) {
    unsafe {
        let ctx = open_context(pci);
        let before = fixture_live_dma();
        let _first = allocate_page(ctx);
        let mut second = core::mem::MaybeUninit::uninit();
        assert_eq!(
            nv_rs_dma_allocate(ctx, PAGE * 2, PAGE, second.as_mut_ptr()),
            0
        );
        let second = second.assume_init();
        let mut map = core::mem::MaybeUninit::uninit();
        assert_eq!(nv_rs_dma_map(ctx, &second, map.as_mut_ptr()), 0);
        assert_eq!(nv_rs_dma_context_live(ctx), 2);
        assert_eq!(nv_rs_dma_context_close(ctx), EBUSY);
        assert_eq!(
            (fixture_dma_ref_count(pci), fixture_dma_user_count(pci)),
            (2, 1)
        );
        nv_rs_dma_context_leaked(ctx);
        assert_eq!(
            (fixture_dma_leak_reports(), fixture_dma_leak_count()),
            (1, 2)
        );
        assert_eq!(fixture_live_dma(), before + 2);
        let mut freed = 99;
        assert_eq!(
            nv_rs_dma_context_force_close(ptr::null_mut(), &mut freed),
            EINVAL
        );
        assert_eq!(nv_rs_dma_context_force_close(ctx, &mut freed), 0);
        assert_eq!(freed, 2);
        assert_eq!(fixture_live_dma(), before);
        assert_eq!(
            (fixture_dma_ref_count(pci), fixture_dma_user_count(pci)),
            (1, 0)
        );
        let empty = open_context(pci);
        assert_eq!(nv_rs_dma_context_force_close(empty, ptr::null_mut()), 0);
        assert_eq!(
            (fixture_dma_ref_count(pci), fixture_dma_user_count(pci)),
            (1, 0)
        );
        assert_eq!(nv_rs_dma_context_live(ptr::null_mut()), 0);
    }
}

unsafe fn capacity_and_generation(pci: *mut c_void) {
    unsafe {
        let ctx = open_context(pci);
        let entries: [Backing; SLOTS] = core::array::from_fn(|_| allocate_page(ctx));
        let mut out = core::mem::MaybeUninit::uninit();
        assert_eq!(
            nv_rs_dma_allocate(ctx, PAGE, PAGE, out.as_mut_ptr()),
            ENOSPC
        );
        assert_eq!(nv_rs_dma_release(ctx, &entries[0]), 0);
        let replacement = allocate_page(ctx);
        assert_ne!(replacement.token, entries[0].token);
        let mut map = core::mem::MaybeUninit::uninit();
        assert_eq!(nv_rs_dma_map(ctx, &entries[0], map.as_mut_ptr()), EINVAL);
        assert_eq!(nv_rs_dma_release(ctx, &replacement), 0);
        for backing in &entries[1..] {
            assert_eq!(nv_rs_dma_release(ctx, backing), 0);
        }

        let saved = NEXT_TOKEN.swap(i64::MAX as u64 - 1, Ordering::Relaxed);
        let last = allocate_page(ctx);
        assert_eq!(last.token, i64::MAX as u64 - 1);
        assert_eq!(
            nv_rs_dma_allocate(ctx, PAGE, PAGE, out.as_mut_ptr()),
            ENOSPC
        );
        assert_eq!(nv_rs_dma_release(ctx, &last), 0);
        NEXT_TOKEN.store(saved, Ordering::Relaxed);
        assert_eq!(nv_rs_dma_context_close(ctx), 0);
    }
}

unsafe fn abandon_pci_on_quarantine(pci: *mut c_void) {
    let ctx = unsafe { open_context(pci) };
    let backing = unsafe { allocate_page(ctx) };
    let mut mapping = core::mem::MaybeUninit::uninit();
    assert_eq!(unsafe { nv_rs_dma_map(ctx, &backing, mapping.as_mut_ptr()) }, 0);
    let mapping = unsafe { mapping.assume_init() };
    assert_eq!(unsafe { fixture_dma_ref_count(pci) }, 2);
    assert_eq!(unsafe { fixture_dma_user_count(pci) }, 1);
    unsafe { fixture_set_dma_pending(true) };
    assert_eq!(unsafe { nv_rs_dma_context_abandon_pci(ctx) }, -110);
    assert_eq!(unsafe { fixture_dma_ref_count(pci) }, 2);
    assert_eq!(unsafe { fixture_dma_user_count(pci) }, 1);
    unsafe { fixture_set_dma_pending(false) };
    assert_eq!(unsafe { nv_rs_dma_context_abandon_pci(ctx) }, 0);
    assert_eq!(unsafe { nv_rs_dma_context_abandon_pci(ctx) }, 0);
    assert_eq!(unsafe { fixture_dma_ref_count(pci) }, 1);
    assert_eq!(unsafe { fixture_dma_user_count(pci) }, 0);
    let mut out = core::mem::MaybeUninit::uninit();
    assert_eq!(unsafe { nv_rs_dma_allocate(ctx, PAGE, PAGE, out.as_mut_ptr()) }, ENODEV);
    assert_eq!(unsafe { nv_rs_dma_unmap(ctx, &backing, &mapping) }, ENODEV);
    assert_eq!(unsafe { nv_rs_dma_release(ctx, &backing) }, ENODEV);
    assert_eq!(unsafe { nv_rs_dma_context_force_close(ctx, ptr::null_mut()) }, ENODEV);
    assert_eq!(unsafe { nv_rs_dma_context_close(ctx) }, ENODEV);
}

#[test]
fn native_adapter_exercises_allocation_tokens_copies_barriers_and_teardown() {
    // The simulator has a single fault-injection state. Keep all cases on the
    // same test thread, with one PCI handle and balanced teardown.
    unsafe {
        let pci = fixture_pci_create();
        assert!(!pci.is_null());
        lease_negotiation(pci);
        platform_device(pci);
        lifecycle(pci);
        failures(pci);
        copy_and_cross_context(pci);
        shared_words(pci);
        forced_close(pci);
        capacity_and_generation(pci);
        assert_eq!(
            (
                fixture_dma_ref_count(pci),
                fixture_dma_user_count(pci),
                fixture_live_dma()
            ),
            (1, 0, 0)
        );
        assert_eq!(fixture_dma_alloc_calls(), fixture_dma_free_calls() + 2);
        assert_eq!(fixture_pci_close(pci), 0);
        let quarantined = fixture_pci_create();
        abandon_pci_on_quarantine(quarantined);
        assert_eq!(fixture_dma_ref_count(quarantined), 1);
        assert_eq!(fixture_dma_user_count(quarantined), 0);
        assert_eq!(fixture_live_dma(), 1);
    }
}
