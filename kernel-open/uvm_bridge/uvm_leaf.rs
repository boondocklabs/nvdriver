// SPDX-License-Identifier: MIT
//! Stock UVM ABI forwarding for operations without bridge-owned resources.

use super::{
    abi::{self, *},
    handle, pointer,
};
use core::ffi::c_void;

unsafe extern "C" {
    fn nv_rs_uvm_iface_session_destroy(session: u64) -> u32;
    fn nv_rs_uvm_iface_get_p2p_caps(dev_a: u64, dev_b: u64, out_caps: *mut c_void) -> u32;
    fn nv_rs_uvm_iface_pma_register_eviction_callbacks(cookie: usize) -> u32;
    fn nv_rs_uvm_iface_pma_unregister_eviction_callbacks();
    fn nv_rs_uvm_iface_pma_pin_pages(
        pma: u64,
        pages_ptr: *const u64,
        page_count: usize,
        page_size: u64,
    ) -> u32;
    fn nv_rs_uvm_iface_pma_free_pages(
        pma: u64,
        pages_ptr: *const u64,
        page_count: usize,
        page_size: u64,
    ) -> u32;
    fn nv_rs_uvm_iface_memory_cpu_unmap(va_space: u64, cpu_ptr: u64) -> u32;
    fn nv_rs_uvm_iface_query_caps(device: u64, out_caps: *mut c_void) -> u32;
    fn nv_rs_uvm_iface_query_copy_engines_caps(device: u64, out_caps: *mut c_void) -> u32;
    fn nv_rs_uvm_iface_service_device_interrupts_rm(device: u64) -> u32;
    fn nv_rs_uvm_iface_unset_page_directory(va_space: u64) -> u32;
    fn nv_rs_uvm_iface_dup_allocation(
        src_va_space: u64,
        src_address: u64,
        dst_va_space: u64,
        dst_va_alignment: u64,
        dst_address_out: *mut u64,
    ) -> u32;
    fn nv_rs_uvm_iface_free_duped_handle(device: u64, duped_handle: u32) -> u32;
    fn nv_rs_uvm_iface_get_fb_info(device: u64, out_info: *mut c_void) -> u32;
    fn nv_rs_uvm_iface_get_ecc_info(device: u64, out_info: *mut c_void) -> u32;
    fn nv_rs_uvm_iface_own_page_fault_intr(device: u64, own: bool) -> u32;
    fn nv_rs_uvm_iface_init_access_cntr_info(device: u64, out_info: *mut c_void) -> u32;
    fn nv_rs_uvm_iface_destroy_fault_info(device: u64) -> u32;
    fn nv_rs_uvm_iface_get_nvlink_info(device: u64, out_info: *mut c_void) -> u32;
    fn nv_rs_uvm_iface_p2p_object_create(dev1: u64, dev2: u64, p2p_handle_out: *mut u32) -> u32;
    fn nv_rs_uvm_iface_p2p_object_destroy(session: u64, p2p_handle: u32) -> u32;
    fn nv_rs_uvm_iface_release_channel(retained_channel: u64) -> u32;
    fn nv_rs_uvm_iface_stop_channel(retained_channel: u64, immediate: bool) -> u32;
    fn nv_rs_uvm_iface_report_non_replayable_fault(device: u64) -> u32;
    fn nv_rs_uvm_iface_paging_channel_destroy(channel: u64) -> u32;
    fn nv_rs_uvm_iface_paging_channels_map(
        src_va_space: u64,
        src_address: u64,
        device: u64,
        dst_address_out: *mut u64,
    ) -> u32;
    fn nv_rs_uvm_iface_paging_channels_unmap(src_va_space: u64, device: u64) -> u32;
    fn nv_rs_uvm_iface_paging_channel_push_stream(
        channel: u64,
        method_stream: *const u8,
        method_stream_size: usize,
    ) -> u32;
    fn nv_rs_uvm_iface_report_fatal_error(error: u32);
}

const _: unsafe extern "C" fn(uvmGpuSessionHandle) -> NV_STATUS = abi::nvUvmInterfaceSessionDestroy;

#[unsafe(no_mangle)]
unsafe extern "C" fn nvUvmInterfaceSessionDestroy(session: uvmGpuSessionHandle) -> NV_STATUS {
    unsafe { nv_rs_uvm_iface_session_destroy(handle(session)) }
}
export_uvm_symbol!(nvUvmInterfaceSessionDestroy);

const _: unsafe extern "C" fn(
    uvmGpuDeviceHandle,
    uvmGpuDeviceHandle,
    *mut UvmGpuP2PCapsParams,
) -> NV_STATUS = abi::nvUvmInterfaceGetP2PCaps;

#[unsafe(no_mangle)]
unsafe extern "C" fn nvUvmInterfaceGetP2PCaps(
    device1: uvmGpuDeviceHandle,
    device2: uvmGpuDeviceHandle,
    p2p_caps_params: *mut UvmGpuP2PCapsParams,
) -> NV_STATUS {
    unsafe {
        nv_rs_uvm_iface_get_p2p_caps(handle(device1), handle(device2), p2p_caps_params.cast())
    }
}
export_uvm_symbol!(nvUvmInterfaceGetP2PCaps);

const _: unsafe extern "C" fn(
    *mut core::ffi::c_void,
    uvmPmaEvictPagesCallback,
    uvmPmaEvictRangeCallback,
    *mut core::ffi::c_void,
) -> NV_STATUS = abi::nvUvmInterfacePmaRegisterEvictionCallbacks;

// Both callbacks are nullable. These encodings reproduce the callback
// types in Clang's normalized PMA registration signature, whose S entries
// refer to types already emitted in that signature.
#[repr(transparent)]
#[cfg_attr(
    any(nv_rs_uvm_kcfi, CONFIG_CFI),
    cfi_encoding = "PFS_S0_u3u64PS1_S_S1_S1_23UvmPmaGpuMemoryType_tagE"
)]
struct PmaEvictPages(*mut c_void);

#[repr(transparent)]
#[cfg_attr(any(nv_rs_uvm_kcfi, CONFIG_CFI), cfi_encoding = "PFS_S0_S1_S1_S3_E")]
struct PmaEvictRange(*mut c_void);

#[unsafe(no_mangle)]
unsafe extern "C" fn nvUvmInterfacePmaRegisterEvictionCallbacks(
    _pma: *mut c_void,
    evict_pages: PmaEvictPages,
    _evict_range: PmaEvictRange,
    _callback_data: *mut c_void,
) -> NV_STATUS {
    unsafe { nv_rs_uvm_iface_pma_register_eviction_callbacks(evict_pages.0.expose_provenance()) }
}
export_uvm_symbol!(nvUvmInterfacePmaRegisterEvictionCallbacks);

const _: unsafe extern "C" fn(*mut core::ffi::c_void) =
    abi::nvUvmInterfacePmaUnregisterEvictionCallbacks;

#[unsafe(no_mangle)]
unsafe extern "C" fn nvUvmInterfacePmaUnregisterEvictionCallbacks(_pma: *mut core::ffi::c_void) {
    unsafe { nv_rs_uvm_iface_pma_unregister_eviction_callbacks() };
}
export_uvm_symbol!(nvUvmInterfacePmaUnregisterEvictionCallbacks);

const _: unsafe extern "C" fn(
    *mut core::ffi::c_void,
    *mut NvU64,
    NvLength,
    NvU64,
    NvU32,
) -> NV_STATUS = abi::nvUvmInterfacePmaPinPages;

#[unsafe(no_mangle)]
unsafe extern "C" fn nvUvmInterfacePmaPinPages(
    pma: *mut core::ffi::c_void,
    pages: *mut NvU64,
    page_count: NvLength,
    page_size: NvU64,
    _flags: NvU32,
) -> NV_STATUS {
    unsafe { nv_rs_uvm_iface_pma_pin_pages(handle(pma), pages, page_count as usize, page_size) }
}
export_uvm_symbol!(nvUvmInterfacePmaPinPages);

const _: unsafe extern "C" fn(*mut core::ffi::c_void, *mut NvU64, NvLength, NvU64, NvU32) =
    abi::nvUvmInterfacePmaFreePages;

#[unsafe(no_mangle)]
unsafe extern "C" fn nvUvmInterfacePmaFreePages(
    pma: *mut core::ffi::c_void,
    pages: *mut NvU64,
    page_count: NvLength,
    page_size: NvU64,
    _flags: NvU32,
) {
    unsafe { nv_rs_uvm_iface_pma_free_pages(handle(pma), pages, page_count as usize, page_size) };
}
export_uvm_symbol!(nvUvmInterfacePmaFreePages);

const _: unsafe extern "C" fn(uvmGpuAddressSpaceHandle, *mut core::ffi::c_void) =
    abi::nvUvmInterfaceMemoryCpuUnMap;

#[unsafe(no_mangle)]
unsafe extern "C" fn nvUvmInterfaceMemoryCpuUnMap(
    va_space: uvmGpuAddressSpaceHandle,
    cpu_ptr: *mut core::ffi::c_void,
) {
    unsafe { nv_rs_uvm_iface_memory_cpu_unmap(handle(va_space), handle(cpu_ptr)) };
}
export_uvm_symbol!(nvUvmInterfaceMemoryCpuUnMap);

const _: unsafe extern "C" fn(uvmGpuDeviceHandle, *mut UvmGpuCaps) -> NV_STATUS =
    abi::nvUvmInterfaceQueryCaps;

#[unsafe(no_mangle)]
unsafe extern "C" fn nvUvmInterfaceQueryCaps(
    device: uvmGpuDeviceHandle,
    caps: *mut UvmGpuCaps,
) -> NV_STATUS {
    unsafe { nv_rs_uvm_iface_query_caps(handle(device), caps.cast()) }
}
export_uvm_symbol!(nvUvmInterfaceQueryCaps);

const _: unsafe extern "C" fn(uvmGpuDeviceHandle, *mut UvmGpuCopyEnginesCaps) -> NV_STATUS =
    abi::nvUvmInterfaceQueryCopyEnginesCaps;

#[unsafe(no_mangle)]
unsafe extern "C" fn nvUvmInterfaceQueryCopyEnginesCaps(
    device: uvmGpuDeviceHandle,
    caps: *mut UvmGpuCopyEnginesCaps,
) -> NV_STATUS {
    unsafe { nv_rs_uvm_iface_query_copy_engines_caps(handle(device), caps.cast()) }
}
export_uvm_symbol!(nvUvmInterfaceQueryCopyEnginesCaps);

const _: unsafe extern "C" fn(uvmGpuDeviceHandle) -> NV_STATUS =
    abi::nvUvmInterfaceServiceDeviceInterruptsRM;

#[unsafe(no_mangle)]
unsafe extern "C" fn nvUvmInterfaceServiceDeviceInterruptsRM(
    device: uvmGpuDeviceHandle,
) -> NV_STATUS {
    unsafe { nv_rs_uvm_iface_service_device_interrupts_rm(handle(device)) }
}
export_uvm_symbol!(nvUvmInterfaceServiceDeviceInterruptsRM);

const _: unsafe extern "C" fn(uvmGpuAddressSpaceHandle) -> NV_STATUS =
    abi::nvUvmInterfaceUnsetPageDirectory;

#[unsafe(no_mangle)]
unsafe extern "C" fn nvUvmInterfaceUnsetPageDirectory(
    va_space: uvmGpuAddressSpaceHandle,
) -> NV_STATUS {
    unsafe { nv_rs_uvm_iface_unset_page_directory(handle(va_space)) }
}
export_uvm_symbol!(nvUvmInterfaceUnsetPageDirectory);

const _: unsafe extern "C" fn(
    uvmGpuAddressSpaceHandle,
    NvU64,
    uvmGpuAddressSpaceHandle,
    NvU64,
    *mut NvU64,
) -> NV_STATUS = abi::nvUvmInterfaceDupAllocation;

#[unsafe(no_mangle)]
unsafe extern "C" fn nvUvmInterfaceDupAllocation(
    src_va_space: uvmGpuAddressSpaceHandle,
    src_address: NvU64,
    dst_va_space: uvmGpuAddressSpaceHandle,
    dst_va_alignment: NvU64,
    dst_address: *mut NvU64,
) -> NV_STATUS {
    unsafe {
        nv_rs_uvm_iface_dup_allocation(
            handle(src_va_space),
            src_address,
            handle(dst_va_space),
            dst_va_alignment,
            dst_address,
        )
    }
}
export_uvm_symbol!(nvUvmInterfaceDupAllocation);

const _: unsafe extern "C" fn(uvmGpuDeviceHandle, NvHandle) -> NV_STATUS =
    abi::nvUvmInterfaceFreeDupedHandle;

#[unsafe(no_mangle)]
unsafe extern "C" fn nvUvmInterfaceFreeDupedHandle(
    device: uvmGpuDeviceHandle,
    h_phys_handle: NvHandle,
) -> NV_STATUS {
    unsafe { nv_rs_uvm_iface_free_duped_handle(handle(device), h_phys_handle) }
}
export_uvm_symbol!(nvUvmInterfaceFreeDupedHandle);

const _: unsafe extern "C" fn(uvmGpuDeviceHandle, *mut UvmGpuFbInfo) -> NV_STATUS =
    abi::nvUvmInterfaceGetFbInfo;

#[unsafe(no_mangle)]
unsafe extern "C" fn nvUvmInterfaceGetFbInfo(
    device: uvmGpuDeviceHandle,
    fb_info: *mut UvmGpuFbInfo,
) -> NV_STATUS {
    unsafe { nv_rs_uvm_iface_get_fb_info(handle(device), fb_info.cast()) }
}
export_uvm_symbol!(nvUvmInterfaceGetFbInfo);

const _: unsafe extern "C" fn(uvmGpuDeviceHandle, *mut UvmGpuEccInfo) -> NV_STATUS =
    abi::nvUvmInterfaceGetEccInfo;

#[unsafe(no_mangle)]
unsafe extern "C" fn nvUvmInterfaceGetEccInfo(
    device: uvmGpuDeviceHandle,
    ecc_info: *mut UvmGpuEccInfo,
) -> NV_STATUS {
    unsafe { nv_rs_uvm_iface_get_ecc_info(handle(device), ecc_info.cast()) }
}
export_uvm_symbol!(nvUvmInterfaceGetEccInfo);

const _: unsafe extern "C" fn(uvmGpuDeviceHandle, NvBool) -> NV_STATUS =
    abi::nvUvmInterfaceOwnPageFaultIntr;

#[unsafe(no_mangle)]
unsafe extern "C" fn nvUvmInterfaceOwnPageFaultIntr(
    device: uvmGpuDeviceHandle,
    b_own_interrupts: NvBool,
) -> NV_STATUS {
    unsafe { nv_rs_uvm_iface_own_page_fault_intr(handle(device), b_own_interrupts != 0) }
}
export_uvm_symbol!(nvUvmInterfaceOwnPageFaultIntr);

const _: unsafe extern "C" fn(uvmGpuDeviceHandle, *mut UvmGpuAccessCntrInfo, NvU32) -> NV_STATUS =
    abi::nvUvmInterfaceInitAccessCntrInfo;

#[unsafe(no_mangle)]
unsafe extern "C" fn nvUvmInterfaceInitAccessCntrInfo(
    device: uvmGpuDeviceHandle,
    access_cntr_info: *mut UvmGpuAccessCntrInfo,
    _access_cntr_index: NvU32,
) -> NV_STATUS {
    unsafe { nv_rs_uvm_iface_init_access_cntr_info(handle(device), access_cntr_info.cast()) }
}
export_uvm_symbol!(nvUvmInterfaceInitAccessCntrInfo);

const _: unsafe extern "C" fn(uvmGpuDeviceHandle, *mut UvmGpuFaultInfo) -> NV_STATUS =
    abi::nvUvmInterfaceDestroyFaultInfo;

#[unsafe(no_mangle)]
unsafe extern "C" fn nvUvmInterfaceDestroyFaultInfo(
    device: uvmGpuDeviceHandle,
    _fault_info: *mut UvmGpuFaultInfo,
) -> NV_STATUS {
    unsafe { nv_rs_uvm_iface_destroy_fault_info(handle(device)) }
}
export_uvm_symbol!(nvUvmInterfaceDestroyFaultInfo);

const _: unsafe extern "C" fn(uvmGpuDeviceHandle, *mut UvmGpuNvlinkInfo) -> NV_STATUS =
    abi::nvUvmInterfaceGetNvlinkInfo;

#[unsafe(no_mangle)]
unsafe extern "C" fn nvUvmInterfaceGetNvlinkInfo(
    device: uvmGpuDeviceHandle,
    nvlink_info: *mut UvmGpuNvlinkInfo,
) -> NV_STATUS {
    unsafe { nv_rs_uvm_iface_get_nvlink_info(handle(device), nvlink_info.cast()) }
}
export_uvm_symbol!(nvUvmInterfaceGetNvlinkInfo);

const _: unsafe extern "C" fn(uvmGpuDeviceHandle, uvmGpuDeviceHandle, *mut NvHandle) -> NV_STATUS =
    abi::nvUvmInterfaceP2pObjectCreate;

#[unsafe(no_mangle)]
unsafe extern "C" fn nvUvmInterfaceP2pObjectCreate(
    device1: uvmGpuDeviceHandle,
    device2: uvmGpuDeviceHandle,
    h_p2p_object: *mut NvHandle,
) -> NV_STATUS {
    unsafe { nv_rs_uvm_iface_p2p_object_create(handle(device1), handle(device2), h_p2p_object) }
}
export_uvm_symbol!(nvUvmInterfaceP2pObjectCreate);

const _: unsafe extern "C" fn(uvmGpuSessionHandle, NvHandle) = abi::nvUvmInterfaceP2pObjectDestroy;

#[unsafe(no_mangle)]
unsafe extern "C" fn nvUvmInterfaceP2pObjectDestroy(
    session: uvmGpuSessionHandle,
    h_p2p_object: NvHandle,
) {
    unsafe { nv_rs_uvm_iface_p2p_object_destroy(handle(session), h_p2p_object) };
}
export_uvm_symbol!(nvUvmInterfaceP2pObjectDestroy);

const _: unsafe extern "C" fn(*mut core::ffi::c_void) = abi::nvUvmInterfaceReleaseChannel;

#[unsafe(no_mangle)]
unsafe extern "C" fn nvUvmInterfaceReleaseChannel(retained_channel: *mut core::ffi::c_void) {
    unsafe { nv_rs_uvm_iface_release_channel(handle(retained_channel)) };
}
export_uvm_symbol!(nvUvmInterfaceReleaseChannel);

const _: unsafe extern "C" fn(*mut core::ffi::c_void, NvBool) = abi::nvUvmInterfaceStopChannel;

#[unsafe(no_mangle)]
unsafe extern "C" fn nvUvmInterfaceStopChannel(
    retained_channel: *mut core::ffi::c_void,
    b_immediate: NvBool,
) {
    unsafe { nv_rs_uvm_iface_stop_channel(handle(retained_channel), b_immediate != 0) };
}
export_uvm_symbol!(nvUvmInterfaceStopChannel);

const _: unsafe extern "C" fn(uvmGpuDeviceHandle, *const core::ffi::c_void) -> NV_STATUS =
    abi::nvUvmInterfaceReportNonReplayableFault;

#[unsafe(no_mangle)]
unsafe extern "C" fn nvUvmInterfaceReportNonReplayableFault(
    device: uvmGpuDeviceHandle,
    _fault_packet: *const core::ffi::c_void,
) -> NV_STATUS {
    unsafe { nv_rs_uvm_iface_report_non_replayable_fault(handle(device)) }
}
export_uvm_symbol!(nvUvmInterfaceReportNonReplayableFault);

const _: unsafe extern "C" fn(UvmGpuPagingChannelHandle) = abi::nvUvmInterfacePagingChannelDestroy;

#[unsafe(no_mangle)]
unsafe extern "C" fn nvUvmInterfacePagingChannelDestroy(channel: UvmGpuPagingChannelHandle) {
    unsafe { nv_rs_uvm_iface_paging_channel_destroy(handle(channel)) };
}
export_uvm_symbol!(nvUvmInterfacePagingChannelDestroy);

const _: unsafe extern "C" fn(
    uvmGpuAddressSpaceHandle,
    UvmGpuPointer,
    uvmGpuDeviceHandle,
    *mut NvU64,
) -> NV_STATUS = abi::nvUvmInterfacePagingChannelsMap;

#[unsafe(no_mangle)]
unsafe extern "C" fn nvUvmInterfacePagingChannelsMap(
    src_va_space: uvmGpuAddressSpaceHandle,
    src_address: UvmGpuPointer,
    device: uvmGpuDeviceHandle,
    dst_address: *mut NvU64,
) -> NV_STATUS {
    unsafe {
        nv_rs_uvm_iface_paging_channels_map(
            handle(src_va_space),
            src_address,
            handle(device),
            dst_address,
        )
    }
}
export_uvm_symbol!(nvUvmInterfacePagingChannelsMap);

const _: unsafe extern "C" fn(uvmGpuAddressSpaceHandle, UvmGpuPointer, uvmGpuDeviceHandle) =
    abi::nvUvmInterfacePagingChannelsUnmap;

#[unsafe(no_mangle)]
unsafe extern "C" fn nvUvmInterfacePagingChannelsUnmap(
    src_va_space: uvmGpuAddressSpaceHandle,
    _src_address: UvmGpuPointer,
    device: uvmGpuDeviceHandle,
) {
    unsafe { nv_rs_uvm_iface_paging_channels_unmap(handle(src_va_space), handle(device)) };
}
export_uvm_symbol!(nvUvmInterfacePagingChannelsUnmap);

const _: unsafe extern "C" fn(
    UvmGpuPagingChannelHandle,
    *mut core::ffi::c_char,
    NvU32,
) -> NV_STATUS = abi::nvUvmInterfacePagingChannelPushStream;

// Clang normalizes a pointer to plain char as a pointer to u8 for CFI.
#[unsafe(no_mangle)]
unsafe extern "C" fn nvUvmInterfacePagingChannelPushStream(
    channel: UvmGpuPagingChannelHandle,
    method_stream: *mut u8,
    method_stream_size: NvU32,
) -> NV_STATUS {
    unsafe {
        nv_rs_uvm_iface_paging_channel_push_stream(
            handle(channel),
            method_stream.cast(),
            method_stream_size as usize,
        )
    }
}
export_uvm_symbol!(nvUvmInterfacePagingChannelPushStream);

const _: unsafe extern "C" fn(NV_STATUS) = abi::nvUvmInterfaceReportFatalError;

#[unsafe(no_mangle)]
unsafe extern "C" fn nvUvmInterfaceReportFatalError(error: NV_STATUS) {
    unsafe { nv_rs_uvm_iface_report_fatal_error(error) };
}
export_uvm_symbol!(nvUvmInterfaceReportFatalError);

unsafe extern "C" {
    fn nv_rs_uvm_iface_session_create(session: *mut u64, platform: *mut c_void) -> u32;
    fn nv_rs_uvm_iface_get_gpu_info(
        uuid: *const u8,
        client: *const c_void,
        info: *mut c_void,
    ) -> u32;
    fn nv_rs_uvm_iface_pma_alloc_pages(
        pma: u64,
        page_size: u64,
        pages: *mut u64,
        count: usize,
    ) -> u32;
    fn nv_rs_uvm_iface_get_pma_object(device: u64, pma: *mut u64) -> u32;
    fn nv_rs_uvm_iface_csl_init_context(channel: u64, context: *mut u64) -> u32;
    fn nv_rs_uvm_iface_deinit_csl_context(context: u64) -> u32;
    fn nv_rs_uvm_iface_csl_rotate_key(contexts: *const u64, count: usize) -> u32;
    fn nv_rs_uvm_iface_csl_rotate_iv(context: u64) -> u32;
    fn nv_rs_uvm_iface_csl_encrypt(
        context: u64,
        input: *const u8,
        output: *mut u8,
        length: usize,
    ) -> u32;
    fn nv_rs_uvm_iface_csl_decrypt(
        context: u64,
        input: *const u8,
        output: *mut u8,
        length: usize,
    ) -> u32;
    fn nv_rs_uvm_iface_csl_sign(context: u64, input: *const u8, length: usize, tag: *mut u8)
        -> u32;
    fn nv_rs_uvm_iface_csl_query_message_pool(context: u64, remaining: *mut u64) -> u32;
    fn nv_rs_uvm_iface_csl_increment_iv(context: u64, increment: u64, iv: *mut u64) -> u32;
    fn nv_rs_uvm_iface_csl_log_encryption(context: u64, size: u32) -> u32;
}

uvm_abi! {
    fn nvUvmInterfaceSessionCreate(session: *mut uvmGpuSessionHandle, platform: *mut UvmPlatformInfo) -> NV_STATUS {
        if session.is_null() || platform.is_null() {
            return NV_ERR_INVALID_ARGUMENT;
        }
        let mut id = 0;
        let status = unsafe { nv_rs_uvm_iface_session_create(&mut id, platform.cast()) };
        if status == NV_OK {
            unsafe { session.write(pointer(id)) };
        }
        status
    }
}

uvm_abi! {
    fn nvUvmInterfaceGetGpuInfo(uuid: *const NvProcessorUuid, client: *const UvmGpuClientInfo, info: *mut UvmGpuInfo) -> NV_STATUS {
        if uuid.is_null() || client.is_null() || info.is_null() {
            return NV_ERR_INVALID_ARGUMENT;
        }
        unsafe { nv_rs_uvm_iface_get_gpu_info((&raw const (*uuid).uuid).cast(), client.cast(), info.cast()) }
    }
}

static PMA_STATS: UvmPmaStatistics = UvmPmaStatistics {
    numPages2m: 0,
    numFreePages64k: 0,
    numFreePages2m: 0,
    numPages2mProtected: 0,
    numFreePages64kProtected: 0,
    numFreePages2mProtected: 0,
};

uvm_abi! {
    fn nvUvmInterfaceGetPmaObject(device: uvmGpuDeviceHandle, pma: *mut *mut c_void, stats: *mut *const UvmPmaStatistics) -> NV_STATUS {
        if pma.is_null() || stats.is_null() {
            return NV_ERR_INVALID_ARGUMENT;
        }
        let mut id = 0;
        let status = unsafe { nv_rs_uvm_iface_get_pma_object(handle(device), &mut id) };
        if status == NV_OK {
            unsafe {
                pma.write(pointer(id));
                stats.write(&raw const PMA_STATS);
            }
        }
        status
    }
}

uvm_abi! {
    fn nvUvmInterfacePmaAllocPages(pma: *mut c_void, count: NvLength, page_size: NvU64, options: *mut UvmPmaAllocationOptions, pages: *mut NvU64) -> NV_STATUS {
        let status = unsafe { nv_rs_uvm_iface_pma_alloc_pages(handle(pma), page_size, pages, count as usize) };
        if status == NV_OK && !options.is_null() {
            unsafe { (*options).numPagesAllocated = count };
        }
        status
    }
}

uvm_abi! {
    fn nvUvmInterfaceCslInitContext(context: *mut UvmCslContext, channel: uvmGpuChannelHandle) -> NV_STATUS {
        if context.is_null() {
            return NV_ERR_INVALID_ARGUMENT;
        }
        let mut id = 0;
        let status = unsafe { nv_rs_uvm_iface_csl_init_context(handle(channel), &mut id) };
        if status == NV_OK {
            unsafe { context.write(UvmCslContext { ctx: pointer(id), nvidia_stack: core::ptr::null_mut() }) };
        }
        status
    }
}

uvm_abi! {
    fn nvUvmInterfaceDeinitCslContext(context: *mut UvmCslContext) {
        if !context.is_null() {
            unsafe {
                nv_rs_uvm_iface_deinit_csl_context(handle((*context).ctx));
                (*context).ctx = core::ptr::null_mut();
            }
        }
    }
}

uvm_abi! {
    fn nvUvmInterfaceCslRotateKey(contexts: *mut *mut UvmCslContext, count: NvU32) -> NV_STATUS {
        let mut handles = [core::mem::MaybeUninit::<u64>::uninit(); 32];
        let count = count as usize;
        if count > handles.len() || (contexts.is_null() && count != 0) {
            return NV_ERR_INVALID_ARGUMENT;
        }
        for (index, entry) in handles[..count].iter_mut().enumerate() {
            let context = unsafe { contexts.add(index).read() };
            entry.write(if context.is_null() { 0 } else { unsafe { handle((*context).ctx) } });
        }
        unsafe { nv_rs_uvm_iface_csl_rotate_key(handles.as_ptr().cast(), count) }
    }
}

uvm_abi! {
    fn nvUvmInterfaceCslRotateIv(context: *mut UvmCslContext, _operation: UvmCslOperation) -> NV_STATUS {
        if context.is_null() {
            return NV_ERR_INVALID_ARGUMENT;
        }
        unsafe { nv_rs_uvm_iface_csl_rotate_iv(handle((*context).ctx)) }
    }
}

uvm_abi! {
    fn nvUvmInterfaceCslEncrypt(context: *mut UvmCslContext, size: NvU32, input: *const NvU8, iv: *mut UvmCslIv, output: *mut NvU8, tag: *mut NvU8) -> NV_STATUS {
        if context.is_null() {
            return NV_ERR_INVALID_ARGUMENT;
        }
        let status = unsafe { nv_rs_uvm_iface_csl_encrypt(handle((*context).ctx), input, output, size as usize) };
        if status == NV_OK {
            unsafe {
                if !iv.is_null() {
                    iv.write(UvmCslIv { iv: [0; 12], fresh: 1 });
                }
                if !tag.is_null() {
                    tag.write_bytes(0, UVM_CSL_CRYPT_AUTH_TAG_SIZE_BYTES as usize);
                }
            }
        }
        status
    }
}

uvm_abi! {
    fn nvUvmInterfaceCslDecrypt(context: *mut UvmCslContext, size: NvU32, input: *const NvU8, _iv: *const UvmCslIv, _key_rotation_id: NvU32, output: *mut NvU8, _additional_data: *const NvU8, _additional_size: NvU32, _tag: *const NvU8) -> NV_STATUS {
        if context.is_null() {
            return NV_ERR_INVALID_ARGUMENT;
        }
        unsafe { nv_rs_uvm_iface_csl_decrypt(handle((*context).ctx), input, output, size as usize) }
    }
}

uvm_abi! {
    fn nvUvmInterfaceCslSign(context: *mut UvmCslContext, size: NvU32, input: *const NvU8, tag: *mut NvU8) -> NV_STATUS {
        if context.is_null() || tag.is_null() {
            return NV_ERR_INVALID_ARGUMENT;
        }
        let mut output = [0; UVM_CSL_SIGN_AUTH_TAG_SIZE_BYTES as usize];
        let status = unsafe { nv_rs_uvm_iface_csl_sign(handle((*context).ctx), input, size as usize, output.as_mut_ptr()) };
        if status == NV_OK {
            unsafe { core::ptr::copy_nonoverlapping(output.as_ptr(), tag, output.len()) };
        }
        status
    }
}

uvm_abi! {
    fn nvUvmInterfaceCslQueryMessagePool(context: *mut UvmCslContext, _operation: UvmCslOperation, message_num: *mut NvU64) -> NV_STATUS {
        if context.is_null() || message_num.is_null() {
            return NV_ERR_INVALID_ARGUMENT;
        }
        unsafe { nv_rs_uvm_iface_csl_query_message_pool(handle((*context).ctx), message_num) }
    }
}

uvm_abi! {
    fn nvUvmInterfaceCslIncrementIv(context: *mut UvmCslContext, _operation: UvmCslOperation, increment: NvU64, iv: *mut UvmCslIv) -> NV_STATUS {
        if context.is_null() {
            return NV_ERR_INVALID_ARGUMENT;
        }
        let mut value = 0;
        let status = unsafe { nv_rs_uvm_iface_csl_increment_iv(handle((*context).ctx), increment, &mut value) };
        if status == NV_OK && !iv.is_null() {
            let mut bytes = [0; 12];
            let low = value.to_ne_bytes();
            bytes[..low.len()].copy_from_slice(&low);
            unsafe { iv.write(UvmCslIv { iv: bytes, fresh: 1 }) };
        }
        status
    }
}

uvm_abi! {
    fn nvUvmInterfaceCslLogEncryption(context: *mut UvmCslContext, _operation: UvmCslOperation, size: NvU32) -> NV_STATUS {
        if context.is_null() {
            return NV_ERR_INVALID_ARGUMENT;
        }
        unsafe { nv_rs_uvm_iface_csl_log_encryption(handle((*context).ctx), size) }
    }
}
