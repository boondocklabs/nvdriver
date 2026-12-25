"""User pages the GPU keeps are pinned with FOLL_LONGTERM, as stock does in os_lock_user_pages (os-mlock.c).

FOLL_* are enum constants in current kernels: `#ifdef FOLL_LONGTERM` compiles and is always false, so the flag was
silently missing.
"""

import re
import unittest

from test_rmapi_dma_direction import NATIVE, ROOT, strip_comments


class RmapiPinFlagsTests(unittest.TestCase):
    def test_user_pin_is_long_term_on_x86(self) -> None:
        # The native adapter uses long-term pins on all supported targets.
        src = strip_comments((NATIVE / "rmapi_pins.rs").read_text())
        self.assertRegex(src, r"let flags = b::FOLL_LONGTERM \| if writable \{ b::FOLL_WRITE \} else \{ 0 \};"
                              r"\s*pin\.pin\(&lock, start, pages, flags\)\?;")
        self.assertIn("b::pin_user_pages(next, chunk, flags,", src)

    def test_no_preprocessor_test_of_a_gup_flag(self) -> None:
        for path in sorted((ROOT / "kernel-open").glob("*/*.[ch]")):
            for line in strip_comments(path.read_text(errors="replace")).splitlines():
                self.assertIsNone(re.match(r"\s*#\s*(if|elif)\w*\b.*\bFOLL_", line), f"{path}: {line}")


if __name__ == "__main__":
    unittest.main()
