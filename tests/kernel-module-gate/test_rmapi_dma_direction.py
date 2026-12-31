"""Read-only pinned user pages must be mapped DMA_TO_DEVICE in the IOMMU.

A user page pinned without FOLL_WRITE (`alloc->user_pinned && !alloc->writable`) can be a page-cache page of a
file the caller may only read. Every streaming map, unmap and sync of a DMA map record must use the direction the
record was created with, so the IOMMU (and a SWIOTLB bounce copy-back) never lets the device write such a page.
"""

import os
import re
import unittest
from pathlib import Path


ROOT = Path(os.environ.get("NV_RS_TEST_ROOT", Path(__file__).resolve().parents[2])).resolve()
NATIVE = ROOT / "kernel-open/nvidia"
DMA_CALL = re.compile(
    r"\b((?:__)?dma_map_sgtable|dma_unmap_sgtable|dma_map_page|dma_map_page_attrs|dma_unmap_page|dma_unmap_page_attrs"
    r"|dma_map_single|dma_unmap_single|__dma_sync_single_for_device|__dma_sync_single_for_cpu"
    r"|dma_sync_sgtable_for_device|dma_sync_sgtable_for_cpu)\s*\("
)


def strip_comments(src: str) -> str:
    src = re.sub(r"/\*.*?\*/", lambda m: re.sub(r"[^\n]", " ", m.group(0)), src, flags=re.S)
    return re.sub(r"//[^\n]*", "", src)


def call_args(src: str, open_paren: int) -> list[str]:
    """Top-level arguments of the call whose '(' is at `open_paren`."""
    depth, start, args = 0, open_paren + 1, []
    for i in range(open_paren, len(src)):
        c = src[i]
        if c in "([{":
            depth += 1
        elif c in ")]}":
            depth -= 1
            if depth == 0:
                args.append(src[start:i].strip())
                return args
        elif c == "," and depth == 1:
            args.append(src[start:i].strip())
            start = i + 1
    raise AssertionError("unbalanced call")


def body_of(src: str, header: re.Pattern) -> str:
    m = header.search(src)
    if not m:
        return ""
    i = src.index("{", m.end() - 1)
    depth = 0
    for j in range(i, len(src)):
        depth += {"{": 1, "}": -1}.get(src[j], 0)
        if depth == 0:
            return src[i:j + 1]
    raise AssertionError("unbalanced body")


class RmapiDmaDirectionTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.src = strip_comments((NATIVE / "rmapi_host_dma.rs").read_text())

    def test_record_keeps_its_direction(self) -> None:
        record = body_of(self.src, re.compile(r"\bstruct Mapping\s*\{"))
        self.assertIn("direction: b::dma_data_direction", record)
        self.assertIn("(*mapping).direction = direction;", self.src)

    def test_read_only_pins_map_to_device(self) -> None:
        self.assertRegex(self.src, r"\(\*allocation\).user_pinned && !\(\*allocation\).writable\s*\{\s*b::dma_data_direction::DMA_TO_DEVICE")
        # Only the driver-owned GTT and coherent allocators may bypass the
        # user-pin direction selection above.
        self.assertEqual(len(re.findall(r"\bmapping_new\(", self.src)), 4)
        private = body_of(self.src, re.compile(r"\bfn map_private_gtt\([^{}]*\{"))
        self.assertLess(private.index("!(*a).gtt"), private.index("mapping_new("))
        self.assertIn("mapping_new(&mut reference, gpu, (*allocation).count, BIDIRECTIONAL)", private)
        coherent = body_of(self.src, re.compile(r"\bfn insert_coherent\([^{}]*\{"))
        self.assertIn("mapping_new(&mut reference, gpu_id, 1, BIDIRECTIONAL)", coherent)

    def test_cpu_writes_refuse_read_only_pins(self) -> None:
        src = strip_comments((NATIVE / "rmapi_system_view.rs").read_text())
        region = body_of(src, re.compile(r"\bfn region\(.*?-> u32 \{", re.S))
        self.assertIn("!(*allocation).writable", region)
        for suffix, check in (("write", "len as u64, true"), ("cmpxchg_u64", "compare_exchange"), ("cmpxchg_u32", "compare_exchange")):
            body = body_of(src, re.compile(rf"\bfn nv_rs_rmapi_os_kernel_{suffix}\([^{{]*\{{"))
            self.assertIn(check, body)
        self.assertIn("!(*allocation).external.is_null() || !(*allocation).writable", src)

    def test_every_map_unmap_and_sync_uses_the_record_direction(self) -> None:
        calls = list(DMA_CALL.finditer(self.src))
        self.assertGreaterEqual(len(calls), 13)
        for call in calls:
            args = call_args(self.src, call.end() - 1)
            with self.subTest(call=call[1], args=args):
                self.assertIn(args[-2] if "map_" in call[1] else args[-1],
                              ("direction", "(*mapping).direction"))


if __name__ == "__main__":
    unittest.main()
