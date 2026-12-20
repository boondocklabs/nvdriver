# SPDX-License-Identifier: MIT
import unittest

from native_fixture import KERNEL


class WorkqueueCompatTests(unittest.TestCase):
    def test_native_workqueues(self):
        for path in KERNEL.rglob("*.rs"):
            src = path.read_text()
            if path == KERNEL / "uvm_bridge/uvm_platform.rs":
                src = src.replace("#[cfg(not(nv_rs_system_percpu_wq))]\n"
                                  "        let queue = bindings::system_wq;", "")
            self.assertNotRegex(src, r"::system_(?:unbound_)?wq\b", str(path))

    def test_uvm_compat_probe(self):
        bridge = KERNEL / "uvm_bridge"
        self.assertIn("--cfg nv_rs_system_percpu_wq", (bridge / "uvm_platform.mk").read_text())
        platform = (bridge / "uvm_platform.rs").read_text()
        self.assertIn("let queue = bindings::system_percpu_wq;", platform)
        self.assertIn("#[cfg(not(nv_rs_system_percpu_wq))]", platform)
