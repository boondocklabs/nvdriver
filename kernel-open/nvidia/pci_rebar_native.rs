// SPDX-License-Identifier: MIT

//! PCI primary-display detection and BAR1 resize policy.

use super::bindings;
use super::{c_ulong, resource_flags};
#[cfg(not(nv_rs_pci_edu))]
use super::{resource, resource_len};

#[cfg(not(any(nv_rs_rebar_host, nv_rs_pci_edu)))]
use kernel::module_param::KernelParam;

/// GPU apertures, whose Linux resource slots depend on preceding BAR widths.
#[derive(Clone, Copy)]
pub(crate) enum GpuBar {
    Video,
    Instance,
}

impl GpuBar {
    pub(crate) fn resource_index(self, dev: *mut bindings::pci_dev) -> usize {
        let after = |index| {
            index + 1 + usize::from(resource_flags(dev, index) & bindings::IORESOURCE_MEM_64 as c_ulong != 0)
        };
        let video = after(0);
        match self {
            Self::Video => video,
            Self::Instance => after(video),
        }
    }
}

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
pub(crate) fn resize_enabled() -> bool {
    // This module parameter is read-only after module initialization.
    unsafe { RESIZE }
}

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
fn resize(dev: *mut bindings::pci_dev, bar: usize, size: i32) -> i32 {
    unsafe {
        #[cfg(nv_rs_pci_resize_exclude)]
        {
            bindings::pci_resize_resource(dev, bar as _, size, 0)
        }
        #[cfg(not(nv_rs_pci_resize_exclude))]
        {
            bindings::pci_resize_resource(dev, bar as _, size)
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
#[derive(Clone, Copy)]
struct SavedBar {
    index: usize,
    flags: c_ulong,
    bytes: u64,
}

#[cfg(not(nv_rs_pci_edu))]
impl SavedBar {
    fn read(dev: *mut bindings::pci_dev, index: usize) -> Self {
        Self { index, flags: resource_flags(dev, index), bytes: resource_len(dev, index) }
    }

    fn restore_cleared(self, dev: *mut bindings::pci_dev) {
        if self.bytes == 0 || self.flags & bindings::IORESOURCE_MEM as c_ulong == 0 {
            return;
        }
        let entry = resource(dev, self.index);
        // Assignment can clear the flag word, including the 64-bit BAR bit.
        unsafe {
            if (*entry).flags == 0 {
                (*entry).flags = (self.flags & !(bindings::IORESOURCE_BUSY as c_ulong))
                    | bindings::IORESOURCE_UNSET as c_ulong;
                (*entry).start = 0;
                (*entry).end = self.bytes - 1;
            }
        }
    }
}

#[cfg(not(nv_rs_pci_edu))]
fn assign_resources(dev: *mut bindings::pci_dev, bars: [SavedBar; 2]) {
    unsafe { bindings::pci_assign_unassigned_bus_resources((*dev).bus) };
    for bar in bars {
        bar.restore_cleared(dev);
    }
}

#[cfg(not(nv_rs_pci_edu))]
pub(super) fn resize_bar1(dev: *mut bindings::pci_dev) -> Result<(), i32> {
    #[cfg(not(any(nv_rs_rebar_host, nv_rs_pci_edu)))]
    if !unsafe { RESIZE } {
        return Ok(());
    }
    // Firmware BAR1 placement on a visible PF leaves room for the VF BARs.
    // Preserve it even when those resources have not yet been assigned.
    #[cfg(any(CONFIG_PCI_IOV, nv_rs_rebar_host))]
    // SAFETY: the PCI probe owns a live device for this resize attempt.
    if unsafe { bindings::pci_dev::is_physfn_raw(dev) != 0 } {
        return Ok(());
    }
    let video = GpuBar::Video.resource_index(dev);
    let instance = GpuBar::Instance.resource_index(dev);
    let len = resource_len(dev, video);
    if len == 0 {
        return Ok(());
    }
    let mut sizes = unsafe { bindings::pci_rebar_get_possible_sizes(dev, video as _) };
    if sizes == 0 {
        return Ok(());
    }
    let mut requested = largest(sizes);
    let old = unsafe { bindings::pci_rebar_bytes_to_size(len) };
    let bus = unsafe { (*dev).bus };
    let host = unsafe { bindings::pci_find_host_bridge(bus) };
    if old < 0
        || requested <= old
        || (!host.is_null() && unsafe { bindings::pci_host_bridge::preserve_config_raw(host) != 0 })
    {
        return Ok(());
    }
    let device = unsafe { &raw mut (*dev).dev };
    if is_primary(dev)
        || unsafe { !(*resource(dev, video)).child.is_null() || !(*resource(dev, instance)).child.is_null() }
    {
        unsafe {
            bindings::_dev_info(
                device,
                c"nvdriver: skipping BAR1 ReBAR resize on active primary/framebuffer GPU\n"
                    .as_ptr()
                    .cast(),
            )
        };
        return Ok(());
    }

    let command_reg = bindings::PCI_COMMAND as i32;
    let mut command = 0;
    let release_bar3 = resource_len(dev, instance) != 0 && !unassigned(dev, instance);
    let mut video_saved = SavedBar::read(dev, video);
    let instance_saved = SavedBar::read(dev, instance);
    unsafe {
        if bindings::pci_read_config_word(dev, command_reg, &mut command) != 0
            || bindings::pci_write_config_word(
                dev,
                command_reg,
                command & !(bindings::PCI_COMMAND_MEMORY as u16),
            ) != 0
        {
            return Ok(());
        }
        bindings::pci_release_resource(dev, video as _);
        if release_bar3 {
            bindings::pci_release_resource(dev, instance as _);
        }
    }

    let resized = loop {
        let rc = resize(dev, video, requested);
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

    if resized {
        video_saved.bytes = 1u64 << (requested + 20);
    }
    assign_resources(dev, [video_saved, instance_saved]);
    if unassigned(dev, video) || (release_bar3 && unassigned(dev, instance)) {
        if resized {
            #[cfg(not(nv_rs_pci_resize_exclude))]
            unsafe {
                if !unassigned(dev, video) {
                    bindings::pci_release_resource(dev, video as _);
                }
                if release_bar3 && !unassigned(dev, instance) {
                    bindings::pci_release_resource(dev, instance as _);
                }
            }
            let rc = resize(dev, video, old);
            if rc == 0 {
                video_saved.bytes = len;
            } else {
                unsafe { warn_restore_failed(device, rc) };
            }
            assign_resources(dev, [video_saved, instance_saved]);
        }
        if unassigned(dev, video) {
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
    if unsafe { bindings::pci_write_config_word(dev, command_reg, command) } != 0 {
        return Err(-(bindings::EIO as i32));
    }
    Ok(())
}
