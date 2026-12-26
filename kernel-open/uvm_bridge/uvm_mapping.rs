// SPDX-License-Identifier: MIT
//! Marshalling for stock UVM PTE, channel resource, and fault queries.

use super::{
    abi::{self, *},
    handle, pointer,
};
use core::{ffi::c_void, ptr};

#[path = "../../src/nvidia/kernel/uvm_channel_instance.rs"]
mod uvm_channel_instance;
use uvm_channel_instance::RetainedChannelInstance;

unsafe extern "C" {
    fn nv_rs_uvm_iface_set_page_directory(
        space: u64,
        physical: u64,
        entries: u32,
        vidmem: bool,
        pasid: u32,
        dma: *mut u64,
    ) -> u32;
    fn nv_rs_uvm_iface_dup_memory(
        device: u64,
        client: u32,
        memory: u32,
        duplicate: *mut u32,
        kind: *mut u32,
        sysmem: *mut u8,
        device_descendant: *mut u8,
        contiguous: *mut u8,
        page_size: *mut u64,
        physical: *mut u64,
        size: *mut u64,
        uuid: *mut u8,
    ) -> u32;
    fn nv_rs_uvm_iface_enable_access_cntr(device: u64, handle: u32, config: *const c_void) -> u32;
    fn nv_rs_uvm_iface_disable_access_cntr(device: u64, handle: u32) -> u32;
    fn nv_rs_uvm_iface_destroy_access_cntr_info(device: u64, handle: u32) -> u32;
    fn nv_rs_uvm_iface_has_pending_non_replayable_faults(device: u64, pending: *mut bool) -> u32;
    fn nv_rs_uvm_iface_get_non_replayable_faults(device: u64, count: *mut u32) -> u32;
    fn nv_rs_uvm_iface_flush_replayable_fault_buffer(device: u64) -> u32;
    fn nv_rs_uvm_iface_toggle_prefetch_faults(device: u64, enable: bool) -> u32;
    fn nv_rs_uvm_iface_get_external_alloc_ptes(
        space: u64,
        duplicate: u32,
        offset: u64,
        size: u64,
        caching: u32,
        mapping: u32,
        format: u32,
        page_size: u64,
        output: *mut u64,
        capacity: u64,
        written: *mut u64,
        remaining: *mut u64,
    ) -> u32;
    fn nv_rs_uvm_iface_get_external_alloc_phys_addrs(
        space: u64,
        duplicate: u32,
        offset: u64,
        size: u64,
        mapping_type: u32,
        page_size: u64,
        output: *mut u64,
        capacity: u64,
        written: *mut u64,
        remaining: *mut u64,
    ) -> u32;
    fn nv_rs_uvm_iface_get_channel_resource_ptes(
        space: u64,
        descriptor: u64,
        offset: u64,
        size: u64,
        page_size: u64,
        output: *mut u64,
        capacity: u64,
        written: *mut u64,
        remaining: *mut u64,
    ) -> u32;
    fn nv_rs_uvm_iface_retain_channel_instance_v1(
        space: u64,
        client: u32,
        channel: u32,
        instance: *mut RetainedChannelInstance,
    ) -> u32;
    fn nv_rs_uvm_iface_bind_channel_resources(
        retained: u64,
        ids: *const u32,
        addresses: *const u64,
        count: u32,
    ) -> u32;
    fn nv_rs_uvm_iface_paging_channel_allocate(
        device: u64,
        params: *const c_void,
        channel: *mut u64,
    ) -> u32;
}

uvm_abi! {
    fn nvUvmInterfaceSetPageDirectory(space: uvmGpuAddressSpaceHandle, physical: NvU64, entries: NvU32, vidmem: NvBool, pasid: NvU32, dma: *mut NvU64) -> NV_STATUS {
        let space = handle(space);
        let status = unsafe { nv_rs_uvm_iface_set_page_directory(space, physical, entries, vidmem != 0, pasid, dma) };
        trace_abi!("SetPageDirectory(vas=0x%llx, phys=0x%llx, n=%u, vid=%u) -> st=0x%x", space, physical, entries, u32::from(vidmem), status);
        status
    }
}

uvm_abi! {
    fn nvUvmInterfaceDupMemory(device: uvmGpuDeviceHandle, client: NvHandle, memory: NvHandle, duplicate: *mut NvHandle, info: *mut UvmGpuMemoryInfo) -> NV_STATUS {
        if duplicate.is_null() {
            return NV_ERR_INVALID_ARGUMENT;
        }
        let mut kind = 0;
        let mut sysmem = 0;
        let mut device_descendant = 1;
        let mut contiguous = 0;
        let mut page_size = 4096;
        let mut physical = 0;
        let mut size = 0;
        let mut uuid = [0; 16];
        let device = handle(device);
        let status = unsafe {
            nv_rs_uvm_iface_dup_memory(device, client, memory, duplicate, &mut kind, &mut sysmem,
                &mut device_descendant, &mut contiguous, &mut page_size, &mut physical, &mut size,
                uuid.as_mut_ptr())
        };
        if status == NV_OK && !info.is_null() {
            unsafe {
                info.write_bytes(0, 1);
                (*info).kind = kind;
                (*info).sysmem = sysmem;
                (*info).deviceDescendant = device_descendant;
                (*info).pageSize = page_size;
                (*info).contig = contiguous;
                (*info).physAddr = physical;
                (*info).size = size;
                (*info).uuid.uuid = uuid;
            }
        }
        let duplicate_value = if status == NV_OK { unsafe { duplicate.read() } } else { 0 };
        trace_abi!("DupMemory(dev=0x%llx, cli=0x%x, mem=0x%x) -> st=0x%x dup=0x%x sys=%u sz=0x%llx phys=0x%llx",
            device, client, memory, status, duplicate_value, u32::from(sysmem), size, physical);
        status
    }
}

uvm_abi! {
    fn nvUvmInterfaceEnableAccessCntr(device: uvmGpuDeviceHandle, info: *mut UvmGpuAccessCntrInfo, config: *const UvmGpuAccessCntrConfig) -> NV_STATUS {
        if info.is_null() || config.is_null() {
            return NV_ERR_INVALID_ARGUMENT;
        }
        unsafe { nv_rs_uvm_iface_enable_access_cntr(handle(device), (*info).accessCntrBufferHandle, config.cast()) }
    }
}

uvm_abi! {
    fn nvUvmInterfaceDisableAccessCntr(device: uvmGpuDeviceHandle, info: *mut UvmGpuAccessCntrInfo) -> NV_STATUS {
        if info.is_null() {
            return NV_ERR_INVALID_ARGUMENT;
        }
        unsafe { nv_rs_uvm_iface_disable_access_cntr(handle(device), (*info).accessCntrBufferHandle) }
    }
}

uvm_abi! {
    fn nvUvmInterfaceDestroyAccessCntrInfo(device: uvmGpuDeviceHandle, info: *mut UvmGpuAccessCntrInfo) -> NV_STATUS {
        if info.is_null() {
            return NV_ERR_INVALID_ARGUMENT;
        }
        unsafe { nv_rs_uvm_iface_destroy_access_cntr_info(handle(device), (*info).accessCntrBufferHandle) }
    }
}

// Only the independently linked driver/bridge boundary needs the exported
// calling convention. Never duplicate the registry or GSP lifetime in the bridge.
unsafe extern "C" {
    fn nv_rs_uvm_iface_access_bits_buf_alloc(
        device: u64,
        buffer: *mut u64,
        dirty: *mut u8,
        granularity: *mut u32,
        enabled: *mut u64,
    ) -> u32;
    fn nv_rs_uvm_iface_access_bits_buf_free(device: u64, buffer: u64) -> u32;
    fn nv_rs_uvm_iface_access_bits_buf_dump(
        device: u64,
        buffer: u64,
        mode: u32,
        current: *mut u64,
        count: *mut u32,
    ) -> u32;
}

uvm_abi! {
    fn nvUvmInterfaceAccessBitsBufAlloc(device: uvmGpuDeviceHandle, info: *mut UvmGpuAccessBitsBufferAlloc) -> NV_STATUS {
        if device.is_null() || info.is_null() {
            return NV_ERR_INVALID_ARGUMENT;
        }
        let mut buffer = 0;
        let mut dirty = 0;
        let mut granularity = 0;
        // SAFETY: Stock UVM supplies an exclusive output record. Use raw
        // projections until its fields have been initialized by the owner.
        unsafe {
            (*info).accessBitsBufferHandle = 0;
            let enabled: *mut [u64; 64] = &raw mut (*info).enabledMask;
            let status = nv_rs_uvm_iface_access_bits_buf_alloc(
                handle(device), &mut buffer, &mut dirty, &mut granularity, enabled.cast(),
            );
            if status == NV_OK {
                // The registry rejects handles above NvHandle::MAX before reserving a slot.
                (*info).accessBitsBufferHandle = buffer as u32;
                (*info).bDirtyBits = dirty;
                (*info).granularity = granularity;
                (*info).currentBits = [0; 64];
            }
            status
        }
    }
}

uvm_abi! {
    fn nvUvmInterfaceAccessBitsBufFree(device: uvmGpuDeviceHandle, info: *mut UvmGpuAccessBitsBufferAlloc) -> NV_STATUS {
        if device.is_null() || info.is_null() {
            return NV_ERR_INVALID_ARGUMENT;
        }
        // SAFETY: The owner keeps the allocation record live through free.
        unsafe {
            let status = nv_rs_uvm_iface_access_bits_buf_free(
                handle(device), u64::from((*info).accessBitsBufferHandle),
            );
            if status == NV_OK {
                (*info).accessBitsBufferHandle = 0;
            }
            status
        }
    }
}

uvm_abi! {
    fn nvUvmInterfaceAccessBitsDump(device: uvmGpuDeviceHandle, info: *mut UvmGpuAccessBitsBufferAlloc, mode: UVM_ACCESS_BITS_DUMP_MODE) -> NV_STATUS {
        if device.is_null() || info.is_null() || mode.0 > NV_RS_UVM_ACCESS_BITS_DUMP_MODE_CURRENT {
            return NV_ERR_INVALID_ARGUMENT;
        }
        // SAFETY: The caller owns this record and the handler fills at most 64 words.
        unsafe {
            let current: *mut [u64; 64] = &raw mut (*info).currentBits;
            nv_rs_uvm_iface_access_bits_buf_dump(
                handle(device), u64::from((*info).accessBitsBufferHandle),
                mode.0, current.cast(), ptr::null_mut(),
            )
        }
    }
}

uvm_abi! {
    fn nvUvmInterfaceHasPendingNonReplayableFaults(info: *mut UvmGpuFaultInfo, pending: *mut NvBool) -> NV_STATUS {
        if info.is_null() || pending.is_null() {
            return NV_ERR_INVALID_ARGUMENT;
        }
        let mut value = false;
        let status = unsafe { nv_rs_uvm_iface_has_pending_non_replayable_faults(handle((*info).pDevice), &mut value) };
        if status == NV_OK {
            unsafe { pending.write(u8::from(value)) };
        }
        status
    }
}

uvm_abi! {
    fn nvUvmInterfaceGetNonReplayableFaults(info: *mut UvmGpuFaultInfo, _buffer: *mut c_void, count: *mut NvU32) -> NV_STATUS {
        if info.is_null() || count.is_null() {
            return NV_ERR_INVALID_ARGUMENT;
        }
        unsafe { nv_rs_uvm_iface_get_non_replayable_faults(handle((*info).pDevice), count) }
    }
}

uvm_abi! {
    fn nvUvmInterfaceFlushReplayableFaultBuffer(info: *mut UvmGpuFaultInfo, _copy_and_flush: NvBool) -> NV_STATUS {
        if info.is_null() {
            return NV_ERR_INVALID_ARGUMENT;
        }
        unsafe { nv_rs_uvm_iface_flush_replayable_fault_buffer(handle((*info).pDevice)) }
    }
}

uvm_abi! {
    fn nvUvmInterfaceTogglePrefetchFaults(info: *mut UvmGpuFaultInfo, enable: NvBool) -> NV_STATUS {
        if info.is_null() {
            return NV_ERR_INVALID_ARGUMENT;
        }
        unsafe { nv_rs_uvm_iface_toggle_prefetch_faults(handle((*info).pDevice), enable != 0) }
    }
}

unsafe fn report_ptes(info: *mut UvmGpuExternalMappingInfo, written: u64, remaining: u64) {
    unsafe {
        (*info).numWrittenPtes = written;
        (*info).numRemainingPtes = remaining;
        (*info).pteSize = size_of::<NvU64>() as _;
        (*info).bNeedL2InvalidateAtUnmap = 0;
    }
}

uvm_abi! {
    fn nvUvmInterfaceGetExternalAllocPtes(space: uvmGpuAddressSpaceHandle, duplicate: NvHandle, offset: NvU64, size: NvU64, info: *mut UvmGpuExternalMappingInfo) -> NV_STATUS {
        if info.is_null() {
            return NV_ERR_INVALID_ARGUMENT;
        }
        let mut written = 0;
        let mut remaining = 0;
        let space = handle(space);
        let status = unsafe { nv_rs_uvm_iface_get_external_alloc_ptes(space, duplicate, offset, size,
            (*info).cachingType, (*info).mappingType, (*info).formatType, (*info).mappingPageSize,
            (*info).pteBuffer, (*info).pteBufferSize, &mut written, &mut remaining) };
        if status == NV_OK {
            unsafe { report_ptes(info, written, remaining) };
        }
        trace_abi!("GetExternalAllocPtes(vas=0x%llx, dup=0x%x, off=0x%llx, sz=0x%llx) -> st=0x%x w=%llu r=%llu", space, duplicate, offset, size, status, written, remaining);
        status
    }
}

uvm_abi! {
    fn nvUvmInterfaceGetExternalAllocPhysAddrs(space: uvmGpuAddressSpaceHandle, duplicate: NvHandle, offset: NvU64, size: NvU64, info: *mut UvmGpuExternalPhysAddrInfo) -> NV_STATUS {
        if info.is_null() {
            return NV_ERR_INVALID_ARGUMENT;
        }
        let mut written = 0;
        let mut remaining = 0;
        let status = unsafe { nv_rs_uvm_iface_get_external_alloc_phys_addrs(handle(space), duplicate, offset, size,
            (*info).mappingType as u32, (*info).mappingPageSize, (*info).physAddrBuffer, (*info).physAddrBufferSize, &mut written, &mut remaining) };
        if status == NV_OK {
            unsafe {
                (*info).numWrittenPhysAddrs = written;
                (*info).numRemainingPhysAddrs = remaining;
            }
        }
        status
    }
}

uvm_abi! {
    fn nvUvmInterfaceGetChannelResourcePtes(space: uvmGpuAddressSpaceHandle, descriptor: NvP64, offset: NvU64, size: NvU64, info: *mut UvmGpuExternalMappingInfo) -> NV_STATUS {
        if info.is_null() {
            return NV_ERR_INVALID_ARGUMENT;
        }
        let mut written = 0;
        let mut remaining = 0;
        let space = handle(space);
        let descriptor = handle(descriptor);
        let status = unsafe { nv_rs_uvm_iface_get_channel_resource_ptes(space, descriptor, offset, size,
            (*info).mappingPageSize, (*info).pteBuffer, (*info).pteBufferSize, &mut written, &mut remaining) };
        if status == NV_OK {
            unsafe { report_ptes(info, written, remaining) };
        }
        trace_abi!("GetChannelResourcePtes(vas=0x%llx, desc=0x%llx, off=0x%llx, sz=0x%llx) -> st=0x%x w=%llu r=%llu", space, descriptor, offset, size, status, written, remaining);
        status
    }
}

uvm_abi! {
    fn nvUvmInterfaceRetainChannel(space: uvmGpuAddressSpaceHandle, client: NvHandle, channel: NvHandle, retained: *mut *mut c_void, info: *mut UvmGpuChannelInstanceInfo) -> NV_STATUS {
        if retained.is_null() || info.is_null() {
            return NV_ERR_INVALID_ARGUMENT;
        }
        if !super::uvm_gpu::consumer_abi_ok() { return NV_ERR_INVALID_STATE; }
        let space = handle(space);
        let mut instance = RetainedChannelInstance::default();
        // SAFETY: We own the record and the caller holds the stock VA space.
        let status = unsafe {
            nv_rs_uvm_iface_retain_channel_instance_v1(space, client, channel, &mut instance)
        };
        trace_abi!("RetainChannel(vas=0x%llx, cli=0x%x, ch=0x%x) -> st=0x%x h=0x%llx inst=0x%llx rl=%u chid=%u ctx=0x%llx/0x%llx",
            space, client, channel, status, instance.retained, instance.base, instance.runlist,
            instance.chid, instance.context, instance.context_size);
        if status != NV_OK {
            return status;
        }
        #[cfg(nv_rs_uvm_abi_620)]
        let doorbell = {
            let offset = if instance.doorbell_offset == 0 { 0x810090 } else { instance.doorbell_offset };
            let address = if instance.bar0 != 0 {
                instance.bar0.checked_add(u64::from(offset)).map(pointer::<u32>)
            } else if instance.doorbell_offset == 0 {
                // Only the EDU guest can retain without BAR0 on this ABI.
                Some(instance.work_token)
            } else {
                None
            };
            let Some(doorbell) = address.filter(|_| !instance.work_token.is_null()) else {
                // SAFETY: No handle has been published, so we own this reference.
                unsafe {
                    super::uvm_leaf::nv_rs_uvm_iface_release_channel(instance.retained);
                    retained.write(ptr::null_mut());
                }
                return NV_ERR_INVALID_STATE;
            };
            doorbell
        };
        // SAFETY: The consumer ABI matches and the caller owns both checked
        // output slots. The token and BAR0 mapping are valid until release.
        unsafe {
            info.write_bytes(0, 1);
            (*info).base = instance.base;
            (*info).sysmem = instance.sysmem;
            (*info).runlistId = instance.runlist;
            (*info).chId = instance.chid;
            (*info).bInSubctx = instance.in_subctx;
            (*info).subctxId = instance.subctx_id;
            (*info).bTsgChannel = 1;
            (*info).tsgId = instance.tsg;
            (*info).tsgMaxSubctxCount = instance.tsg_max_subctx;
            (*info).channelEngineType = instance.engine;
            #[cfg(nv_rs_uvm_abi_620)]
            {
                (*info).workSubmissionOffset = doorbell;
                (*info).workSubmissionToken = instance.work_token.read_volatile();
                (*info).pWorkSubmissionToken = instance.work_token;
            }
            if instance.context != 0 && instance.context_size != 0 {
                let resource = ptr::addr_of_mut!((*info).resourceInfo).cast::<UvmGpuChannelResourceInfo>();
                (*resource).resourceDescriptor = pointer(instance.context);
                (*resource).alignment = 4096;
                (*resource).resourceInfo.deviceDescendant = 1;
                (*resource).resourceInfo.pageSize = 4096;
                (*resource).resourceInfo.contig = 1;
                (*resource).resourceInfo.physAddr = instance.context;
                (*resource).resourceInfo.size = instance.context_size;
                (*resource).resourceInfo.uuid.uuid = instance.uuid;
                (*info).resourceCount = 1;
            }
            retained.write(pointer(instance.retained));
        }
        NV_OK
    }
}

uvm_abi! {
    fn nvUvmInterfaceBindChannelResources(retained: *mut c_void, params: *mut UvmGpuChannelResourceBindParams) -> NV_STATUS {
        let (id, address, count) = if params.addr() <= 16 {
            (0, 0, 0)
        } else {
            unsafe { ((*params).resourceId, (*params).resourceVa, 1) }
        };
        let retained = handle(retained);
        let status = unsafe { nv_rs_uvm_iface_bind_channel_resources(retained, &id, &address, count) };
        trace_abi!("BindChannelResources(ch=0x%llx, cnt=%u, id=%u, va=0x%llx) -> st=0x%x", retained, count, id, address, status);
        status
    }
}

uvm_abi! {
    fn nvUvmInterfacePagingChannelAllocate(device: uvmGpuDeviceHandle, params: *const UvmGpuPagingChannelAllocParams, channel: *mut UvmGpuPagingChannelHandle, info: *mut UvmGpuPagingChannelInfo) -> NV_STATUS {
        if params.is_null() || channel.is_null() || info.is_null() {
            return NV_ERR_INVALID_ARGUMENT;
        }
        let mut id = 0;
        let status = unsafe { nv_rs_uvm_iface_paging_channel_allocate(handle(device), params.cast(), &mut id) };
        if status == NV_OK {
            unsafe {
                channel.write(pointer(id));
                info.write_bytes(0, 1);
            }
        }
        status
    }
}
