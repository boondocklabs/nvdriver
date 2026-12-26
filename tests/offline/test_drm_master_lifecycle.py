# SPDX-License-Identifier: MIT
import unittest

from native_fixture import KERNEL, function, run_rust_case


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

    def test_master_drop_quiesces_outputs_without_console(self):
        drm = KERNEL / "nvidia-drm"
        driver = (drm / "drm_module_native.rs").read_text()
        self.assertIn("master_drop: Some(file::nv_rs_drm_master_drop)", driver)
        source = (drm / "drm_file_native.rs").read_text()
        gem = (drm / "drm_gem_native.rs").read_text()
        gate = gem[gem.index("pub(super) struct DeviceAccess"):gem.index("pub(super) struct GemRef")]
        run_rust_case(r"""
#![allow(non_camel_case_types)]
use core::cell::Cell;
const ENODEV: i32 = -19;
thread_local! {
    static MODESET: Cell<bool> = const { Cell::new(false) };
    static FBDEV: Cell<bool> = const { Cell::new(false) };
    static ENTERED: Cell<bool> = const { Cell::new(false) };
}
fn nv_rs_drm_modeset_enabled() -> bool { MODESET.get() }
fn nv_rs_drm_fbdev_enabled() -> bool { FBDEV.get() }
mod b {
    use super::*;
    pub struct drm_file;
    pub struct drm_device { pub unplugged: bool, pub enters: u32, pub shutdowns: u32 }
    pub unsafe fn drm_dev_enter(dev: *mut drm_device, idx: &mut i32) -> bool {
        // SAFETY: The fixture supplies the same device throughout the callback.
        let dev = unsafe { &mut *dev };
        dev.enters += 1;
        if dev.unplugged { return false; }
        assert!(!ENTERED.replace(true));
        *idx = 7;
        true
    }
    pub unsafe fn drm_dev_exit(index: i32) {
        assert_eq!(index, 7);
        assert!(ENTERED.replace(false));
    }
}
mod drm_ext {
    use super::*;
    pub unsafe fn drm_atomic_helper_shutdown(dev: *mut b::drm_device) {
        assert!(ENTERED.get());
        // SAFETY: The successful enter keeps the device alive.
        unsafe { (*dev).shutdowns += 1 };
    }
}
""" + gate.replace("pub(super)", "pub(crate)") + 'unsafe extern "C" ' + function(
            source, "nv_rs_drm_master_drop"
        ) + """
fn main() {
    for (modeset, fbdev, unplugged, enters, shutdowns) in [
        (true, false, false, 1, 1), (false, false, false, 0, 0),
        (true, true, false, 0, 0), (true, false, true, 1, 0),
    ] {
        MODESET.set(modeset);
        FBDEV.set(fbdev);
        let mut dev = b::drm_device { unplugged, enters: 0, shutdowns: 0 };
        // SAFETY: Both fixture objects live through the synchronous callback.
        unsafe { nv_rs_drm_master_drop(&mut dev, &mut b::drm_file) };
        assert_eq!((dev.enters, dev.shutdowns), (enters, shutdowns));
        assert!(!ENTERED.get());
    }
}
""", "drm_master_lifecycle (master drop)")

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
        run_rust_case("""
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
""", "drm_master_lifecycle (physical connectors)")

    def test_full_cursor_commit_waits_for_flip(self):
        src = (KERNEL / "nvidia-drm/drm_atomic_native.rs").read_text()
        body = function(src, "commit_topology")
        guard = body.index("if !(*state).async_update()")
        clear = body.index("set_legacy_cursor_update(false)")
        self.assertLess(guard, clear)
        self.assertLess(clear, body.index("drm_atomic_helper_commit("))
