// SPDX-License-Identifier: MIT

//! Exact UVM C ABI type IDs from Clang’s Linux 5.15 cross-DSO metadata.

use crate::{uvm_channel, uvm_gpu, uvm_leaf, uvm_mapping, uvm_memory, uvm_module, uvm_platform};
use core::ffi::c_void;

pub(super) fn matches(id: u64, target: *const c_void) -> bool {
    let target = target.cast::<()>();
    match id {
        0x02b3_a43e_2924_2445 => core::ptr::eq(target, uvm_module::init_module as *const ()),
        0x0367_13a9_f364_f75b => {
            core::ptr::eq(target, uvm_leaf::nvUvmInterfaceCslSign as *const ())
        }
        0x08d6_e503_99f3_434b => core::ptr::eq(
            target,
            uvm_mapping::nvUvmInterfaceHasPendingNonReplayableFaults as *const (),
        ),
        0x0a10_68ad_2ad8_e432 => {
            core::ptr::eq(target, uvm_leaf::nvUvmInterfaceCslInitContext as *const ())
        }
        0x0e73_f9f4_6948_ac25 => core::ptr::eq(
            target,
            uvm_leaf::nvUvmInterfaceUnsetPageDirectory as *const (),
        ),
        0x121d_5bb7_f9f6_55e0 => core::ptr::eq(
            target,
            uvm_gpu::nvUvmInterfaceAddressSpaceDestroy as *const (),
        ),
        0x14dc_558f_8ab5_5a1f => core::ptr::eq(
            target,
            uvm_leaf::nvUvmInterfaceP2pObjectDestroy as *const (),
        ),
        0x1a26_53fc_34bf_75e5 => {
            core::ptr::eq(target, uvm_leaf::nvUvmInterfaceFreeDupedHandle as *const ())
        }
        0x1ba5_0099_f2d9_e974 => {
            core::ptr::eq(target, uvm_memory::nvUvmInterfaceMemoryAllocFB as *const ())
                || core::ptr::eq(
                    target,
                    uvm_memory::nvUvmInterfaceMemoryAllocSys as *const (),
                )
        }
        0x1cac_28d8_bf91_25a9 => {
            core::ptr::eq(target, uvm_leaf::nvUvmInterfaceCslRotateIv as *const ())
        }
        0x20e1_0edc_1c0d_c494 => {
            core::ptr::eq(target, uvm_mapping::nvUvmInterfaceDupMemory as *const ())
        }
        0x23c9_b6ca_123b_9b3a => core::ptr::eq(
            target,
            uvm_leaf::nvUvmInterfaceServiceDeviceInterruptsRM as *const (),
        ),
        0x2787_0558_88d8_4fd5 => core::ptr::eq(
            target,
            uvm_leaf::nvUvmInterfaceReportNonReplayableFault as *const (),
        ),
        0x27ce_d61f_3d86_4b06 => {
            core::ptr::eq(target, uvm_leaf::nvUvmInterfaceGetPmaObject as *const ())
        }
        0x2b7e_c050_55f0_39d1 => {
            core::ptr::eq(
                target,
                uvm_mapping::nvUvmInterfaceDestroyAccessCntrInfo as *const (),
            ) || core::ptr::eq(
                target,
                uvm_mapping::nvUvmInterfaceDisableAccessCntr as *const (),
            )
        }
        0x2dab_f1a9_8374_8ed4 => {
            core::ptr::eq(target, uvm_leaf::nvUvmInterfaceGetEccInfo as *const ())
        }
        0x2f4b_ec19_fab5_8bf4 => core::ptr::eq(
            target,
            uvm_leaf::nvUvmInterfaceDeinitCslContext as *const (),
        ),
        0x342b_ed5e_11e1_c316 => {
            core::ptr::eq(target, uvm_memory::nvUvmInterfaceMemoryCpuMap as *const ())
        }
        0x3b10_8229_2e8e_d641 => {
            core::ptr::eq(target, uvm_leaf::nvUvmInterfaceCslEncrypt as *const ())
        }
        0x3b82_b842_8a44_4f53 => {
            core::ptr::eq(target, uvm_leaf::nvUvmInterfaceStopChannel as *const ())
        }
        0x3d89_b973_04ed_5b11 => {
            core::ptr::eq(target, uvm_leaf::nvUvmInterfaceSessionCreate as *const ())
        }
        0x43eb_4e0f_e7dd_f1eb => {
            core::ptr::eq(target, uvm_leaf::nvUvmInterfaceP2pObjectCreate as *const ())
        }
        0x4c55_0309_df1c_f4c1 => {
            core::ptr::eq(
                target,
                uvm_leaf::nvUvmInterfacePmaUnregisterEvictionCallbacks as *const (),
            ) || core::ptr::eq(target, uvm_leaf::nvUvmInterfaceReleaseChannel as *const ())
        }
        0x4d1a_707e_64c6_f893 => core::ptr::eq(
            target,
            uvm_leaf::nvUvmInterfaceCslLogEncryption as *const (),
        ),
        0x4dee_f673_c1bd_d6e9 => core::ptr::eq(
            target,
            uvm_mapping::nvUvmInterfaceSetPageDirectory as *const (),
        ),
        0x510e_d98c_e0ab_60be => core::ptr::eq(
            target,
            uvm_mapping::nvUvmInterfaceGetExternalAllocPhysAddrs as *const (),
        ),
        0x5430_f59f_2310_5c2d => core::ptr::eq(
            target,
            uvm_leaf::nvUvmInterfaceCslQueryMessagePool as *const (),
        ),
        0x55fb_525e_8788_ee65 => core::ptr::eq(
            target,
            uvm_mapping::nvUvmInterfaceGetExternalAllocPtes as *const (),
        ),
        0x57ea_0d0a_0668_3665 => {
            core::ptr::eq(target, uvm_leaf::nvUvmInterfaceCslIncrementIv as *const ())
        }
        0x5f6f_6ff8_18ae_3f3a => core::ptr::eq(
            target,
            uvm_leaf::nvUvmInterfaceQueryCopyEnginesCaps as *const (),
        ),
        0x61c9_abe7_5f8c_85ce => {
            core::ptr::eq(target, uvm_leaf::nvUvmInterfaceCslRotateKey as *const ())
        }
        0x62bb_df51_a320_5b33 => {
            core::ptr::eq(target, uvm_leaf::nvUvmInterfaceCslDecrypt as *const ())
        }
        0x643c_42ba_ab00_cfe9 => core::ptr::eq(
            target,
            uvm_mapping::nvUvmInterfaceRetainChannel as *const (),
        ),
        0x6e0f_b9ce_b1c0_715b => core::ptr::eq(
            target,
            uvm_leaf::nvUvmInterfacePagingChannelPushStream as *const (),
        ),
        0x6efc_403a_2b5f_1f03 => {
            core::ptr::eq(target, uvm_leaf::nvUvmInterfacePmaAllocPages as *const ())
        }
        0x7e04_a0fb_7ad8_bcd5 => {
            #[cfg(not(nv_rs_uvm_abi_620))]
            if core::ptr::eq(target, uvm_gpu::nvUvmInterfaceDeRegisterUvmOps as *const ()) {
                return true;
            }
            core::ptr::eq(
                target,
                uvm_gpu::nvUvmInterfaceDeRegisterUvmEvents as *const (),
            )
                || core::ptr::eq(target, uvm_module::cleanup_module as *const ())
        }
        0x80ed_62cb_d853_fc69 => {
            core::ptr::eq(
                target,
                uvm_mapping::nvUvmInterfaceAccessBitsBufAlloc as *const (),
            ) || core::ptr::eq(
                target,
                uvm_mapping::nvUvmInterfaceAccessBitsBufFree as *const (),
            )
        }
        0x85b3_4654_ab86_55e0 => core::ptr::eq(
            target,
            uvm_mapping::nvUvmInterfaceAccessBitsDump as *const (),
        ),
        0x8719_be99_553f_5554 => {
            core::ptr::eq(target, uvm_memory::nvUvmInterfaceMemoryFree as *const ())
        }
        0x880e_c862_3450_53ad => {
            core::ptr::eq(target, uvm_leaf::nvUvmInterfaceGetNvlinkInfo as *const ())
        }
        #[cfg(not(nv_rs_uvm_abi_620))]
        0x8aa2_532e_9507_85be => core::ptr::eq(
            target,
            uvm_gpu::nvUvmInterfaceRegisterUvmCallbacks as *const (),
        ),
        0x8ea8_8fab_a2ef_f328 => core::ptr::eq(
            target,
            uvm_mapping::nvUvmInterfacePagingChannelAllocate as *const (),
        ),
        0x9be0_8a22_2aa9_7ded => core::ptr::eq(
            target,
            uvm_gpu::nvUvmInterfaceAddressSpaceCreate as *const (),
        ),
        0x9bff_f98a_1596_42c6 => core::ptr::eq(
            target,
            uvm_leaf::nvUvmInterfaceInitAccessCntrInfo as *const (),
        ),
        0x9e3e_7ebf_f6f0_df00 => core::ptr::eq(
            target,
            uvm_mapping::nvUvmInterfaceGetChannelResourcePtes as *const (),
        ),
        0x9f4b_f381_4f77_f3a3 => core::ptr::eq(
            target,
            uvm_leaf::nvUvmInterfacePagingChannelsMap as *const (),
        ),
        0xa036_9436_5d25_cfb4 => {
            core::ptr::eq(target, uvm_gpu::nvUvmInterfaceTsgDestroy as *const ())
        }
        0xa441_d0b9_ace3_7e6c => core::ptr::eq(
            target,
            uvm_leaf::nvUvmInterfaceReportFatalError as *const (),
        ),
        0xa949_1d21_7369_5585 => core::ptr::eq(
            target,
            uvm_mapping::nvUvmInterfaceEnableAccessCntr as *const (),
        ),
        0xa970_c349_dbcc_3f54 => core::ptr::eq(
            target,
            uvm_leaf::nvUvmInterfacePmaRegisterEvictionCallbacks as *const (),
        ),
        0xaaf4_61ad_ca65_39ec => core::ptr::eq(target, uvm_gpu::poll as *const ()),
        0xab11_75ff_858d_93b4 => {
            core::ptr::eq(target, uvm_gpu::nvUvmInterfaceDupAddressSpace as *const ())
        }
        0xadfd_a3ce_6431_b0d8 => {
            core::ptr::eq(target, uvm_gpu::nvUvmInterfaceDeviceCreate as *const ())
        }
        0xaf1e_858a_9d7d_b4aa => core::ptr::eq(
            target,
            uvm_leaf::nvUvmInterfacePagingChannelDestroy as *const (),
        ),
        0xb1b1_37b9_3309_efb2 => {
            core::ptr::eq(target, uvm_gpu::nvUvmInterfaceTsgAllocate as *const ())
        }
        0xb3ab_a4d2_0572_2c2d => core::ptr::eq(
            target,
            uvm_leaf::nvUvmInterfaceOwnPageFaultIntr as *const (),
        ),
        0xb84f_bc31_3a44_3a73 => {
            core::ptr::eq(target, uvm_leaf::nvUvmInterfaceGetP2PCaps as *const ())
        }
        0xbda2_7cd9_609f_980a => core::ptr::eq(
            target,
            uvm_channel::nvUvmInterfaceChannelDestroy as *const (),
        ),
        0xbe4c_df79_9413_1ce3 => core::ptr::eq(
            target,
            uvm_mapping::nvUvmInterfaceGetNonReplayableFaults as *const (),
        ),
        0xc138_5e0c_3c8c_6d59 => core::ptr::eq(
            target,
            uvm_channel::nvUvmInterfaceChannelAllocate as *const (),
        ),
        0xc90f_c2ae_0995_f76a => {
            core::ptr::eq(target, uvm_leaf::nvUvmInterfaceDupAllocation as *const ())
        }
        0xcb6b_2b40_b4a4_3c33 => {
            core::ptr::eq(target, uvm_leaf::nvUvmInterfacePmaFreePages as *const ())
        }
        0xcda2_54f6_99df_442b => core::ptr::eq(
            target,
            uvm_gpu::nvUvmInterfaceRegisterUvmEvents as *const (),
        ),
        0xce34_677c_f7b3_392c => {
            core::ptr::eq(target, uvm_leaf::nvUvmInterfaceGetFbInfo as *const ())
        }
        0xd0c7_454c_918f_5529 => {
            core::ptr::eq(target, uvm_gpu::nvUvmInterfaceRegisterGpu as *const ())
        }
        0xe0a9_d71a_940b_44ee => {
            core::ptr::eq(target, uvm_leaf::nvUvmInterfaceSessionDestroy as *const ())
        }
        0xe722_9795_7b11_8f3d => {
            core::ptr::eq(target, uvm_gpu::nvUvmInterfaceUnregisterGpu as *const ())
        }
        0xe80e_c0d7_a4e7_c9b1 => {
            core::ptr::eq(target, uvm_leaf::nvUvmInterfaceMemoryCpuUnMap as *const ())
        }
        0xe9d8_e0a6_a003_8052 => {
            core::ptr::eq(target, uvm_gpu::nvUvmInterfaceInitFaultInfo as *const ())
                || core::ptr::eq(
                    target,
                    uvm_leaf::nvUvmInterfaceDestroyFaultInfo as *const (),
                )
        }
        0xe9de_8995_1311_ec0b => {
            core::ptr::eq(target, uvm_leaf::nvUvmInterfacePmaPinPages as *const ())
        }
        0xf671_ab33_3df6_9825 => core::ptr::eq(
            target,
            uvm_leaf::nvUvmInterfacePagingChannelsUnmap as *const (),
        ),
        0xf8a2_bf0c_bb0c_c2ab => {
            core::ptr::eq(target, uvm_leaf::nvUvmInterfaceQueryCaps as *const ())
        }
        0xf8b0_6dc5_6b7e_4c1c => core::ptr::eq(
            target,
            uvm_mapping::nvUvmInterfaceBindChannelResources as *const (),
        ),
        0xfc1f_4977_2378_c77e => {
            core::ptr::eq(
                target,
                uvm_mapping::nvUvmInterfaceFlushReplayableFaultBuffer as *const (),
            ) || core::ptr::eq(
                target,
                uvm_mapping::nvUvmInterfaceTogglePrefetchFaults as *const (),
            )
        }
        0xfd49_882d_e6ff_d66d => {
            core::ptr::eq(target, uvm_leaf::nvUvmInterfaceGetGpuInfo as *const ())
        }
        0xfdb4_d02f_2222_54a6 => {
            core::ptr::eq(target, uvm_gpu::nvUvmInterfaceDeviceDestroy as *const ())
        }
        // _ZTSFvP10timer_listE. The Rust timer delegates to the kernel directly.
        0xd11f_8ef2_3197_bc84 => {
            core::ptr::eq(target, uvm_platform::legacy_poll_timer as *const ())
        }
        _ => false,
    }
}
