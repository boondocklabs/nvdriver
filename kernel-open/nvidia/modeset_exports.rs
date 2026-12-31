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

#[no_mangle]
pub extern "C" fn nv_rs_device_file_initial_mode() -> u16 {
    crate::gpu_owner_native::params::initial_mode()
}

export_modeset_symbol!(nv_rs_device_file_initial_mode);
#[cfg(all(nv_rs_unified, not(nv_rs_rmapi_edu)))]
export_modeset_symbol!(nv_rs_modeset_register_bar1_revoke);
#[cfg(all(nv_rs_unified, not(nv_rs_rmapi_edu)))]
export_modeset_symbol!(nv_rs_modeset_register_display_pm);
#[cfg(all(nv_rs_unified, not(nv_rs_rmapi_edu)))]
export_modeset_symbol!(nv_rs_modeset_replay_device);
export_modeset_symbol!(nv_rs_modeset_get_rm_ops);
export_modeset_symbol!(nv_rs_modeset_get_rm_ops_form);
export_modeset_symbol!(nv_rs_modeset_interface);
export_modeset_symbol!(nv_rs_modeset_open_gpu_reset_aware);
export_modeset_symbol!(nv_rs_modeset_close_gpu_reset_aware);
export_modeset_symbol!(nv_rs_modeset_alloc_stack);
export_modeset_symbol!(nv_rs_modeset_free_stack);
export_modeset_symbol!(nv_rs_modeset_enumerate_gpus);
export_modeset_symbol!(nv_rs_modeset_open_gpu);
export_modeset_symbol!(nv_rs_modeset_close_gpu);
export_modeset_symbol!(nv_rs_modeset_op);
export_modeset_symbol!(nv_rs_modeset_set_callbacks);
export_modeset_symbol!(nv_rs_modeset_query_gpu_caps);
export_modeset_symbol!(nv_rs_modeset_query_bound_gpu_caps);
export_modeset_symbol!(nv_rs_modeset_register_irq_callback);
export_modeset_symbol!(nv_rs_modeset_unregister_irq_callback);
export_modeset_symbol!(nv_rs_modeset_rearm_vblank_intr);
export_modeset_symbol!(nv_rs_modeset_dispatch_irq);
export_modeset_symbol!(nv_rs_modeset_vram_alloc);
export_modeset_symbol!(nv_rs_modeset_vram_free);
#[cfg(nv_rs_unified)]
export_modeset_symbol!(nv_rs_modeset_scanout_slot_busy);
#[cfg(nv_rs_unified)]
export_modeset_symbol!(nv_rs_modeset_client_identity);
#[cfg(nv_rs_unified)]
export_modeset_symbol!(nv_rs_modeset_retry_scanout);
#[cfg(nv_rs_unified)]
export_modeset_symbol!(nv_rs_modeset_track_vram);
#[cfg(nv_rs_unified)]
export_modeset_symbol!(nv_rs_modeset_retire_vram);
#[cfg(nv_rs_unified)]
export_modeset_symbol!(nv_rs_modeset_park_dma);
#[cfg(nv_rs_unified)]
export_modeset_symbol!(nv_rs_modeset_release_client);
export_modeset_symbol!(nv_rs_modeset_vram_bar1_info);
export_modeset_symbol!(nv_rs_modeset_bar1_map);
export_modeset_symbol!(nv_rs_modeset_bar1_unmap);
export_modeset_symbol!(nv_rs_modeset_import_rm_file);
export_modeset_symbol!(nv_rs_modeset_pin_system_pages);
export_modeset_symbol!(nv_rs_rmapi_register_kms_pages);
export_modeset_symbol!(nv_rs_rmapi_register_offscreen_pages);
#[cfg(nv_rs_unified)]
export_modeset_symbol!(nv_rs_gpu_nice_set_drm_master);
export_modeset_symbol!(nv_rs_modeset_unpin_system_pages);
export_modeset_symbol!(nv_rs_modeset_plan_dp_dsc);
export_modeset_symbol!(nv_rs_modeset_calc_dp_sst_watermark);
export_modeset_symbol!(nv_rs_modeset_query_rm_mem);
export_modeset_symbol!(nv_rs_modeset_read_semsurf);
export_modeset_symbol!(nv_rs_trace_semsurf);
export_modeset_symbol!(nv_rs_trace_flip);
export_modeset_symbol!(nv_rs_trace_timeout);
export_modeset_symbol!(nv_rs_trace_failure);
export_modeset_symbol!(nv_rs_modeset_dma_alloc);
export_modeset_symbol!(nv_rs_modeset_dma_free);
export_modeset_symbol!(nv_rs_modeset_gsp_register_mem);
export_modeset_symbol!(nv_rs_modeset_gsp_alloc_ctxdma);
export_modeset_symbol!(nv_rs_modeset_gsp_bind_ctxdma);
export_modeset_symbol!(nv_rs_modeset_gsp_detach_pushbuf);
export_modeset_symbol!(nv_rs_nvkms_param_size_580);
export_modeset_symbol!(nv_rs_nvkms_validate_alloc_device);
export_modeset_symbol!(nv_rs_nvkms_validate_event_interest);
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
export_modeset_symbol!(nv_rs_nvkms_validate_set_cursor_image);
export_modeset_symbol!(nv_rs_nvkms_validate_move_cursor);
export_modeset_symbol!(nv_rs_nvkms_validate_set_lut);
export_modeset_symbol!(nv_rs_nvkms_validate_check_lut_notifier);
export_modeset_symbol!(nv_rs_nvkms_validate_idle_base_channel);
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
export_modeset_symbol!(nv_rs_nvkms_output_bpc);
export_modeset_symbol!(nv_rs_nvkms_mode_from_edid);
export_modeset_symbol!(nv_rs_nvkms_mode_validate);
export_modeset_symbol!(nv_rs_nvkms_edid_base_valid);
export_modeset_symbol!(nv_rs_nvkms_edid_name);
export_modeset_symbol!(nv_rs_nvkms_edid_sync_limits);
export_modeset_symbol!(nv_rs_nvkms_surface_exists);
export_modeset_symbol!(nv_rs_nvkms_surface_backing);
export_modeset_symbol!(nv_rs_nvkms_perm_grant);
export_modeset_symbol!(nv_rs_nvkms_perm_grant_rm_dev);
export_modeset_symbol!(nv_rs_nvkms_perm_acquire);
export_modeset_symbol!(nv_rs_nvkms_perm_commit);
export_modeset_symbol!(nv_rs_nvkms_perm_rollback);
export_modeset_symbol!(nv_rs_nvkms_perm_revoke_expl);
export_modeset_symbol!(nv_rs_nvkms_perm_revoke);
export_modeset_symbol!(nv_rs_nvkms_perm_has);
export_modeset_symbol!(nv_rs_nvkms_perm_has_head);
export_modeset_symbol!(nv_rs_nvkms_fifo_register);
export_modeset_symbol!(nv_rs_nvkms_fifo_unregister);
export_modeset_symbol!(nv_rs_nvkms_sg_alloc);
export_modeset_symbol!(nv_rs_nvkms_sg_free);
export_modeset_symbol!(nv_rs_nvkms_sg_grant);
export_modeset_symbol!(nv_rs_nvkms_sg_grant_rm_dev);
export_modeset_symbol!(nv_rs_nvkms_sg_acquire);
export_modeset_symbol!(nv_rs_nvkms_sg_commit);
export_modeset_symbol!(nv_rs_nvkms_sg_rollback);
export_modeset_symbol!(nv_rs_nvkms_sg_release);
export_modeset_symbol!(nv_rs_nvkms_sg_join);
export_modeset_symbol!(nv_rs_nvkms_sg_leave);
export_modeset_symbol!(nv_rs_nvkms_sg_set_clip);
export_modeset_symbol!(nv_rs_nvkms_dpy_attr_set);
export_modeset_symbol!(nv_rs_nvkms_dpy_attr_get);
export_modeset_symbol!(nv_rs_nvkms_dpy_attr_valid);
export_modeset_symbol!(nv_rs_nvkms_disp_attr_set);
export_modeset_symbol!(nv_rs_nvkms_disp_attr_get);
export_modeset_symbol!(nv_rs_nvkms_disp_attr_valid);
export_modeset_symbol!(nv_rs_nvkms_vblank_sync_en);
export_modeset_symbol!(nv_rs_nvkms_vblank_sync_dis);
export_modeset_symbol!(nv_rs_nvkms_vblank_sem_en);
export_modeset_symbol!(nv_rs_nvkms_vblank_sem_dis);
export_modeset_symbol!(nv_rs_nvkms_vblank_sem_accel);
export_modeset_symbol!(nv_rs_nvkms_fliplock_set);
export_modeset_symbol!(nv_rs_nvkms_mux_switch);
export_modeset_symbol!(nv_rs_nvkms_mux_get);
export_modeset_symbol!(nv_rs_nvkms_cmd64_mark);
export_modeset_symbol!(nv_rs_nvkms_state_rel_dev);
export_modeset_symbol!(nv_rs_nvkms_state_rel_file);
export_modeset_symbol!(nv_rs_dmabuf_export_gem);
export_modeset_symbol!(nv_rs_dmabuf_import_gem);
export_modeset_symbol!(nv_rs_dmabuf_revoke_gem);

#[cfg(nv_rs_unified)]
#[path = "modeset_sessions.rs"]
mod sessions;

#[cfg(nv_rs_unified)]
use core::pin::Pin;
#[cfg(nv_rs_unified)]
use kernel::{bindings as b, sync::Mutex};

#[cfg(nv_rs_unified)]
kernel::sync::global_lock! {
    unsafe(uninit) static SESSIONS: Mutex<sessions::Sessions> = sessions::Sessions::new();
}

#[cfg(nv_rs_unified)]
pub(crate) unsafe fn init_sessions() {
    // SAFETY: called once, before the first PCI binding can publish its device.
    unsafe { SESSIONS.init() };
}

#[cfg(nv_rs_unified)]
pub(crate) unsafe fn note_gpu_probe(pdev: *mut b::pci_dev, gpu: u32, id: u64) {
    // PCI holds pdev through remove. The matching verdict withdraws it
    // under this same lock before remove can relinquish the device.
    SESSIONS.lock().probe(gpu, id, pdev as usize);
}

#[cfg(nv_rs_unified)]
pub(crate) fn note_gpu_quiescence(gpu: u32, id: u64, clean: bool) -> bool {
    SESSIONS.lock().confirm(gpu, id, clean)
}

#[cfg(nv_rs_unified)]
pub(crate) fn may_release_dma(gpu: u32, session: u64) -> bool {
    SESSIONS.lock().releasable(gpu, session)
}

#[cfg(nv_rs_unified)]
pub(crate) fn get_active_device(gpu: u32) -> Option<(u64, *mut b::pci_dev)> {
    let sessions = SESSIONS.lock();
    let (id, device) = sessions.current(gpu)?;
    // SAFETY: the binding still holds this PCI device under the session
    // lock. The returned reference belongs to the coherent DMA allocation.
    let device = unsafe { b::pci_dev_get(device as *mut b::pci_dev) };
    (!device.is_null()).then_some((id, device))
}

#[cfg(nv_rs_unified)]
#[unsafe(no_mangle)]
pub(crate) fn nv_rs_modeset_dma_gpu_current_session(gpu: u32) -> u64 {
    SESSIONS.lock().current(gpu).map_or(0, |s| s.0)
}

#[cfg(nv_rs_unified)]
#[unsafe(no_mangle)]
pub(crate) fn nv_rs_modeset_dma_gpu_session_stop_confirmed(gpu: u32, session: u64) -> bool {
    SESSIONS.lock().stopped(gpu, session)
}

#[cfg(nv_rs_unified)]
export_modeset_symbol!(nv_rs_modeset_dma_gpu_current_session);
#[cfg(nv_rs_unified)]
export_modeset_symbol!(nv_rs_modeset_dma_gpu_session_stop_confirmed);
