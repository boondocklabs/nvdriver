// SPDX-License-Identifier: MIT

//! Publish the Rust modeset and DRM validator ABI from the main module.

// Linux 7.3 modpost reads .export_symbol entries to publish the Rust ABI.
macro_rules! export_modeset_symbol {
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

export_modeset_symbol!(nv_rs_modeset_get_rm_ops);
export_modeset_symbol!(nv_rs_modeset_alloc_stack);
export_modeset_symbol!(nv_rs_modeset_free_stack);
export_modeset_symbol!(nv_rs_modeset_enumerate_gpus);
export_modeset_symbol!(nv_rs_modeset_open_gpu);
export_modeset_symbol!(nv_rs_modeset_close_gpu);
export_modeset_symbol!(nv_rs_modeset_op);
export_modeset_symbol!(nv_rs_modeset_set_callbacks);
export_modeset_symbol!(nv_rs_modeset_query_gpu_caps);
export_modeset_symbol!(nv_rs_modeset_register_irq_callback);
export_modeset_symbol!(nv_rs_modeset_unregister_irq_callback);
export_modeset_symbol!(nv_rs_modeset_dispatch_irq);
export_modeset_symbol!(nv_rs_modeset_vram_alloc);
export_modeset_symbol!(nv_rs_modeset_vram_free);
export_modeset_symbol!(nv_rs_modeset_vram_bar1_info);
export_modeset_symbol!(nv_rs_modeset_query_rm_mem);
export_modeset_symbol!(nv_rs_modeset_dma_alloc);
export_modeset_symbol!(nv_rs_modeset_dma_free);
export_modeset_symbol!(nv_rs_modeset_gsp_register_mem);
export_modeset_symbol!(nv_rs_modeset_gsp_alloc_ctxdma);
export_modeset_symbol!(nv_rs_modeset_gsp_bind_ctxdma);
export_modeset_symbol!(nv_rs_nvkms_param_size_580);
export_modeset_symbol!(nv_rs_nvkms_validate_alloc_device);
export_modeset_symbol!(nv_rs_nvkms_validate_event_interest);
export_modeset_symbol!(nv_rs_nvkms_validate_alloc_swap_group);
export_modeset_symbol!(nv_rs_nvkms_validate_free_device);
export_modeset_symbol!(nv_rs_nvkms_validate_query_disp);
export_modeset_symbol!(nv_rs_nvkms_validate_query_framelock);
export_modeset_symbol!(nv_rs_nvkms_validate_get_next_event);
export_modeset_symbol!(nv_rs_nvkms_validate_free_swap_group);
export_modeset_symbol!(nv_rs_nvkms_ownership_grab);
export_modeset_symbol!(nv_rs_nvkms_ownership_release);
export_modeset_symbol!(nv_rs_nvkms_ownership_is_owner);
export_modeset_symbol!(nv_rs_nvkms_ownership_release_device);
export_modeset_symbol!(nv_rs_nvkms_ownership_release_file);
export_modeset_symbol!(nv_rs_nvkms_surface_register);
export_modeset_symbol!(nv_rs_nvkms_surface_unregister);
export_modeset_symbol!(nv_rs_nvkms_surface_grant);
export_modeset_symbol!(nv_rs_nvkms_surface_grant_rm_device);
export_modeset_symbol!(nv_rs_nvkms_surface_acquire);
export_modeset_symbol!(nv_rs_nvkms_surface_release);
export_modeset_symbol!(nv_rs_nvkms_surface_release_device);
export_modeset_symbol!(nv_rs_nvkms_surface_release_file);
export_modeset_symbol!(nv_rs_nvkms_surface_pop_reaped_backing);
export_modeset_symbol!(nv_rs_nvkms_validate_fbcon_disabled_userspace);
export_modeset_symbol!(nv_rs_drm_validate_gem_alloc_nvkms);
export_modeset_symbol!(nv_rs_drm_validate_gem_import_userspace);
export_modeset_symbol!(nv_rs_drm_validate_semsurf_fence_ctx_create);
export_modeset_symbol!(nv_rs_drm_validate_semsurf_fence_create);
export_modeset_symbol!(nv_rs_drm_validate_semsurf_fence_wait);
export_modeset_symbol!(nv_rs_drm_validate_semsurf_fence_attach);
export_modeset_symbol!(nv_rs_drm_validate_gem_import_nvkms);
export_modeset_symbol!(nv_rs_drm_validate_gem_export_nvkms);
export_modeset_symbol!(nv_rs_drm_validate_gem_export_dmabuf);
export_modeset_symbol!(nv_rs_drm_validate_prime_fence_ctx_create);
export_modeset_symbol!(nv_rs_drm_validate_gem_prime_fence_attach);

export_modeset_symbol!(nv_rs_nvkms_validate_query_connector_static_data);
export_modeset_symbol!(nv_rs_nvkms_validate_query_connector_dynamic_data);
export_modeset_symbol!(nv_rs_nvkms_validate_query_dpy_static_data);
export_modeset_symbol!(nv_rs_nvkms_validate_query_dpy_dynamic_data);
export_modeset_symbol!(nv_rs_nvkms_validate_mode_index);
export_modeset_symbol!(nv_rs_nvkms_validate_mode);
export_modeset_symbol!(nv_rs_nvkms_validate_set_mode);
export_modeset_symbol!(nv_rs_nvkms_validate_set_cursor_image);
export_modeset_symbol!(nv_rs_nvkms_validate_move_cursor);
export_modeset_symbol!(nv_rs_nvkms_validate_set_lut);
export_modeset_symbol!(nv_rs_nvkms_validate_check_lut_notifier);
export_modeset_symbol!(nv_rs_nvkms_validate_idle_base_channel);
export_modeset_symbol!(nv_rs_nvkms_validate_flip);
export_modeset_symbol!(nv_rs_nvkms_validate_declare_dynamic_dpy_interest);
export_modeset_symbol!(nv_rs_nvkms_validate_set_dpy_attribute);
export_modeset_symbol!(nv_rs_nvkms_validate_get_dpy_attribute);
export_modeset_symbol!(nv_rs_nvkms_validate_get_dpy_attribute_valid_values);
export_modeset_symbol!(nv_rs_nvkms_validate_set_disp_attribute);
export_modeset_symbol!(nv_rs_nvkms_validate_get_disp_attribute);
export_modeset_symbol!(nv_rs_nvkms_validate_get_disp_attribute_valid_values);
export_modeset_symbol!(nv_rs_nvkms_validate_set_framelock_attribute);
export_modeset_symbol!(nv_rs_nvkms_validate_get_framelock_attribute);
export_modeset_symbol!(nv_rs_nvkms_validate_get_framelock_attr_valid_values);
export_modeset_symbol!(nv_rs_nvkms_validate_clear_unicast_event);
export_modeset_symbol!(nv_rs_nvkms_validate_get_3dvision_dongle_param_bytes);
export_modeset_symbol!(nv_rs_nvkms_validate_set_3dvision_aegis_params);
export_modeset_symbol!(nv_rs_nvkms_validate_set_layer_position);
export_modeset_symbol!(nv_rs_nvkms_validate_grant_permissions);
export_modeset_symbol!(nv_rs_nvkms_validate_acquire_permissions);
export_modeset_symbol!(nv_rs_nvkms_validate_revoke_permissions);
export_modeset_symbol!(nv_rs_nvkms_validate_query_dpy_crc32);
export_modeset_symbol!(nv_rs_nvkms_validate_register_deferred_request_fifo);
export_modeset_symbol!(nv_rs_nvkms_validate_unregister_deferred_request_fifo);
export_modeset_symbol!(nv_rs_nvkms_validate_join_swap_group);
export_modeset_symbol!(nv_rs_nvkms_validate_leave_swap_group);
export_modeset_symbol!(nv_rs_nvkms_validate_set_swap_group_clip_list);
export_modeset_symbol!(nv_rs_nvkms_validate_grant_swap_group);
export_modeset_symbol!(nv_rs_nvkms_validate_acquire_swap_group);
export_modeset_symbol!(nv_rs_nvkms_validate_release_swap_group);
export_modeset_symbol!(nv_rs_nvkms_validate_switch_mux);
export_modeset_symbol!(nv_rs_nvkms_validate_get_mux_state);
export_modeset_symbol!(nv_rs_nvkms_validate_enable_vblank_sync_object);
export_modeset_symbol!(nv_rs_nvkms_validate_disable_vblank_sync_object);
export_modeset_symbol!(nv_rs_nvkms_validate_notify_vblank);
export_modeset_symbol!(nv_rs_nvkms_validate_set_fliplock_group);
export_modeset_symbol!(nv_rs_nvkms_validate_enable_vblank_sem_control);
export_modeset_symbol!(nv_rs_nvkms_validate_disable_vblank_sem_control);
export_modeset_symbol!(nv_rs_nvkms_validate_accel_vblank_sem_controls);
export_modeset_symbol!(nv_rs_nvkms_validate_580_cmd_63);
export_modeset_symbol!(nv_rs_nvkms_validate_580_cmd_64);
