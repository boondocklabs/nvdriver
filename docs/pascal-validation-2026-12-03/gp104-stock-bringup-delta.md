# GP104 stock PMU bringup delta before memory reclocking

Evidence: fresh GTX 1070 NVIDIA 580.178.04 mmiotrace, decoded in
`/tmp/gp104-stock-full/pmu-commands.csv`, compared with the Selkirk Pascal
adapter in `drivers/nvdriver/src/arch/pascal/pmu.rs`. This is a request and
register comparison, not proof that any one omitted request causes the clock
failure.

## Observed clock transition

Stock register `0x1373f4` stays `0x11` through PMU startup, changes to `0x111`
after its first low PERF request (unit `0x13`, function `0x0a`, memory target
405000 kHz), and later to `0x1111` for P0 (4004000 kHz target). Stock NVML
reports about 4006 MHz at P0. Selkirk remains `0x11` after a status-zero PERF
reply. A 10 ms sampler saw no transient transition. The stock and Selkirk
values of thirteen clock registers, including `0x137270` and `0x1373f4`,
match immediately before the stock transition. The stock trace shows no host
BAR0 write to the memory PLL or selector in that interval. The state change
therefore appears to be performed by the PMU, with the missing condition in
its earlier setup or command path.

## Earliest concrete divergence

Stock PMU Load maps a 0x19d0-byte system-memory buffer at PMU VA `0x4208000`
and a 0x1f5b0-byte system-memory surface at `0x420a000`. The mappings follow
the framebuffer super surface at `0x4000000`. The shared core models these in
`gpu/pmu_bar2.rs` and `gpu/pmu_ls_start.rs`, including the system-memory PTE
form `(iova >> 12) << 8 | 0xf`.

Selkirk sets `pmu_ls_start::Inputs.buffer = false` and `second_surface = false`.
Its `Access::page_size` and `address_space_map` reject both mappings, and its
page tables contain only the framebuffer surface. Stock later sends unit
`0x04`, function `0x00` at trace time 22.978567 s, with a descriptor referring
to `0x4208000` and size `0x19d0`. Selkirk sends no such request. This is a
verified bringup difference; whether it alone blocks memory reclocking is
unproven. The second surface's contents and all fields of the unit `0x04`
request still require decoding before replay.

## Other setup omitted before the first transition

Stock sends, in order, five PMGR board groups (unit `0x18`, classes `0x2a`,
`0x26`–`0x29`), unit `0x0c` SET and function `0x01`, high-priority PG unit
`0x06` and unit `0x03` exchanges, the unit `0x04` request, PERFMON unit `0x11`
function `0x00`, PMGR GPIO pin setup (unit `0x18`, function `0x04`), and later
PMGR load (unit `0x18`, function `0x02`). Selkirk's board asset has 18 groups
and omits the five PMGR groups and these initialization RPCs. It does send
PERF, voltage, thermal, clock, VFE, and fan requests, but not all in stock
order. Earlier isolated PMGR/PERFMON probes ended in `INVALID_STATE (0x40)`;
that result does not identify which prerequisite was absent.

Stock also makes repeated unit `0x0c` function `0x02` calls, ACR calls, and a
low operating-point voltage/clock request before the first PERF request. The
first stock memory selector transition occurs only after that low point and
the subsequent PERF request, not after its P0 request. A status-zero PERF
reply is insufficient evidence that memory reclocking happened.

## Next discriminating experiment

Map both system-memory regions using reserved IOVA pages in Selkirk's DMA
lease, verify PTEs and the stock unit `0x04` descriptor, then replay the
missing initialization in stock order, checking `0x1373f4` after each stage.
Only benchmark after the selector changes and SmolLM2 token IDs match stock.

## Isolated GTX 1070 runs on loom.local

The Selkirk adapter mapped both system-memory regions in reserved DMA lease
pages and booted the signed PMU, FECS/GPCCS and CE2 successfully. The
memory selector stayed `0x11`. Adding the stock-form unit `0x04` request
(576 bytes, accepted by the firmware) also completed bootstrap; the selector
still stayed `0x11`. Adding all five stock PMGR groups before that request
likewise completed bootstrap without changing the selector.

With those groups present, an additional PMGR_LOAD (unit `0x18`, function
`0x02`, zero patch mask) returned status zero immediately, but the later
graphics bootstrap and attempted PMU cleanup returned `INVALID_STATE (0x40)`.
This reproduces the earlier PMGR failure with the board groups and mappings
in place. The diagnostic sent PMGR_LOAD after Selkirk's high clock request;
stock sends it after its low operating point. The response does not establish
that the stock prerequisites or order were satisfied. The PMGR_LOAD was
removed from the normal Selkirk path after this run.

The next unresolved stock stage before buffer registration consists of unit
`0x0c` setup and high-priority PG unit `0x06`/`0x03` exchanges. Reproduce
those and the stock low operating point before retrying PMGR_LOAD. Read both
PMU health and selector after each request; a status-zero response alone did
not predict the subsequent health of this PMU.
