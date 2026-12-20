# SPDX-License-Identifier: MIT
import unittest

from native_fixture import KERNEL, function


class TestDrmMasterLifecycle(unittest.TestCase):
    def test_open_and_postclose_own_unique_issuer(self):
        drm = KERNEL / "nvidia-drm"
        driver = (drm / "drm_module_native.rs").read_text()
        src = (drm / "drm_file_native.rs").read_text()
        for hook in ("open", "postclose"):
            self.assertIn(f"{hook}: Some(file::nv_rs_drm_{hook})", driver)
        self.assertIn("KBox::into_raw(owned)", function(src, "nv_rs_drm_open"))
        close = function(src, "nv_rs_drm_postclose")
        clear = close.index(".replace(ptr::null_mut())")
        release = close.index("release_issuer_permissions")
        self.assertLess(clear, release)
        self.assertLess(release, close.index("drop(KBox::from_raw(id))"))

    def test_master_permission_checks(self):
        src = (KERNEL / "nvidia-drm/drm_ioctls_native.rs").read_text()
        self.assertIn("b::drm_ioctl_flags_DRM_MASTER", src)
        self.assertGreaterEqual(src.count("        MASTER,"), 2)
