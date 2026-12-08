#!/usr/bin/env python3
"""Check the native Rust DRM exit keeps vblank callbacks alive through shutdown."""
from pathlib import Path
import unittest

ROOT = Path(__file__).resolve().parents[2]
MODULE = ROOT / "kernel-open/nvidia-drm/drm_module_native.rs"
REGISTRY = ROOT / "kernel-open/nvidia-drm/drm_registry_native.rs"


class DrmExitOrder(unittest.TestCase):
    def test_heads_shut_down_before_callbacks_disconnect(self):
        body = MODULE.read_text().split("impl Drop for NvDrm", 1)[1]
        self.assertLess(body.index("registry::shutdown_heads()"),
                        body.index("set_callbacks(ptr::null())"))

    def test_shutdown_not_under_registry_lock(self):
        body = REGISTRY.read_text().split("pub(super) fn shutdown_heads()", 1)[1]
        body = body.split("pub(super) fn destroy_devices()", 1)[0]
        self.assertLess(body.index("let list = DEVICES.lock()"),
                        body.index("drm_atomic_helper_shutdown(dev)"))
        self.assertIn("let mut refs", body)
        self.assertIn("drm_dev_get(dev)", body)
        self.assertIn("drm_dev_put(dev)", body)


if __name__ == "__main__":
    unittest.main()
