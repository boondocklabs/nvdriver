// SPDX-License-Identifier: MIT

use std::{cell::Cell, ffi::c_void, ptr};

#[path = "../../kernel-open/nvidia/pci_rebar_native.rs"]
mod rebar;

use bindings::{pci_bus, pci_dev, resource, IORESOURCE_UNSET, PCI_COMMAND_MEMORY};
use core::ffi::c_ulong;

const COMMAND: u16 = PCI_COMMAND_MEMORY | 4;
const MIB: u64 = 1 << 20;

thread_local! {
    static VGA_DEFAULT: Cell<*mut c_void> = const { Cell::new(ptr::null_mut()) };
}

#[unsafe(no_mangle)]
extern "C" fn vga_default_device() -> *mut c_void {
    VGA_DEFAULT.get()
}

#[cfg(nv_rs_pci_has_video_is_primary)]
#[unsafe(no_mangle)]
extern "C" fn video_is_primary_device(device: *mut bindings::device) -> bool {
    unsafe { (*device).video_primary }
}

fn resource(dev: *mut pci_dev, bar: usize) -> *mut resource {
    unsafe { (&raw mut (*dev).resource).cast::<resource>().add(bar) }
}

fn resource_len(dev: *mut pci_dev, bar: usize) -> u64 {
    unsafe { (*resource(dev, bar)).len }
}

fn resource_flags(dev: *mut pci_dev, bar: usize) -> c_ulong {
    unsafe { (*resource(dev, bar)).flags }
}

#[derive(Debug, Eq, PartialEq)]
enum Action {
    Command(u16),
    Release(usize),
    Resize(i32),
    Assign,
}

#[allow(non_camel_case_types)]
mod bindings {
    use super::{c_ulong, resource as bar_resource, Action, COMMAND, MIB};
    use std::ffi::c_char;

    pub const PCI_COMMAND: i32 = 0x04;
    pub const PCI_COMMAND_MEMORY: u16 = 2;
    pub const IORESOURCE_UNSET: c_ulong = 1;
    pub const IORESOURCE_MEM: c_ulong = 0x200;
    pub const IORESOURCE_MEM_64: c_ulong = 0x0010_0000;
    pub const IORESOURCE_BUSY: c_ulong = 0x8000_0000;
    pub const EIO: u32 = 5;
    pub const ENOSPC: u32 = 28;

    #[derive(Clone, Copy, Default)]
    pub struct resource {
        pub len: u64,
        pub start: u64,
        pub end: u64,
        pub flags: c_ulong,
        pub child: *mut resource,
    }

    #[derive(Default)]
    pub struct device {
        #[cfg(nv_rs_pci_has_video_is_primary)]
        pub video_primary: bool,
        pub infos: usize,
        pub warnings: Vec<Option<i32>>,
    }

    #[derive(Default)]
    pub struct pci_host_bridge {
        pub preserve: bool,
    }

    impl pci_host_bridge {
        pub unsafe fn preserve_config_raw(host: *mut Self) -> u8 {
            u8::from(unsafe { (*host).preserve })
        }
    }

    pub struct pci_dev {
        pub is_physfn: bool,
        pub resource: [resource; 4],
        pub bus: *mut pci_bus,
        pub dev: device,
        pub command: u16,
    }

    impl pci_dev {
        pub unsafe fn is_physfn_raw(dev: *const Self) -> u8 {
            // SAFETY: the fixture supplies a live pci_dev.
            unsafe { u8::from((*dev).is_physfn) }
        }
    }

    pub struct pci_bus {
        pub owner: *mut pci_dev,
        pub host: pci_host_bridge,
        pub sizes: u64,
        pub limit: i32,
        pub resize_error: Option<i32>,
        pub fail_assign: Option<usize>,
        pub fail_once: bool,
        pub actions: Vec<Action>,
    }

    pub unsafe fn pci_find_host_bridge(bus: *mut pci_bus) -> *mut pci_host_bridge {
        unsafe { &raw mut (*bus).host }
    }

    pub unsafe fn pci_rebar_get_possible_sizes(dev: *mut pci_dev, bar: usize) -> u64 {
        assert_eq!(bar, 1);
        unsafe { (*(*dev).bus).sizes }
    }

    pub unsafe fn pci_rebar_bytes_to_size(bytes: u64) -> i32 {
        assert!(bytes >= MIB && bytes.is_power_of_two());
        (bytes / MIB).ilog2() as i32
    }

    pub unsafe fn pci_read_config_word(dev: *mut pci_dev, offset: i32, word: *mut u16) -> i32 {
        assert_eq!(offset, PCI_COMMAND);
        unsafe { word.write((*dev).command) };
        0
    }

    pub unsafe fn pci_write_config_word(dev: *mut pci_dev, offset: i32, word: u16) -> i32 {
        assert_eq!(offset, PCI_COMMAND);
        unsafe {
            (*dev).command = word;
            (*(*dev).bus).actions.push(Action::Command(word));
        }
        0
    }

    pub unsafe fn pci_release_resource(dev: *mut pci_dev, bar: usize) {
        assert_eq!(unsafe { (*dev).command }, COMMAND & !PCI_COMMAND_MEMORY);
        unsafe {
            (*bar_resource(dev, bar)).flags |= IORESOURCE_UNSET;
            (*(*dev).bus).actions.push(Action::Release(bar));
        }
    }

    pub unsafe fn pci_resize_resource(
        dev: *mut pci_dev,
        bar: usize,
        size: i32,
        #[cfg(nv_rs_pci_resize_exclude)] exclude: u32,
    ) -> i32 {
        #[cfg(nv_rs_pci_resize_exclude)]
        assert_eq!(exclude, 0);
        assert_eq!(bar, 1);
        assert_eq!(unsafe { (*dev).command }, COMMAND & !PCI_COMMAND_MEMORY);
        let bus = unsafe { &mut *(*dev).bus };
        bus.actions.push(Action::Resize(size));
        if bus.resize_error == Some(size) {
            return -5;
        }
        if size > bus.limit {
            return -(ENOSPC as i32);
        }
        unsafe { (*bar_resource(dev, bar)).len = MIB << size };
        0
    }

    pub unsafe fn pci_assign_unassigned_bus_resources(bus: *mut pci_bus) {
        let bus = unsafe { &mut *bus };
        assert_eq!(
            unsafe { (*bus.owner).command },
            COMMAND & !PCI_COMMAND_MEMORY
        );
        bus.actions.push(Action::Assign);
        for bar in [1, 3] {
            if bus.fail_assign != Some(bar) {
                unsafe { (*bar_resource(bus.owner, bar)).flags &= !IORESOURCE_UNSET };
            }
        }
        if bus.fail_once {
            bus.fail_assign = None;
        }
    }

    pub unsafe fn _dev_info(dev: *mut device, _message: *const c_char) {
        unsafe { (*dev).infos += 1 };
    }

    pub unsafe fn warn_with_error(dev: *mut device, message: *const c_char, error: i32) {
        assert!(!message.is_null());
        unsafe { (*dev).warnings.push(Some(error)) };
    }

    pub unsafe fn _dev_warn(dev: *mut device, message: *const c_char) {
        assert!(!message.is_null());
        unsafe { (*dev).warnings.push(None) };
    }
}

struct Fixture {
    dev: pci_dev,
    bus: pci_bus,
    child: resource,
}

impl Fixture {
    fn new() -> Self {
        let mut resources = [resource::default(); 4];
        resources[1].len = 256 * MIB;
        resources[1].flags = bindings::IORESOURCE_MEM | bindings::IORESOURCE_MEM_64;
        resources[3].len = 32 * MIB;
        resources[3].flags = bindings::IORESOURCE_MEM;
        Self {
            dev: pci_dev {
                is_physfn: false,
                resource: resources,
                bus: ptr::null_mut(),
                dev: bindings::device::default(),
                command: COMMAND,
            },
            bus: pci_bus {
                owner: ptr::null_mut(),
                host: bindings::pci_host_bridge::default(),
                sizes: (1 << 8) | (1 << 12) | (1 << 14),
                limit: i32::MAX,
                resize_error: None,
                fail_assign: None,
                fail_once: false,
                actions: Vec::new(),
            },
            child: resource::default(),
        }
    }

    fn run(&mut self, vga: bool) {
        self.dev.bus = &raw mut self.bus;
        self.bus.owner = &raw mut self.dev;
        if vga {
            VGA_DEFAULT.set(self.bus.owner.cast());
        }
        rebar::resize_bar1(self.bus.owner).unwrap();
        VGA_DEFAULT.set(ptr::null_mut());
        assert_eq!(self.dev.command, COMMAND);
    }

    fn assert_untouched(&self, infos: usize) {
        assert!(self.bus.actions.is_empty());
        assert_eq!(self.dev.resource[1].len, 256 * MIB);
        assert_eq!(self.dev.dev.infos, infos);
        assert!(self.dev.dev.warnings.is_empty());
    }

    fn assert_resize_actions(&self, changes: &[Action]) {
        let actions = &self.bus.actions;
        assert_eq!(
            actions.first(),
            Some(&Action::Command(COMMAND & !PCI_COMMAND_MEMORY))
        );
        assert_eq!(actions[1..3], [Action::Release(1), Action::Release(3)]);
        assert_eq!(&actions[3..actions.len() - 1], changes);
        assert_eq!(actions.last(), Some(&Action::Command(COMMAND)));
    }

    fn assert_assigned(&self, bytes: u64) {
        assert_eq!(self.dev.resource[1].len, bytes);
        assert_eq!(self.dev.resource[1].flags & IORESOURCE_UNSET, 0);
        assert_eq!(self.dev.resource[3].flags & IORESOURCE_UNSET, 0);
        assert!(self.dev.dev.warnings.is_empty());
    }
}

#[test]
fn preserves_sriov_firmware_bar1() {
    for size in [256, 4096, 16384] {
        let mut f = Fixture::new();
        f.dev.is_physfn = true;
        f.dev.resource[1].len = size * MIB;
        f.run(false);
        assert!(f.bus.actions.is_empty());
        f.assert_assigned(size * MIB);
    }
}

#[test]
fn skips_boot_vga() {
    let mut f = Fixture::new();
    f.run(true);
    f.assert_untouched(1);
}

#[cfg(nv_rs_pci_has_video_is_primary)]
#[test]
fn skips_video_primary() {
    let mut f = Fixture::new();
    f.dev.dev.video_primary = true;
    f.run(false);
    f.assert_untouched(1);
}

#[test]
fn skips_claimed_framebuffer_on_bar1_or_bar3() {
    for bar in [1, 3] {
        let mut f = Fixture::new();
        f.dev.resource[bar].child = &raw mut f.child;
        f.run(false);
        f.assert_untouched(1);
    }
}

#[test]
fn skips_firmware_preserved_host_bridge() {
    let mut f = Fixture::new();
    f.bus.host.preserve = true;
    f.run(false);
    f.assert_untouched(0);
}

#[test]
fn falls_back_to_next_supported_size_on_enospc() {
    let mut f = Fixture::new();
    f.bus.limit = 12;
    f.run(false);
    f.assert_resize_actions(&[Action::Resize(14), Action::Resize(12), Action::Assign]);
    f.assert_assigned(4096 * MIB);
}

#[test]
fn restores_original_size_if_bar1_or_bar3_stays_unassigned() {
    for bar in [1, 3] {
        let mut f = Fixture::new();
        f.bus.fail_assign = Some(bar);
        f.bus.fail_once = true;
        f.run(false);
        f.assert_resize_actions(&[
            Action::Resize(14),
            Action::Assign,
            #[cfg(not(nv_rs_pci_resize_exclude))]
            Action::Release(if bar == 1 { 3 } else { 1 }),
            Action::Resize(8),
            Action::Assign,
        ]);
        f.assert_assigned(256 * MIB);
    }
}

#[test]
fn warns_if_original_size_cannot_be_restored_and_bar1_stays_unassigned() {
    let mut f = Fixture::new();
    f.bus.fail_assign = Some(1);
    f.bus.resize_error = Some(8);
    f.run(false);
    f.assert_resize_actions(&[
        Action::Resize(14),
        Action::Assign,
        #[cfg(not(nv_rs_pci_resize_exclude))]
        Action::Release(3),
        Action::Resize(8),
        Action::Assign,
    ]);
    assert_ne!(f.dev.resource[1].flags & IORESOURCE_UNSET, 0);
    assert_eq!(f.dev.dev.warnings, [Some(-5), None]);
}
