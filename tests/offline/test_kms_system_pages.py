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
                 .replace("// PIN", 'unsafe extern "C" ' + function(gem, "gem_pin")))
