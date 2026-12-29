"""Generate the DRM types omitted or made opaque by the kernel Rust bindings."""
import argparse
import re
import subprocess
from pathlib import Path


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--bindgen", required=True)
    parser.add_argument("--kernel-bindings", type=Path, required=True)
    parser.add_argument("--header", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--depfile", type=Path, required=True)
    parser.add_argument("flags", nargs=argparse.REMAINDER)
    options = parser.parse_args()

    existing = options.kernel_bindings.read_text()
    complete = set(re.findall(r"^pub (?:struct|type|enum|union) (\w+)", existing, re.MULTILINE))
    opaque = set(re.findall(r"^pub struct (drm_\w+) \{\s+(?:pub _address: u8|_unused: \[u8; 0\]),", existing, re.MULTILINE))
    opaque -= {"drm_fb_helper", "drm_fb_helper_surface_size"}
    complete -= opaque
    # Use a complete format layout on kernels where the Rust type is opaque.
    complete.discard("drm_format_info")
    names = (
        "drm_gem_prime_import|drm_framebuffer|drm_framebuffer_funcs|drm_framebuffer_cleanup|"
        "drm_framebuffer_init|drm_format_info_min_pitch|drm_helper_mode_fill_fb_struct|"
        "drm_modeset_lock|drm_atomic_commit|drm_atomic_helper_(check_plane_state|update_plane|disable_plane|"
        "plane_reset|plane_duplicate_state|plane_destroy_state|set_config|page_flip|"
        "crtc_reset|crtc_duplicate_state|crtc_destroy_state)|"
        "drm_(plane|plane_state|plane_type|plane_funcs|plane_helper_funcs|plane_cleanup|"
        "crtc|crtc_state|crtc_funcs|crtc_helper_funcs|crtc_cleanup|crtc_vblank_on|"
        "crtc_vblank_off|crtc_vblank_get|crtc_arm_vblank_event|crtc_send_vblank_event|"
        "connector|connector_state|encoder|gem_plane_helper_prepare_fb)|"
        "drm_plane_create_blend_mode_property|DRM_MODE_BLEND_PREMULTI|"
        "DRM_MODE_FB_MODIFIERS|DRM_PLANE_NO_SCALING|DRM_FORMAT_MOD_(LINEAR|INVALID|VENDOR_NVIDIA)|"
        "nv_rs_kms_(gpu_caps|head_commit|connector_info|connector_type)|"
        "drm_connector_(funcs|helper_funcs|status|init|cleanup|attach_encoder)|"
        "drm_atomic_helper_connector_(reset|duplicate_state|destroy_state)|"
        "drm_(universal_plane_init|crtc_init_with_planes|encoder_init|encoder_funcs|"
        "encoder_cleanup|vblank_init|add_modes_noedid|set_preferred_mode|"
        "helper_probe_single_connector_modes)|drm_edid_(read_custom|connector_update|"
        "connector_add_modes|free)|DRM_CONNECTOR_POLL_HPD|"
        "aperture_remove_conflicting_pci_devices|drm_client_setup|__drmm_add_action_or_reset|"
        "drm_atomic_helper_shutdown|drm_kms_helper_(poll_init|poll_fini|poll_enable|poll_disable|hotplug_event)|"
        "NV_RS_FBDEV_CLIENT_FILE_OFFSET|drm_crtc_handle_vblank|drm_fbdev_ttm_driver_fbdev_probe|drm_mode_object_(find|put)|"
        "drm_connector_list_iter_(begin|next|end)|sync_file_(create|get_fence)|"
        "dma_fence_chain|drm_syncobj_(free|find|add_point|find_fence)"
    )
    cmd = [
        options.bindgen, str(options.header), "--use-core", "--ctypes-prefix", "kernel::ffi",
        "--no-doc-comments", "--no-layout-tests", "--no-rustfmt-bindings",
        "--rust-target", "1.85", "--rust-edition", "2024", "--wrap-unsafe-ops",
        "--allowlist-item", "^(" + names + ")$", "--depfile", str(options.depfile),
    ]
    complete = sorted(complete)
    for i in range(0, len(complete), 250):
        cmd += ["--blocklist-type", "^(" + "|".join(complete[i:i + 250]) + ")$"]
    cmd += ["-o", str(options.out), "--", *options.flags[1:]]
    return subprocess.run(cmd, check=False).returncode


if __name__ == "__main__":
    raise SystemExit(main())
