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
#include <drm/drm_blend.h>
#include <drm/drm_vblank.h>
#include "../nvidia-modeset/nv_rs_kms_abi.h"
#include <drm/drm_edid.h>
#include <drm/drm_probe_helper.h>
#include <linux/aperture.h>
#include <drm/clients/drm_client_setup.h>
#include <drm/drm_managed.h>
#include <drm/drm_fbdev_ttm.h>
#include <linux/sync_file.h>
#include <linux/dma-fence-chain.h>
#include <drm/drm_syncobj.h>
