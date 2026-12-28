// SPDX-License-Identifier: MIT

//! Exercise lease acquisition and rollback against the native Rust adapter.

use super::*;
use crate::host::{self, model};
use bindings::{pci_dev, OTHER, OWN};

unsafe extern "C" {
    fn nv_rs_pci_bar0_info(
        raw: *mut c_void,
        mapped: *mut u64,
        physical: *mut u64,
        bytes: *mut u64,
    ) -> i32;
    fn nv_rs_pci_read32(raw: *mut c_void, offset: u64, value: *mut u32) -> i32;
    fn nv_rs_pci_write32(raw: *mut c_void, offset: u64, value: u32) -> i32;
    fn nv_rs_pci_flush32(raw: *mut c_void, offset: u64, value: *mut u32) -> i32;
    fn nv_rs_pci_timer_irq_lock(raw: *mut c_void) -> usize;
    fn nv_rs_pci_timer_irq_unlock(raw: *mut c_void, flags: usize);
    fn nv_rs_pci_fifo_irq_lock(raw: *mut c_void) -> usize;
    fn nv_rs_pci_fifo_irq_unlock(raw: *mut c_void, flags: usize);
}

fn open(dev: &mut pci_dev) -> Result<*mut c_void, i32> {
    let mut raw = ptr::dangling_mut();
    match unsafe { nv_rs_pci_open(dev.raw(), &mut raw) } {
        0 => {
            assert!(!raw.is_null() && raw != ptr::dangling_mut());
            Ok(raw)
        }
        error => {
            assert!(raw.is_null());
            Err(error)
        }
    }
}

fn assert_clean(dev: &pci_dev) {
    assert!(dev.clean());
    assert!(model(|s| s.allocations.is_empty() && s.module_refs == 0));
}

#[test]
fn rejects_invalid_owner_and_rolls_back_each_failed_open_step() {
    let _fixture = host::start();
    let mut p = pci_dev::new();
    p.driver = &OTHER;
    assert_eq!(open(&mut p), Err(-(bindings::EPERM as i32)));
    assert_clean(&p);

    p.driver = &OWN;
    p.class = 0x030100;
    assert_eq!(open(&mut p), Err(ENODEV));
    assert_clean(&p);

    p.class = 0x030200;
    let end = p.resource[0].end;
    p.resource[0].end = p.resource[0].start + 0xa00 - 1;
    assert_eq!(open(&mut p), Err(ENXIO));
    assert_clean(&p);

    p.resource[0].end = end;
    for (step, error) in [12, 5, 16, 12, 5].into_iter().enumerate() {
        model(|s| s.fail_at = step as u8 + 1);
        assert_eq!(open(&mut p), Err(-error));
        assert_clean(&p);
    }
}

#[test]
fn reports_bar_metadata_and_keeps_interrupt_locks_local_to_each_lease() {
    let _fixture = host::start();
    let mut p = pci_dev::new();
    let mut second = pci_dev::new();
    let raw = open(&mut p).unwrap();
    assert_eq!((p.refs, p.enables, p.region, p.mappings), (2, 1, true, 1));
    assert_eq!(p.dev.coherent, u64::from(u32::MAX));
    let other = open(&mut second).unwrap();

    unsafe {
        let timer = nv_rs_pci_timer_irq_lock(raw);
        assert_eq!((host_irq_locks(raw), host_irq_locks(other)), (1, 0));
        let fifo = nv_rs_pci_fifo_irq_lock(raw);
        assert_eq!((host_irq_locks(raw), host_irq_locks(other)), (3, 0));
        nv_rs_pci_fifo_irq_unlock(raw, fifo);
        assert_eq!(host_irq_locks(raw), 1);
        let second_timer = nv_rs_pci_timer_irq_lock(other);
        nv_rs_pci_timer_irq_unlock(raw, timer);
        assert_eq!((host_irq_locks(raw), host_irq_locks(other)), (0, 1));
        nv_rs_pci_timer_irq_unlock(other, second_timer);
        assert_eq!(host_irq_locks(other), 0);
        nv_rs_pci_put(other);
    }
    assert!(second.clean());
    assert_eq!(model(|s| s.allocations.len()), 1);

    let (mut mapped, mut physical, mut extent) = (1, 2, 3);
    unsafe {
        assert_eq!(
            nv_rs_pci_bar0_info(raw, &mut mapped, &mut physical, &mut extent),
            0
        );
        assert_eq!(mapped, model(|s| s.mmio.as_ptr().addr()) as u64);
        assert_eq!(physical, p.resource[0].start);
        assert_eq!(extent, p.resource[0].end - p.resource[0].start + 1);
        assert_eq!(model(|s| (s.reads, s.writes)), (0, 0));
        assert_eq!(
            nv_rs_pci_bar0_info(raw, ptr::null_mut(), &mut physical, &mut extent),
            EINVAL
        );
        assert_eq!(
            nv_rs_pci_bar0_info(ptr::null_mut(), &mut mapped, &mut physical, &mut extent),
            EINVAL
        );
        p.error_state = bindings::pci_channel_io_perm_failure;
        assert_eq!(
            nv_rs_pci_bar0_info(raw, &mut mapped, &mut physical, &mut extent),
            ENODEV
        );
        p.error_state = 0;

        let mut word = 0xabcdef;
        assert_eq!(nv_rs_pci_read32(raw, 1, &mut word), EINVAL);
        assert_eq!(word, 0xabcdef);
        assert_eq!(
            nv_rs_pci_read32(raw, extent, &mut word),
            -(bindings::ERANGE as i32)
        );
        assert_eq!(nv_rs_pci_write32(raw, 4, 0x12345678), 0);
        assert_eq!(nv_rs_pci_read32(raw, 4, &mut word), 0);
        assert_eq!(word, 0x12345678);
        assert_eq!(nv_rs_pci_flush32(raw, 4, &mut word), 0);
        nv_rs_pci_put(raw);
    }
    assert_clean(&p);
}

#[test]
fn validates_foreign_bdf_discovery_and_config_reads_without_touching_resources() {
    let _fixture = host::start();
    let mut p = pci_dev::new();
    let mut target = pci_dev::new();
    let raw = open(&mut p).unwrap();
    target.driver = &OTHER;
    target.domain = 0x12345;
    target.bus_number = 255;
    target.devfn = 255;
    model(|s| s.lookup = target.raw().cast());

    let mut present = false;
    let mut value = 0;
    unsafe {
        assert_eq!(
            nv_rs_pci_function_present(raw, target.domain, 255, 31, 7, &mut present),
            0
        );
        assert!(present);
        assert_eq!(model(|s| (s.queries, s.gets, s.puts)), (1, 1, 1));
        assert_eq!(
            nv_rs_pci_function_present(raw, target.domain, 255, 31, 6, &mut present),
            0
        );
        assert!(!present);
        assert_eq!(model(|s| (s.queries, s.gets, s.puts)), (2, 1, 1));
        target.error_state = bindings::pci_channel_io_perm_failure;
        assert_eq!(
            nv_rs_pci_function_present(raw, target.domain, 255, 31, 7, &mut present),
            0
        );
        assert!(!present);
        target.error_state = 0;

        let queries = model(|s| s.queries);
        for (domain, bus, slot, func) in [
            (0x80000000, 0, 0, 0),
            (u32::MAX, 0, 0, 0),
            (0, 256, 0, 0),
            (0, 0, 32, 0),
            (0, 0, 0, 8),
        ] {
            present = true;
            assert_eq!(
                nv_rs_pci_function_present(raw, domain, bus, slot, func, &mut present),
                EINVAL
            );
            assert!(!present);
            assert_eq!(
                nv_rs_pci_read_config32(raw, domain, bus, slot, func, 0, &mut value),
                EINVAL
            );
        }
        assert_eq!(
            nv_rs_pci_function_present(raw, 0, 0, 0, 0, ptr::null_mut()),
            EINVAL
        );
        present = true;
        assert_eq!(
            nv_rs_pci_function_present(ptr::null_mut(), 0, 0, 0, 0, &mut present),
            EINVAL
        );
        assert!(!present);
        assert_eq!(
            nv_rs_pci_read_config32(raw, 0, 0, 0, 0, 1, &mut value),
            EINVAL
        );
        assert_eq!(
            nv_rs_pci_read_config32(raw, 0, 0, 0, 0, 0x1000, &mut value),
            -(bindings::ERANGE as i32)
        );
        assert_eq!(
            nv_rs_pci_read_config32(raw, 0, 0, 0, 0, 0, ptr::null_mut()),
            EINVAL
        );
        assert_eq!(model(|s| (s.queries, s.config_reads)), (queries, 0));

        target.domain = i32::MAX as u32;
        assert_eq!(
            nv_rs_pci_function_present(raw, target.domain, 255, 31, 7, &mut present),
            0
        );
        assert!(present);
        model(|s| s.config[0xffc / 4] = u32::MAX);
        assert_eq!(
            nv_rs_pci_read_config32(raw, target.domain, 255, 31, 7, 0xffc, &mut value),
            0
        );
        assert_eq!(value, u32::MAX);
        assert_eq!(model(|s| s.config_reads), 1);
        value = 123;
        assert_eq!(
            nv_rs_pci_read_config32(raw, target.domain, 255, 31, 6, 0, &mut value),
            -(bindings::ENOENT as i32)
        );
        assert_eq!(value, 0);
        target.error_state = bindings::pci_channel_io_perm_failure;
        value = 123;
        assert_eq!(
            nv_rs_pci_read_config32(raw, target.domain, 255, 31, 7, 0, &mut value),
            ENODEV
        );
        assert_eq!(value, 0);
        target.error_state = 0;
        model(|s| s.config_error = 0x86);
        value = 123;
        assert_eq!(
            nv_rs_pci_read_config32(raw, target.domain, 255, 31, 7, 0, &mut value),
            EIO
        );
        assert_eq!(value, 0);
        assert!(model(|s| s.gets == s.puts && s.reads == 0 && s.writes == 0));
        assert!(target.clean() && !target.master && ptr::eq(target.driver, &OTHER));

        model(|s| s.lookup = p.raw().cast());
        assert_eq!(nv_rs_pci_function_present(raw, 0, 0, 0, 0, &mut present), 0);
        assert!(present);
        assert_eq!(p.refs, 2);
        model(|s| s.lookup = ptr::null_mut());

        nv_rs_pci_put(raw);
    }
    assert_clean(&p);
}

#[test]
fn balances_dma_width_leases_and_reports_quiesce_failures() {
    let _fixture = host::start();
    let mut p = pci_dev::new();
    let raw = open(&mut p).unwrap();
    unsafe {
        assert_eq!(nv_rs_pci_dma_acquire(raw, 48), 0);
        assert_eq!(nv_rs_pci_dma_acquire(raw, 48), 0);
        assert_eq!(nv_rs_pci_negotiate_dma(raw, 32), EBUSY);
        assert_eq!(nv_rs_pci_dma_acquire(raw, 32), EBUSY);
        assert_eq!(p.dev.coherent, (1 << 48) - 1);
        nv_rs_pci_dma_release(raw);
        assert_eq!(nv_rs_pci_negotiate_dma(raw, 32), EBUSY);
        nv_rs_pci_dma_release(raw);
        assert_eq!(nv_rs_pci_negotiate_dma(raw, 32), 0);
        for bits in [0, 65] {
            assert_eq!(nv_rs_pci_negotiate_dma(raw, bits), EINVAL);
        }

        assert_eq!(nv_rs_pci_dma_acquire(raw, 32), 0);
        assert_eq!(widen_dma(raw, 47), Ok(()));
        assert_eq!(
            (p.dev.stream, p.dev.coherent),
            ((1 << 47) - 1, u64::from(u32::MAX))
        );
        assert_eq!(nv_rs_pci_dma_acquire(raw, 32), 0);
        assert_eq!(nv_rs_pci_widen_dma(raw, 40), 0);
        assert_eq!(widen_dma(raw, 65), Err(EINVAL));
        assert_eq!((p.dev.infos, p.dev.warnings), (1, 0));
        model(|s| s.fail_at = 6);
        assert_eq!(widen_dma(raw, 64), Err(EIO));
        assert_eq!(nv_rs_pci_widen_dma(raw, 64), EIO);
        model(|s| s.fail_at = 0);
        assert_eq!(
            (p.dev.infos, p.dev.warnings, p.dev.stream),
            (1, 1, (1 << 47) - 1)
        );
        nv_rs_pci_dma_release(raw);
        nv_rs_pci_dma_release(raw);

        p.pcie_cap = 1;
        assert_eq!(nv_rs_pci_bus_master(raw, true), 0);
        assert!(p.master);
        assert_eq!(nv_rs_pci_quiesce_dma(raw), 0);
        assert!(!p.master);
        p.command_error = EIO;
        assert_eq!(nv_rs_pci_quiesce_dma(raw), EIO);
        p.command_error = 0;
        p.pending = true;
        assert_eq!(nv_rs_pci_quiesce_dma(raw), -(bindings::ETIMEDOUT as i32));
        p.pending = false;
        for status in [bindings::PCI_EXP_DEVSTA_TRPND as u16, u16::MAX] {
            p.status = status;
            assert_eq!(nv_rs_pci_quiesce_dma(raw), EIO);
        }
        p.status = 0;
        p.status_error = EIO;
        assert_eq!(nv_rs_pci_quiesce_dma(raw), EIO);
        p.status_error = 0;
        p.pcie_cap = 0;
        assert_eq!(nv_rs_pci_quiesce_dma(raw), ENODEV);

        assert_eq!(nv_rs_pci_bus_master(raw, true), 0);
        assert!(p.master && nv_rs_pci_get(raw));
        nv_rs_pci_mark_removed(raw);
        assert!(nv_rs_pci_is_removed(raw));
        assert_eq!(nv_rs_pci_read32(raw, 0, &mut 0), ENODEV);
        assert_eq!(nv_rs_pci_write32(raw, 0, 0), ENODEV);
        assert_eq!(nv_rs_pci_dma_acquire(raw, 32), ENODEV);
        assert_eq!(nv_rs_pci_bus_master(raw, true), ENODEV);
        let queries = model(|s| s.queries);
        let mut present = true;
        assert_eq!(
            nv_rs_pci_function_present(raw, 0, 0, 0, 0, &mut present),
            ENODEV
        );
        assert!(!present && queries == model(|s| s.queries));
        let (mut mapped, mut physical, mut extent) = (11, 22, 33);
        assert_eq!(
            nv_rs_pci_bar0_info(raw, &mut mapped, &mut physical, &mut extent),
            ENODEV
        );
        assert_eq!((mapped, physical, extent), (11, 22, 33));
        nv_rs_pci_put(raw);
        assert!(p.refs == 2 && p.region);
        nv_rs_pci_put(raw);
    }
    assert!(!p.master);
    assert_clean(&p);
}

#[test]
fn retains_removed_dma_until_drained_and_preserves_replacement_driver_state() {
    let _fixture = host::start();
    let mut p = pci_dev::new();
    p.pcie_cap = 1;
    let raw = open(&mut p).unwrap();
    unsafe {
        nv_rs_pci_retain_devinit_dma(raw);
        nv_rs_pci_retain_devinit_dma(raw);
        assert_eq!(model(|s| s.module_refs), 1);
        p.pending = true;
        nv_rs_pci_mark_removed(raw);
        p.driver = ptr::null();
        for _ in 0..2 {
            assert_eq!(
                nv_rs_pci_drain_removed_dma(raw),
                -(bindings::ETIMEDOUT as i32)
            );
        }
        p.pending = false;
        p.master = true;
        p.dev.mutex = true;
        assert_eq!(nv_rs_pci_drain_removed_dma(raw), EBUSY);
        assert!(p.master);
        p.dev.mutex = false;
        p.driver = &OTHER;
        assert_eq!(nv_rs_pci_drain_removed_dma(raw), EBUSY);
        assert!(p.master);

        p.driver = ptr::null();
        assert_eq!(nv_rs_pci_drain_removed_dma(raw), 0);
        assert!(!p.master);
        p.driver = &OTHER;
        assert_eq!(bindings::pci_enable_device_mem(p.raw().cast()), 0);
        bindings::pci_set_master(p.raw().cast());
        nv_rs_pci_put(raw);
        assert!(p.master && p.enables == 1);
        bindings::pci_disable_device(p.raw().cast());
    }
    assert_clean(&p);
}

#[test]
fn retained_quiesce_failure_blocks_rebind_until_dma_drain() {
    let _fixture = host::start();
    let mut p = pci_dev::new();
    p.pcie_cap = 1;
    let raw = open(&mut p).unwrap();
    unsafe {
        assert!(nv_rs_pci_get(raw)); // The quarantined DMA context keeps this lease.
        p.pending = true;
        assert_eq!(nv_rs_pci_quiesce_retained_dma(raw), -(bindings::ETIMEDOUT as i32));
        assert_eq!(model(|s| s.module_refs), 1);
        nv_rs_pci_mark_removed(raw);
        nv_rs_pci_put(raw); // The driver releases its reference on unbind.
        assert_eq!(open(&mut p), Err(-(bindings::ETIMEDOUT as i32)));
        p.driver = ptr::null();
        assert_eq!(nv_rs_pci_quiesce_retained_dma(raw), -(bindings::ETIMEDOUT as i32));
        p.pending = false;
        assert_eq!(nv_rs_pci_quiesce_retained_dma(raw), 0);
        nv_rs_pci_put(raw);
    }
    assert_clean(&p);
}

#[test]
fn saved_pci_state_never_contains_bus_master() {
    let _fixture = host::start();
    let mut p = pci_dev::new();
    unsafe {
        bindings::pci_set_master(p.raw().cast());
        assert_eq!(nv_rs_pci_save_state_master_disabled(p.raw().cast()), EIO);
        assert!(!p.state_saved);
        bindings::pci_clear_master(p.raw().cast());
        assert_eq!(nv_rs_pci_save_state_master_disabled(p.raw().cast()), 0);
        assert!(p.state_saved);
        assert_eq!(p.saved_config_space[bindings::PCI_COMMAND as usize / 4] & bindings::PCI_COMMAND_MASTER, 0);
    }
    assert_clean(&p);
}

#[test]
fn rebinding_probe_drains_under_its_device_lock_without_claiming_old_bars() {
    let _fixture = host::start();
    let mut p = pci_dev::new();
    p.pcie_cap = 1;
    p.pending = true;
    let raw = open(&mut p).unwrap();
    unsafe {
        nv_rs_pci_retain_devinit_dma(raw);
        nv_rs_pci_mark_removed(raw);
        p.dev.mutex = true;
        assert_eq!(open(&mut p), Err(-(bindings::ETIMEDOUT as i32)));
        assert_eq!(model(|s| s.module_refs), 1);
        assert!(p.region && p.mappings == 1);
        p.pending = false;
        assert_eq!(open(&mut p), Err(-(bindings::EAGAIN as i32)));
        assert_eq!(nv_rs_pci_drain_removed_dma(raw), 0);
        nv_rs_pci_put(raw);
        assert_clean(&p);
        let replacement = open(&mut p).unwrap();
        nv_rs_pci_mark_removed(replacement);
        nv_rs_pci_put(replacement);
    }
    assert_clean(&p);
}

#[test]
fn permanent_config_failure_keeps_pin_and_mapping_until_disconnect() {
    let _fixture = host::start();
    let mut p = pci_dev::new();
    p.pcie_cap = 1;
    p.command_error = EIO;
    let raw = open(&mut p).unwrap();
    unsafe {
        nv_rs_pci_retain_devinit_dma(raw);
        nv_rs_pci_mark_removed(raw);
        p.driver = ptr::null();
        assert_eq!(nv_rs_pci_drain_removed_dma(raw), EIO);
        assert!(p.region && p.mappings == 1);
        assert_eq!(model(|s| s.module_refs), 1);
        p.error_state = bindings::pci_channel_io_perm_failure;
        assert_eq!(nv_rs_pci_drain_removed_dma(raw), 0);
        nv_rs_pci_put(raw);
    }
    assert_clean(&p);
}

#[test]
fn writes_atomic_ptes_and_checks_the_entire_mapping() {
    let _fixture = host::start();
    let mut p = pci_dev::new();
    p.resource[1].start = 0x800000;
    p.resource[1].end = 0x800fff;
    p.resource[1].flags = bindings::IORESOURCE_MEM.into();
    let raw = open(&mut p).unwrap();
    // SAFETY: this test owns the lease and all mapped windows through release.
    unsafe {
        let flags = bars::nv_rs_pci_disp_irq_lock(raw);
        bars::nv_rs_pci_disp_irq_unlock(raw, flags);
        bars::bar0_vram(raw, 0, 0x4000, 0x1000, 3, 2).unwrap();
        assert_eq!(model(|s| s.mmio[..4].to_vec()), [0x403, 0, 0x503, 0]);
        bars::bar0_sysmem(raw, 8, &[0x1000, 0x3000], 5).unwrap();
        assert_eq!(model(|s| s.mmio[2..6].to_vec()), [0x105, 0, 0x305, 0]);
        assert_eq!(bars::wc_read(raw, 0), Err(ENODEV));
        assert_eq!(bars::nv_rs_pci_bar1_wc_map(raw, 0, 4096), 0);
        bars::wc_write(raw, 0, 0x1122334455667788).unwrap();
        assert_eq!(bars::wc_read(raw, 0), Ok(0x1122334455667788));
        bars::wc_words(raw, 0, &[10, 20]).unwrap();
        assert_eq!(bars::wc_read(raw, 0), Ok(10 | (20 << 32)));
        bars::wc_fill(raw, 0, 0, 2).unwrap();
        assert_eq!(bars::wc_read(raw, 0), Ok(0));
        bars::wc_vram(raw, 0, 0x8000, 0x1000, 3, 2).unwrap();
        assert_eq!(bars::wc_read(raw, 8), Ok(0x903));
        bars::wc_sysmem(raw, 0, &[0x5000, 0x7000], 5).unwrap();
        assert_eq!(bars::wc_read(raw, 8), Ok(0x705));
        assert_eq!(bars::wc_write(raw, 4, 0), Err(EINVAL));
        assert_eq!(bars::wc_sysmem(raw, 4088, &[0, 1], 0), Err(-(bindings::ERANGE as i32)));
        bars::nv_rs_pci_bar1_wc_unmap(raw);
        assert_eq!(bars::wc_read(raw, 0), Err(ENODEV));
        nv_rs_pci_put(raw);
    }
    assert_clean(&p);
}
