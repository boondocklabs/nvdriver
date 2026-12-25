# SPDX-License-Identifier: MIT
import unittest

from native_fixture import KERNEL, function, run_rust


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

    def test_firmware_handoff_needs_a_connector(self):
        src = (KERNEL / "nvidia-drm/drm_registry_native.rs").read_text()
        handoff = src.index("d::aperture_remove_conflicting_pci_devices")
        setup = src.index("atomic::setup_kms_objects")
        self.assertLess(setup, handoff)
        self.assertIn("(*device).connectors != 0", src[setup:handoff])
        self.assertLess(handoff, src.index("b::drm_dev_register"))

    def test_physical_displays_without_channels_have_no_virtual_fallback(self):
        path = KERNEL / "nvidia-modeset"
        src = (path / "modeset_connectors_native.rs").read_text()
        abi = (path / "modeset_connector_abi.rs").read_text()
        run_rust("""
#![allow(dead_code)]
use core::{ffi::c_void, ptr};
mod bindings { pub const EINVAL: i32 = 22; pub const ENODATA: i32 = 61; pub const ENOMEM: i32 = 12;
    pub unsafe fn msleep(_: u32) { panic!("unexpected retry"); }
}
mod connector {
""" + abi + """
}
use connector::*;
""" + src[src.index("const EINVAL"):src.index("#[path")] + src[
            src.index("impl Connector"):src.index('unsafe extern "C" {')
        ] + """
unsafe fn kms_rm_control(client: u32, _: u32, cmd: u32, data: *mut c_void, _: u32) -> u32 {
    if cmd == GET_SUPPORTED {
        unsafe { data.cast::<u32>().add(1).write(client) };
    }
    0
}
unsafe fn nv_rs_modeset_virtual_display() -> bool { true }
""" + src[src.index("fn control<T>"):src.index("#[no_mangle]")] + "unsafe " + function(
            src, "kms_query_connectors_native"
        ) + """
fn main() {
    for (mask, ready, expected, real) in [(0x2000,false,0,true), (0,false,1,false),
                                         (0x2000,true,1,true), (0,true,1,false)] {
        let mut count = 9;
        let mut physical = !real;
        let mut out = Connector::default();
        let rc = unsafe { kms_query_connectors_native(mask, 1, 1, 4, true, ready,
            &mut physical, &mut out, 1, &mut count) };
        assert_eq!((rc, count, physical), (0, expected, real));
        assert_eq!(out.dpy_id, if expected == 0 { 0 } else { mask.max(1) });
    }
}
""")

    def test_full_cursor_commit_waits_for_flip(self):
        src = (KERNEL / "nvidia-drm/drm_atomic_native.rs").read_text()
        body = function(src, "commit_topology")
        guard = body.index("if !(*state).async_update()")
        clear = body.index("set_legacy_cursor_update(false)")
        self.assertLess(guard, clear)
        self.assertLess(clear, body.index("drm_atomic_helper_commit("))
