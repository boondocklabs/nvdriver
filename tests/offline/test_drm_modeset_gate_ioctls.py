# SPDX-License-Identifier: MIT
"""The device and modeset lifetime gates must precede all sync and import operations."""
import unittest

from native_fixture import KERNEL, function


class ModesetGate(unittest.TestCase):
    def test_ioctls_check_live_modeset_after_device_pin(self):
        handlers = {
            "sync": ("prime_fence_ctx_create", "semsurf_fence_ctx_create",
                     "gem_prime_fence_attach", "semsurf_fence_attach", "semsurf_fence_create",
                     "semsurf_fence_wait", "semsurf_export_to_syncobj_point", "syncobj_get_syncfd"),
            "gem": ("gem_import_nvkms_memory", "gem_export_nvkms_memory",
                    "gem_export_dmabuf_memory", "gem_identify_object"),
        }
        for name, commands in handlers.items():
            source = (KERNEL / f"nvidia-drm/drm_{name}_native.rs").read_text()
            for cmd in commands:
                with self.subTest(command=cmd):
                    body = function(source, "nv_rs_ioctl_" + cmd)
                    pin = body.index("let _access = DeviceAccess::enter(dev)?;")
                    gate = body.index("atomic::kms_for_ioctls(dev)")
                    self.assertLess(pin, gate)
                    for operation in ("copy_user(", "GemRef::", "context(file,", "get_syncfd(file,"):
                        if operation in body:
                            self.assertLess(gate, body.index(operation))
