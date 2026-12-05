//! Compile-time sizes, alignments and offsets of the shipped ioctl declarations.
#![no_std]

use core::mem::{align_of, offset_of, size_of};

#[allow(non_camel_case_types, non_snake_case)]
mod stock {
    include!(env!("NV_RS_COMPAT_BINDINGS"));
}

use stock::*;

#[used]
#[unsafe(link_section = ".rodata.compat_layout")]
static COMPAT_LAYOUT: [u32; 33] = [
    size_of::<*const ()>() as u32,
    size_of::<nv_ioctl_xfer_t>() as u32,
    align_of::<nv_ioctl_xfer_t>() as u32,
    offset_of!(nv_ioctl_xfer_t, ptr) as u32,
    size_of::<nv_ioctl_card_info_t>() as u32,
    align_of::<nv_ioctl_card_info_t>() as u32,
    offset_of!(nv_ioctl_card_info_t, reg_address) as u32,
    offset_of!(nv_ioctl_card_info_t, minor_number) as u32,
    size_of::<NVOS00_PARAMETERS>() as u32,
    align_of::<NVOS00_PARAMETERS>() as u32,
    offset_of!(NVOS00_PARAMETERS, status) as u32,
    size_of::<NVOS21_PARAMETERS>() as u32,
    align_of::<NVOS21_PARAMETERS>() as u32,
    offset_of!(NVOS21_PARAMETERS, pAllocParms) as u32,
    offset_of!(NVOS21_PARAMETERS, paramsSize) as u32,
    offset_of!(NVOS21_PARAMETERS, status) as u32,
    size_of::<NVOS54_PARAMETERS>() as u32,
    align_of::<NVOS54_PARAMETERS>() as u32,
    offset_of!(NVOS54_PARAMETERS, params) as u32,
    offset_of!(NVOS54_PARAMETERS, paramsSize) as u32,
    offset_of!(NVOS54_PARAMETERS, status) as u32,
    size_of::<NVOS64_PARAMETERS>() as u32,
    align_of::<NVOS64_PARAMETERS>() as u32,
    offset_of!(NVOS64_PARAMETERS, pAllocParms) as u32,
    offset_of!(NVOS64_PARAMETERS, pRightsRequested) as u32,
    offset_of!(NVOS64_PARAMETERS, paramsSize) as u32,
    offset_of!(NVOS64_PARAMETERS, status) as u32,
    size_of::<nv_ioctl_rm_api_version_t>() as u32,
    align_of::<nv_ioctl_rm_api_version_t>() as u32,
    size_of::<nv_ioctl_alloc_os_event_t>() as u32,
    align_of::<nv_ioctl_alloc_os_event_t>() as u32,
    size_of::<nv_ioctl_free_os_event_t>() as u32,
    align_of::<nv_ioctl_free_os_event_t>() as u32,
];
