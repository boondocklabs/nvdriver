# SPDX-License-Identifier: MIT
"""User copies must not stall hot unplug with a display reference held."""
import unittest

from native_fixture import KERNEL, function


def body(module, name):
    return function((KERNEL / f"nvidia-modeset/nvkms_{module}_native.rs").read_text(), name)


class UserCopyBeforeKmsRefTests(unittest.TestCase):
    def test_notify_vblank_writes_before_waiter(self):
        notify = body("events", "notify")
        reply = notify.index("request.write(16, &0u32)?")
        self.assertLess(reply, notify.index("event.into_raw()"))
        self.assertLess(reply, notify.index("kms_standalone_arm_vblank("))
        self.assertEqual(notify.count("request.write("), 1)

    def test_flip_reads_before_permissions(self):
        flip = body("display_controls", "flip")
        check = flip.index("permissions::require_flip(")
        self.assertLess(flip.index("request.read::<FlipRequest>"), check)
        # Native FLIP currently rejects the per-head array without reading it.
        self.assertNotIn("request.", flip[check:])
        self.assertNotIn("UserSlice", flip[check:])

    def test_dynamic_edid_override_releases_device_before_user_copy(self):
        query = body("queries", "dpy_dynamic")
        read = query.index("device.read(info.dpy_id")
        self.assertLess(query.index("if connected && !ignore_edid && !override_edid {"), read)
        self.assertLess(read, query.index("drop(device);"))
        self.assertLess(query.index("drop(device);"), query.index(".read_slice(&mut edid"))
        self.assertLess(query.index("drop(device);"), query.index(".writer(DYNAMIC_REPLY"))
        index = body("modes", "index")
        self.assertLess(index.index("drop(pin);"), index.index("request.write("))
