/* SPDX-License-Identifier: MIT */

#include <drm/drm_device.h>
#include <drm/drm_fourcc.h>
#include <drm/drm_framebuffer.h>
#include <drm/drm_modeset_helper.h>
#include <drm/drm_atomic.h>
#include <drm/drm_atomic_helper.h>
#include <drm/drm_connector.h>
#include <drm/drm_crtc.h>
#include <drm/drm_encoder.h>
#include <drm/drm_gem_atomic_helper.h>
#include <drm/drm_modeset_helper_vtables.h>
#include <drm/drm_plane.h>
#include <drm/drm_prime.h>
#include <drm/drm_blend.h>
#include <drm/drm_vblank.h>
#include "../nvidia-modeset/nv_rs_kms_abi.h"
#include <drm/drm_edid.h>
#include <drm/drm_probe_helper.h>
#include <linux/aperture.h>
#include <drm/clients/drm_client_setup.h>
#include <drm/drm_managed.h>
#include <drm/drm_fbdev_ttm.h>
#ifdef CONFIG_DRM_FBDEV_EMULATION
#if __has_include(<drm/clients/drm_fbdev_helper.h>)
#include <drm/clients/drm_fbdev_helper.h>
#else
#include <drm/drm_fb_helper.h>
#endif
/* Rust's kernel bindings make drm_fb_helper opaque. Derive the field
 * offset from the exact headers used to build this module. */
static const unsigned int NV_RS_FBDEV_CLIENT_FILE_OFFSET = offsetof(struct drm_fb_helper, client.file);
#endif
#include <linux/sync_file.h>
#include <linux/dma-fence-chain.h>
#include <drm/drm_syncobj.h>
