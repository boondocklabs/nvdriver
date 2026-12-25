"""Check the Rust DRM callback lock and lifetime boundaries."""
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "offline"))
from native_fixture import KERNEL, function


class Hotplug(unittest.TestCase):
    def test_no_event_under_the_lock_the_vblank_callback_takes(self):
        src = (KERNEL / "nvidia-drm/drm_registry_native.rs").read_text()
        acquire = function(src, "modeset_device")
        self.assertLess(acquire.index("DEVICES.lock()"), acquire.index("drm_dev_get"))
        self.assertNotIn("drm_kms_helper", acquire)
        self.assertIn("drm_dev_put", src[src.index("impl Drop for DeviceReference"):])
        for name in ("gpu_suspend", "gpu_resume", "hotplug", "send_hotplug"):
            body = function(src, name)
            self.assertNotIn("DEVICES.lock()", body)
            if name != "send_hotplug":
                self.assertIn("modeset_device(gpu)", body)
            if name in ("gpu_resume", "hotplug"):
                self.assertIn("send_hotplug(&dev)", body)
        event = function(src, "send_hotplug")
        self.assertLess(event.index("if b::drm_dev_enter"), event.index("drm_kms_helper_hotplug_event"))
        self.assertLess(event.index("drm_kms_helper_hotplug_event"), event.index("b::drm_dev_exit"))


if __name__ == "__main__":
    unittest.main()
