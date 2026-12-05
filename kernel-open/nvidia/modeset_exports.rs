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
