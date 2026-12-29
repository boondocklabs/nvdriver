# SPDX-License-Identifier: MIT
import unittest

from native_fixture import KERNEL, function


class ModesetCoreNotifierBindTests(unittest.TestCase):
    def test_core_notifier_ctxdma_bound_before_push(self):
        src = (KERNEL / "nvidia-modeset/modeset_display_session_native.rs").read_text()
        alloc = src.index("alloc_dma_context(gpu, client, NOTIFIER_MEMORY, NOTIFIER_CONTEXT")
        channel = src.index("allocate_display_channel(CORE_CHANNEL", alloc)
        bind = src.index("nv_rs_modeset_gsp_bind_ctxdma(gpu, client, CORE_CHANNEL, NOTIFIER_CONTEXT)", channel)
        init = src.index("self.initialise_c57d_core(NOTIFIER_CONTEXT)", bind)
        self.assertIn("0x003e, CHANNEL_DMA_BYTES", src[alloc:channel])
        self.assertIn('setup.rm("core notifier bind"', src[channel:bind])
        self.assertIn("!self.notify_bound || !", src[bind:init])
        commit = (KERNEL / "nvidia-modeset/modeset_hw_commit_native.rs").read_text()
        core = function(commit, "initialise_c57d_core", "    ")
        self.assertLess(core.index("(0x0208, context)"), core.index("stream.kickoff()"))
