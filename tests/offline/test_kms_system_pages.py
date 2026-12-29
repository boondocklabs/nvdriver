# SPDX-License-Identifier: MIT
"""Exercise the native Rust KMS import and DRM attachment with mock RM pins."""
from pathlib import Path
import unittest

from native_fixture import KERNEL, function, run_rust


class KmsSystemPages(unittest.TestCase):
    def test_shared_pages(self):
        memory = (KERNEL / "nvidia-modeset/modeset_memory_native.rs").read_text()
        gem = (KERNEL / "nvidia-drm/drm_gem_native.rs").read_text()
        cache = (KERNEL / "nvidia/page_cache.rs").read_text()
        fixture = Path(__file__).with_suffix(".rs").read_text()
        run_rust(fixture.replace("// CACHE", cache[cache.index("#[derive"):cache.index("    pub(crate) fn apply")] + "}")
                 .replace("// IMPORT", "pub(super) " + function(memory, "import_fd")
                          + "\n" + function(memory, "import_file"))
                 .replace("// BACKING", memory[memory.index("enum Backing"):memory.index("pub(super) struct Entry")])
                 .replace("// PIN", "unsafe " + function(gem, "enter_backing")
                          + '\nunsafe extern "C" ' + function(gem, "gem_pin")))

    def test_registered_host_scanout(self):
        pins = (KERNEL / "nvidia/rmapi_pins.rs").read_text()
        view = (KERNEL / "nvidia/rmapi_system_view.rs").read_text()
        dma = (KERNEL / "nvidia/rmapi_host_dma.rs").read_text()
        fixture = Path(__file__).with_name("kms_register.rs").read_text()
        run_rust(fixture.replace("// REGISTER", "pub(super) unsafe " +
                                 function(pins, "nv_rs_rmapi_register_kms_pages")
                                 + "\npub(super) unsafe " + function(pins, "nv_rs_rmapi_register_offscreen_pages")
                                 + "\nunsafe " + function(pins, "register_kms_pages"))
                 .replace("// RELEASE", "pub(super) " + function(pins, "release_token")
                          + "\nunsafe " + function(pins, "nv_rs_rmapi_alloc_destroy"))
                 .replace("// ATOMIC", "unsafe " + function(view, "atomic_range")
                          + "\npub(super) " + function(view, "pin_atomic")
                          + "\npub(super) unsafe " + function(view, "clear_atomic_pins"))
                 .replace("// DMA", "pub(super) " + function(dma, "kms_span")),
                 cfg=("nv_rs_unified", "nv_rs_rmapi_edu"))
