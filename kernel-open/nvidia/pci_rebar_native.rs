// SPDX-License-Identifier: MIT

//! PCI primary-display detection and BAR1 resize policy.

use super::bindings;
#[cfg(not(nv_rs_pci_edu))]
use super::{c_ulong, resource, resource_flags, resource_len};

#[cfg(not(any(nv_rs_rebar_host, nv_rs_pci_edu)))]
use kernel::module_param::KernelParam;

pub(super) fn is_primary(dev: *mut bindings::pci_dev) -> bool {
    unsafe extern "C" {
        #[cfg(all(
            any(target_arch = "x86_64", nv_rs_rebar_host),
            nv_rs_pci_has_video_is_primary
        ))]
        fn video_is_primary_device(dev: *mut core::ffi::c_void) -> bool;
        #[cfg(all(any(target_arch = "x86_64", nv_rs_rebar_host), CONFIG_VGA_ARB))]
        fn vga_default_device() -> *mut core::ffi::c_void;
    }

    #[cfg(all(
        any(target_arch = "x86_64", nv_rs_rebar_host),
        nv_rs_pci_has_video_is_primary
    ))]
    if unsafe { video_is_primary_device((&raw mut (*dev).dev).cast()) } {
        return true;
    }
    #[cfg(all(any(target_arch = "x86_64", nv_rs_rebar_host), CONFIG_VGA_ARB))]
    {
        return unsafe { vga_default_device() } == dev.cast();
    }
    #[cfg(not(all(any(target_arch = "x86_64", nv_rs_rebar_host), CONFIG_VGA_ARB)))]
    {
        let _ = dev;
        false
    }
}

#[cfg(not(any(nv_rs_rebar_host, nv_rs_pci_edu)))]
static mut RESIZE: bool = true;

#[cfg(not(any(nv_rs_rebar_host, nv_rs_pci_edu)))]
#[used(compiler)]
#[link_section = "__param"]
static RESIZE_PARAM: KernelParam = KernelParam::new(bindings::kernel_param {
    name: c"enable_resizable_bar".as_ptr().cast(),
    mod_: &raw mut bindings::__this_module,
    ops: &raw const bindings::param_ops_bool,
    perm: 0o444,
    level: -1,
    flags: 0,
    __bindgen_anon_1: bindings::kernel_param__bindgen_ty_1 {
        arg: (&raw mut RESIZE).cast(),
    },
});

#[cfg(not(any(nv_rs_rebar_host, nv_rs_pci_edu)))]
macro_rules! info {
    ($id:ident, $value:literal) => {
        #[used(compiler)]
        #[link_section = ".modinfo"]
        static $id: [u8; concat!($value, "\0").len()] =
            unsafe { *concat!($value, "\0").as_bytes().as_ptr().cast() };
    };
}

#[cfg(not(any(nv_rs_rebar_host, nv_rs_pci_edu)))]
info!(TYPE, "parmtype=enable_resizable_bar:bool");
#[cfg(not(any(nv_rs_rebar_host, nv_rs_pci_edu)))]
info!(DESC, "parm=enable_resizable_bar:Automatically resize PCIe BAR1 to the largest supported ReBAR aperture (default: 1; skipped on primary boot display or framebuffer-claimed BAR1)");

#[cfg(not(nv_rs_pci_edu))]
fn largest(sizes: u64) -> i32 {
    31i32.wrapping_sub((sizes as u32).leading_zeros() as i32)
}

#[cfg(not(nv_rs_pci_edu))]
fn resize(dev: *mut bindings::pci_dev, size: i32) -> i32 {
    unsafe {
        #[cfg(nv_rs_pci_resize_exclude)]
        {
            bindings::pci_resize_resource(dev, 1, size, 0)
        }
        #[cfg(not(nv_rs_pci_resize_exclude))]
        {
            bindings::pci_resize_resource(dev, 1, size)
        }
    }
}

#[cfg(not(nv_rs_pci_edu))]
fn unassigned(dev: *mut bindings::pci_dev, bar: usize) -> bool {
    resource_flags(dev, bar) & bindings::IORESOURCE_UNSET as c_ulong != 0
}

#[cfg(not(nv_rs_pci_edu))]
unsafe fn warn_restore_failed(device: *mut bindings::device, error: i32) {
    let message = c"nvdriver: failed to restore original BAR1 size (%d)\n";
    #[cfg(not(nv_rs_rebar_host))]
    unsafe {
        bindings::_dev_warn(device, message.as_ptr().cast(), error)
    };
    #[cfg(nv_rs_rebar_host)]
    unsafe {
        bindings::warn_with_error(device, message.as_ptr(), error)
    };
}

#[cfg(not(nv_rs_pci_edu))]
pub(super) fn resize_bar1(dev: *mut bindings::pci_dev) {
    #[cfg(not(any(nv_rs_rebar_host, nv_rs_pci_edu)))]
    if !unsafe { RESIZE } {
        return;
    }
    let len = resource_len(dev, 1);
    if len == 0 {
        return;
    }
    let mut sizes = unsafe { bindings::pci_rebar_get_possible_sizes(dev, 1) };
    if sizes == 0 {
        return;
    }
    let mut requested = largest(sizes);
    let old = unsafe { bindings::pci_rebar_bytes_to_size(len) };
    let bus = unsafe { (*dev).bus };
    let host = unsafe { bindings::pci_find_host_bridge(bus) };
    if old < 0
        || requested <= old
        || (!host.is_null() && unsafe { bindings::pci_host_bridge::preserve_config_raw(host) != 0 })
    {
        return;
    }
    let device = unsafe { &raw mut (*dev).dev };
    if is_primary(dev)
        || unsafe { !(*resource(dev, 1)).child.is_null() || !(*resource(dev, 3)).child.is_null() }
    {
        unsafe {
            bindings::_dev_info(
                device,
                c"nvdriver: skipping BAR1 ReBAR resize on active primary/framebuffer GPU\n"
                    .as_ptr()
                    .cast(),
            )
        };
        return;
    }

    let command_reg = bindings::PCI_COMMAND as i32;
    let mut command = 0;
    let release_bar3 = resource_len(dev, 3) != 0 && !unassigned(dev, 3);
    unsafe {
        bindings::pci_read_config_word(dev, command_reg, &mut command);
        bindings::pci_write_config_word(
            dev,
            command_reg,
            command & !(bindings::PCI_COMMAND_MEMORY as u16),
        );
        bindings::pci_release_resource(dev, 1);
        if release_bar3 {
            bindings::pci_release_resource(dev, 3);
        }
    }

    let resized = loop {
        let rc = resize(dev, requested);
        if rc == 0 {
            break requested != old;
        }
        if rc != -(bindings::ENOSPC as i32) || requested <= old {
            break false;
        }
        sizes &= !(1u64.wrapping_shl(requested as u32));
        if sizes == 0 {
            break false;
        }
        requested = largest(sizes);
        if requested <= old {
            break false;
        }
    };

    unsafe { bindings::pci_assign_unassigned_bus_resources(bus) };
    if unassigned(dev, 1) || (release_bar3 && unassigned(dev, 3)) {
        if resized {
            let rc = resize(dev, old);
            unsafe {
                if rc != 0 {
                    warn_restore_failed(device, rc);
                }
                bindings::pci_assign_unassigned_bus_resources(bus);
            }
        }
        if unassigned(dev, 1) {
            unsafe {
                bindings::_dev_warn(
                    device,
                    c"nvdriver: BAR1 remained unassigned after ReBAR resize attempt\n"
                        .as_ptr()
                        .cast(),
                )
            };
        }
    }
    unsafe { bindings::pci_write_config_word(dev, command_reg, command) };
}
