// SPDX-License-Identifier: MIT

use super::*;
use crate::host::{self, Failure, PowerStep};

const BOOT: u32 = 0x15b000a2;
const BAR0: u64 = 0x17000000;

fn device(registers: &mut [u32; 1024]) -> b::platform_device {
    b::platform_device {
        dev: b::device {
            max_streaming: 40,
            max_coherent: 40,
            ..b::device::default()
        },
        regions: [
            b::resource {
                start: BAR0,
                end: BAR0 + 0xfff,
                present: true,
            },
            b::resource::default(),
        ],
        registers: [registers.as_mut_ptr(), ptr::null_mut()],
        irq: [70, 71],
        clocks: std::array::from_fn(|index| b::clk {
            index,
            prepared: false,
            enabled: false,
        }),
        reset: false,
    }
}

fn assert_unbound(p: &b::platform_device) {
    assert!(p.dev.driver_data.is_null());
    assert!(!p.dev.pm_enabled && p.dev.power.usage_count.counter == 0);
    assert!(p.clocks.iter().all(|c| !c.enabled && !c.prepared));
    assert!(!p.reset);
    host::with(|s| assert!(s.listing.is_none() && s.allocated == 0));
}

#[test]
fn probe_publishes_powered_gv11b_and_unwinds_every_owned_resource() {
    let mut registers = [0u32; 1024];
    registers[0] = BOOT;
    registers[0xa00 / 4] = BOOT;
    let mut p = device(&mut registers);
    let pdev = &raw mut p;

    assert_eq!(nv_rs_platform_driver_register(), 0);
    assert!(host::with(|s| s.registered.is_none()));
    assert_eq!(unsafe { probe(pdev) }, ENODEV);
    assert_unbound(&p);

    unsafe { ENABLED = true };
    assert_eq!(nv_rs_platform_driver_register(), 0);
    let driver = host::with(|s| s.registered.unwrap());
    let probe = unsafe { (*driver).probe.unwrap() };
    let remove = unsafe { (*driver).remove.unwrap() };
    assert_eq!(unsafe { probe(pdev) }, 0);
    assert!(!p.dev.driver_data.is_null());
    assert_eq!(p.dev.dma_mask, (1u64 << 40) - 1);
    assert_eq!(p.dev.coherent, p.dev.dma_mask);
    assert!(p.dev.pm_enabled && p.dev.power.usage_count.counter == 1);
    assert!(p.clocks.iter().all(|c| c.enabled && c.prepared));
    assert!(p.reset);
    host::with(|s| {
        assert_eq!(s.irqs, [0, 1]);
        assert_eq!(s.allocated, 1);
        let listing = s.listing.as_ref().unwrap();
        assert_eq!((listing.boot0, listing.early_boot42), (BOOT, BOOT));
        assert_eq!((listing.chip, listing.bits, listing.irq), (0x15b, 40, 70));
        assert_eq!(listing.bars, [BAR0, 0x1000, 0, 0]);
    });
    let (read, cookie) = host::with(|s| {
        let listing = s.listing.as_ref().unwrap();
        (listing.reader, listing.cookie)
    });
    let mut value = 0;
    assert_eq!(unsafe { read(cookie, 0xa00, &mut value) }, 0);
    assert_eq!(value, BOOT);
    // The retained reader observes changes to the device's register window.
    unsafe { p.registers[0].add(0x100 / 4).write_volatile(0x1234abcd) };
    assert_eq!(unsafe { read(cookie, 0x100, &mut value) }, 0);
    assert_eq!(value, 0x1234abcd);
    assert_eq!(unsafe { read(cookie, 0x101, &mut value) }, EINVAL);
    assert_eq!(unsafe { read(cookie, 0x1000, &mut value) }, ERANGE);
    assert_eq!(unsafe { read(cookie, 0, ptr::null_mut()) }, EINVAL);

    host::with(|s| s.steps.clear());
    unsafe { remove(pdev) };
    assert_unbound(&p);
    host::with(|s| {
        use PowerStep::*;
        assert_eq!(
            s.steps,
            [
                RmapiRemove,
                ResetAssert,
                Disable(2),
                Unprepare(2),
                Disable(1),
                Unprepare(1),
                Disable(0),
                Unprepare(0),
                RuntimeIdle,
                RuntimeDisable,
            ]
        );
        s.add_error = -28;
        s.steps.clear();
    });

    // A failed RMAPI listing leaves the driver bound and safely removable.
    assert_eq!(unsafe { probe(pdev) }, 0);
    assert!(p.dev.pm_enabled);
    host::with(|s| assert!(s.listing.is_none()));
    unsafe { remove(pdev) };
    assert_unbound(&p);
    host::with(|s| {
        assert!(s.steps.contains(&PowerStep::RmapiAdd));
        assert!(!s.steps.contains(&PowerStep::RmapiRemove));
        s.add_error = 0;
    });

    for (boot0, boot42) in [(u32::MAX, BOOT), (BOOT, 0x140000a1)] {
        unsafe {
            p.registers[0].write(boot0);
            p.registers[0].add(0xa00 / 4).write(boot42);
        }
        assert_eq!(unsafe { probe(pdev) }, ENODEV);
        assert_unbound(&p);
    }
    unsafe {
        p.registers[0].write(BOOT);
        p.registers[0].add(0xa00 / 4).write(BOOT);
    }

    for failure in [
        Failure::Map,
        Failure::Resume,
        Failure::Prepare(1),
        Failure::Enable(2),
        Failure::Reset,
        Failure::Alloc,
    ] {
        host::with(|s| s.fail = failure);
        let expected = if failure == Failure::Alloc {
            -(b::ENOMEM as i32)
        } else {
            EIO
        };
        assert_eq!(unsafe { probe(pdev) }, expected, "failed {failure:?}");
        assert_unbound(&p);
    }
    host::with(|s| {
        s.fail = Failure::None;
        s.reset_gets = 0;
    });

    // A genpd owns reset while the device still manages its optional clocks.
    p.dev.pm_domain = ptr::dangling_mut();
    p.dev.max_coherent = 36;
    assert_eq!(unsafe { probe(pdev) }, 0);
    assert!(!p.reset);
    assert_eq!(p.dev.dma_mask, (1u64 << 36) - 1);
    assert_eq!(p.dev.coherent, p.dev.dma_mask);
    host::with(|s| {
        assert_eq!(s.reset_gets, 0);
        assert_eq!(s.listing.as_ref().unwrap().bits, 36);
    });
    unsafe { remove(pdev) };
    assert_unbound(&p);

    p.dev.max_streaming = 31;
    assert_eq!(unsafe { probe(pdev) }, EIO);
    assert_unbound(&p);
    nv_rs_platform_driver_unregister();
    assert!(host::with(|s| s.registered.is_none()));
    unsafe { ENABLED = false };
}
