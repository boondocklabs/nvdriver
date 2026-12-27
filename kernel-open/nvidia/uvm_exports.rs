// SPDX-License-Identifier: MIT

//! Export the Rust UVM interface ABI from the main nvdriver module.
//!
//! Linux 7.3 modpost reads `.export_symbol` records. The implementation of
//! every exported function lives in the Rust core object linked alongside us.

macro_rules! export_uvm_symbol {
    ($name:ident) => {
        core::arch::global_asm!(concat!(
            ".pushsection .export_symbol,\"a\"\n",
            ".balign 8\n",
            "__export_symbol_",
            stringify!($name),
            ":\n",
            ".asciz \"\"\n",
            ".ascii \"\\0\"\n",
            ".balign 8\n",
            ".quad ",
            stringify!($name),
            "\n",
            ".popsection\n",
        ));
    };
}

export_uvm_symbol!(nv_rs_uvm_iface_abi_word);
export_uvm_symbol!(nv_rs_uvm_iface_register_uvm_callbacks);
export_uvm_symbol!(nv_rs_uvm_iface_deregister_uvm_ops);
export_uvm_symbol!(nv_rs_uvm_iface_register_gpu);
export_uvm_symbol!(nv_rs_uvm_iface_unregister_gpu);
export_uvm_symbol!(nv_rs_uvm_iface_session_create);
export_uvm_symbol!(nv_rs_uvm_iface_session_destroy);
export_uvm_symbol!(nv_rs_uvm_iface_release_session_completions);
export_uvm_symbol!(nv_rs_uvm_iface_device_create);
export_uvm_symbol!(nv_rs_uvm_iface_device_destroy);
export_uvm_symbol!(nv_rs_uvm_iface_get_gpu_info);
export_uvm_symbol!(nv_rs_uvm_iface_get_fb_info);
export_uvm_symbol!(nv_rs_uvm_iface_get_ecc_info);
export_uvm_symbol!(nv_rs_uvm_iface_get_nvlink_info);
export_uvm_symbol!(nv_rs_uvm_iface_query_caps);
export_uvm_symbol!(nv_rs_uvm_iface_query_copy_engines_caps);
export_uvm_symbol!(nv_rs_uvm_iface_memory_alloc_fb);
export_uvm_symbol!(nv_rs_uvm_iface_memory_alloc_sys);
export_uvm_symbol!(nv_rs_uvm_iface_memory_free);
export_uvm_symbol!(nv_rs_uvm_iface_service_device_interrupts_rm);
export_uvm_symbol!(nv_rs_uvm_iface_own_page_fault_intr);
export_uvm_symbol!(nv_rs_uvm_iface_address_space_create);
export_uvm_symbol!(nv_rs_uvm_iface_address_space_destroy);
export_uvm_symbol!(nv_rs_uvm_iface_set_page_directory);
export_uvm_symbol!(nv_rs_uvm_iface_unset_page_directory);
export_uvm_symbol!(nv_rs_uvm_iface_p2p_object_create);
export_uvm_symbol!(nv_rs_uvm_iface_p2p_object_destroy);
export_uvm_symbol!(nv_rs_uvm_iface_tsg_allocate);
export_uvm_symbol!(nv_rs_uvm_iface_tsg_destroy);
export_uvm_symbol!(nv_rs_uvm_iface_channel_allocate);
export_uvm_symbol!(nv_rs_uvm_iface_channel_destroy);
export_uvm_symbol!(nv_rs_uvm_iface_filter_live_channels);
export_uvm_symbol!(nv_rs_uvm_iface_retain_channel_pages);
export_uvm_symbol!(nv_rs_uvm_iface_paging_channel_allocate);
export_uvm_symbol!(nv_rs_uvm_iface_paging_channel_destroy);
export_uvm_symbol!(nv_rs_uvm_iface_toggle_prefetch_faults);
export_uvm_symbol!(nv_rs_uvm_iface_report_fatal_error);
export_uvm_symbol!(nv_rs_uvm_iface_init_access_cntr_info);
export_uvm_symbol!(nv_rs_uvm_iface_destroy_access_cntr_info);
export_uvm_symbol!(nv_rs_uvm_iface_enable_access_cntr);
export_uvm_symbol!(nv_rs_uvm_iface_disable_access_cntr);
export_uvm_symbol!(nv_rs_uvm_iface_flush_replayable_fault_buffer);
export_uvm_symbol!(nv_rs_uvm_iface_has_pending_non_replayable_faults);
export_uvm_symbol!(nv_rs_uvm_iface_dup_address_space);
export_uvm_symbol!(nv_rs_uvm_iface_dup_allocation);
export_uvm_symbol!(nv_rs_uvm_iface_dup_memory);
export_uvm_symbol!(nv_rs_uvm_iface_free_duped_handle);
export_uvm_symbol!(nv_rs_uvm_iface_memory_cpu_map);
export_uvm_symbol!(nv_rs_uvm_iface_memory_cpu_unmap);
export_uvm_symbol!(nv_rs_uvm_iface_retain_channel_instance_v1);
export_uvm_symbol!(nv_rs_uvm_iface_bind_channel_resources);
export_uvm_symbol!(nv_rs_uvm_iface_stop_channel);
export_uvm_symbol!(nv_rs_uvm_iface_release_channel);
export_uvm_symbol!(nv_rs_uvm_iface_paging_channels_map);
export_uvm_symbol!(nv_rs_uvm_iface_paging_channels_unmap);
export_uvm_symbol!(nv_rs_uvm_iface_paging_channel_push_stream);
export_uvm_symbol!(nv_rs_uvm_iface_report_non_replayable_fault);
export_uvm_symbol!(nv_rs_uvm_iface_get_non_replayable_faults);
export_uvm_symbol!(nv_rs_uvm_iface_get_pma_object);
export_uvm_symbol!(nv_rs_uvm_iface_pma_register_eviction_callbacks);
export_uvm_symbol!(nv_rs_uvm_iface_pma_unregister_eviction_callbacks);
export_uvm_symbol!(nv_rs_uvm_iface_init_fault_info);
export_uvm_symbol!(nv_rs_uvm_iface_destroy_fault_info);
export_uvm_symbol!(nv_rs_uvm_iface_get_external_alloc_ptes);
export_uvm_symbol!(nv_rs_uvm_iface_get_external_alloc_phys_addrs);
export_uvm_symbol!(nv_rs_uvm_iface_get_channel_resource_ptes);
export_uvm_symbol!(nv_rs_uvm_iface_pma_alloc_pages);
export_uvm_symbol!(nv_rs_uvm_iface_pma_pin_pages);
export_uvm_symbol!(nv_rs_uvm_iface_pma_free_pages);
export_uvm_symbol!(nv_rs_uvm_iface_csl_init_context);
export_uvm_symbol!(nv_rs_uvm_iface_deinit_csl_context);
export_uvm_symbol!(nv_rs_uvm_iface_csl_rotate_key);
export_uvm_symbol!(nv_rs_uvm_iface_csl_rotate_iv);
export_uvm_symbol!(nv_rs_uvm_iface_csl_increment_iv);
export_uvm_symbol!(nv_rs_uvm_iface_csl_query_message_pool);
export_uvm_symbol!(nv_rs_uvm_iface_csl_log_encryption);
export_uvm_symbol!(nv_rs_uvm_iface_csl_encrypt);
export_uvm_symbol!(nv_rs_uvm_iface_csl_decrypt);
export_uvm_symbol!(nv_rs_uvm_iface_get_p2p_caps);
export_uvm_symbol!(nv_rs_uvm_iface_csl_sign);
export_uvm_symbol!(nv_rs_uvm_iface_access_bits_buf_alloc);
export_uvm_symbol!(nv_rs_uvm_iface_access_bits_buf_free);
export_uvm_symbol!(nv_rs_uvm_iface_access_bits_buf_dump);
export_uvm_symbol!(nv_rs_uvm_iface_access_bits_buf_push_hw_word);
export_uvm_symbol!(nv_rs_uvm_iface_register_uvm_events);
export_uvm_symbol!(nv_rs_uvm_iface_deregister_uvm_events);
