# SPDX-License-Identifier: MIT
"""Extract the native display session and its status recorder for host tests."""

from native_fixture import function


def display_setup(source: str, *, with_dma=False) -> str:
    start = source.index("#[derive(Default)]\nstruct Setup")
    end = source.index("fn alloc_dma_context(", start)
    return source[start:end] + (function(source, "alloc_dma_context") if with_dma else "")
