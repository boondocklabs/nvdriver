// SPDX-License-Identifier: MIT
//! Read-only PCI binding state. Driver core drains dev_groups before remove.

use super::*;
use crate::{gpu, gpu_owner_native::Owner, rmapi_ioctl_native::rmapi_kernel_init as init};
use kernel::bindings as b;

macro_rules! driver_attribute {
    ($attr:ident, $name:literal, $fmt:literal, $value:expr) => {
        static mut $attr: b::driver_attribute = {
            unsafe extern "C" fn show(_: *mut b::device_driver, buf: *mut c_char) -> isize {
                // SAFETY: sysfs supplies its page buffer. RM registration outlives PCI.
                unsafe {
                    b::sysfs_emit(buf, concat!($fmt, "\n\0").as_ptr().cast(), $value) as isize
                }
            }
            b::driver_attribute {
                attr: b::attribute {
                    name: concat!($name, "\0").as_ptr().cast(),
                    mode: 0o444,
                    // SAFETY: optional kernel attribute metadata starts zeroed.
                    ..unsafe { MaybeUninit::zeroed().assume_init() }
                },
                show: Some(show),
                store: None,
            }
        };
    };
}

driver_attribute!(
    PROFILE,
    "selected_profile",
    "%s",
    init::selected_profile().as_ptr()
);
driver_attribute!(
    MAJOR,
    "configured_major_supported",
    "%d",
    i32::from(crate::rmapi_node::nv_rs_rmapi_driver_version_supported())
);
driver_attribute!(
    NODES,
    "standard_nodes_registered",
    "%d",
    i32::from(init::nv_rs_rmapi_owns_standard_nodes())
);
driver_attribute!(
    PROCFS,
    "owns_nvidia_procfs",
    "%d",
    i32::from(init::owns_nvidia_procfs())
);

driver_attribute!(
    CLAIMS,
    "retained_dma_claims",
    "%u",
    crate::retained_native::pending_count()
);

enum Field {
    Chip,
    Diagnostic,
    RuntimePm,
    ResumeFailed,
    Resumes,
    Recovering,
    Worker,
    Bar1,
    Seq,
    Total,
    Heap,
    Free,
    Largest,
}

impl Field {
    unsafe fn show(self, owner: *mut Owner, buf: *mut c_char) -> isize {
        // SAFETY: sysfs drains reads before remove can release the GPU owner.
        unsafe {
            let Some(gpu) = crate::gpu_owner_native::nv_rs_gpu_owner_state(owner)
                .cast::<gpu::KernelGpu>()
                .as_ref()
            else {
                return ENODEV as isize;
            };
            let Some(owner) = owner.as_ref() else {
                return ENODEV as isize;
            };
            let value = match self {
                Self::Chip => {
                    return b::sysfs_emit(
                        buf,
                        c"0x%x\n".as_ptr().cast(),
                        gpu::nv_rs_gpu_chip_id(gpu),
                    ) as isize
                }
                Self::Worker => {
                    return b::sysfs_emit(
                        buf,
                        c"%s\n".as_ptr().cast(),
                        owner.worker_state().as_ptr(),
                    ) as isize
                }
                Self::Diagnostic => u64::from(gpu::nv_rs_gpu_is_diagnostic_only(gpu)),
                Self::RuntimePm => u64::from(crate::pci_adapter_native::rtd3::delay().is_some()),
                Self::ResumeFailed => u64::from(gpu::nv_rs_gpu_pm_has_resume_failed(gpu)),
                Self::Resumes => u64::from(gpu::nv_rs_gpu_pm_resume_count(gpu)),
                Self::Recovering => u64::from(owner.recovering()),
                Self::Bar1 => {
                    let Some(bytes) = owner.bar1_static_bytes() else {
                        return -(b::ENODATA as isize);
                    };
                    bytes
                }
                _ => {
                    let Some(sample) = owner.client_vram() else {
                        return -(b::ENODATA as isize);
                    };
                    match self {
                        Self::Seq => sample.revision,
                        Self::Total => sample.bytes.effective_total,
                        Self::Heap => sample.bytes.heap_total,
                        Self::Free => sample.bytes.heap_free,
                        Self::Largest => sample.bytes.largest_free,
                        _ => return -(b::EINVAL as isize),
                    }
                }
            };
            b::sysfs_emit(buf, c"%llu\n".as_ptr().cast(), value) as isize
        }
    }
}

macro_rules! field {
    ($attr:ident, $name:literal, $field:ident) => {
        static mut $attr: b::device_attribute = {
            unsafe extern "C" fn show(
                dev: *mut b::device,
                _: *mut b::device_attribute,
                buf: *mut c_char,
            ) -> isize {
                // SAFETY: PCI device and driver data are pinned for sysfs.
                unsafe { Field::$field.show(b::dev_get_drvdata(dev).cast(), buf) }
            }
            b::device_attribute {
                attr: b::attribute {
                    name: concat!($name, "\0").as_ptr().cast(),
                    mode: 0o444,
                    // SAFETY: optional kernel attribute metadata starts zeroed.
                    ..unsafe { MaybeUninit::zeroed().assume_init() }
                },
                __bindgen_anon_1: b::device_attribute__bindgen_ty_1 { show: Some(show) },
                // SAFETY: no store callback on read-only files.
                ..unsafe { MaybeUninit::zeroed().assume_init() }
            }
        };
    };
}
field!(CHIP, "chip_id", Chip);
field!(DIAGNOSTIC, "diagnostic_only", Diagnostic);
field!(RUNTIME_PM, "rtd3_armed", RuntimePm);
field!(RESUME_FAILED, "system_resume_failed", ResumeFailed);
field!(RESUMES, "resume_count", Resumes);
field!(AER, "aer_recovering", Recovering);
field!(WORKER, "worker_state", Worker);
field!(BAR1, "bar1_static_bytes", Bar1);
field!(SEQ, "vram_snapshot_seq", Seq);
field!(TOTAL, "vram_total_bytes", Total);
field!(HEAP, "vram_heap_total_bytes", Heap);
field!(FREE, "vram_heap_free_bytes", Free);
field!(LARGEST, "vram_largest_free_bytes", Largest);

unsafe extern "C" fn visible(
    kobj: *mut b::kobject,
    attr: *mut b::attribute,
    index: i32,
) -> b::umode_t {
    // SAFETY: the device kobject belongs to this PCI driver's bound function.
    unsafe {
        let device = kobj
            .byte_sub(core::mem::offset_of!(b::device, kobj))
            .cast::<b::device>();
        let pci = device
            .byte_sub(core::mem::offset_of!(b::pci_dev, dev))
            .cast::<b::pci_dev>();
        if index >= 8 && !has_vram_publisher((*pci).vendor, (*pci).device) {
            return 0;
        }
        (*attr).mode
    }
}

pub(super) fn has_vram_publisher(vendor: u16, device: u16) -> bool {
    vendor == 0x10de && matches!(device, 0x1dba | 0x1db4)
}

// SAFETY: all attributes and groups are static and immutable after registration.
static mut DRIVER_ATTRS: [*mut b::attribute; 6] = unsafe {
    [
        &raw mut PROFILE.attr,
        &raw mut MAJOR.attr,
        &raw mut NODES.attr,
        &raw mut PROCFS.attr,
        &raw mut CLAIMS.attr,
        ptr::null_mut(),
    ]
};
// SAFETY: the VRAM-only entries are the final five, matching visible().
static mut DEVICE_ATTRS: [*mut b::attribute; 14] = unsafe {
    [
        &raw mut CHIP.attr,
        &raw mut DIAGNOSTIC.attr,
        &raw mut RUNTIME_PM.attr,
        &raw mut RESUME_FAILED.attr,
        &raw mut RESUMES.attr,
        &raw mut AER.attr,
        &raw mut WORKER.attr,
        &raw mut BAR1.attr,
        &raw mut SEQ.attr,
        &raw mut TOTAL.attr,
        &raw mut HEAP.attr,
        &raw mut FREE.attr,
        &raw mut LARGEST.attr,
        ptr::null_mut(),
    ]
};
static mut DRIVER_GROUP: b::attribute_group = b::attribute_group {
    __bindgen_anon_2: b::attribute_group__bindgen_ty_2 {
        attrs: (&raw mut DRIVER_ATTRS).cast(),
    },
    // SAFETY: remaining fields are optional pointers and callbacks.
    ..unsafe { MaybeUninit::zeroed().assume_init() }
};
static mut DEVICE_GROUP: b::attribute_group = b::attribute_group {
    name: c"nvdriver".as_ptr().cast(),
    __bindgen_anon_1: b::attribute_group__bindgen_ty_1 {
        is_visible: Some(visible),
    },
    __bindgen_anon_2: b::attribute_group__bindgen_ty_2 {
        attrs: (&raw mut DEVICE_ATTRS).cast(),
    },
    // SAFETY: remaining fields are optional pointers and callbacks.
    ..unsafe { MaybeUninit::zeroed().assume_init() }
};
pub(super) static mut DRIVERS: [*const b::attribute_group; 2] =
    [&raw const DRIVER_GROUP, ptr::null()];
pub(super) static mut DEVICES: [*const b::attribute_group; 2] =
    [&raw const DEVICE_GROUP, ptr::null()];
