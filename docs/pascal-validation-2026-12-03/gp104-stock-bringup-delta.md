# GP104 stock PMU bringup delta before memory reclocking

Evidence: fresh GTX 1070 NVIDIA 580.178.04 mmiotrace, decoded in
`/tmp/gp104-stock-full/pmu-commands.csv`, compared with the Selkirk Pascal
adapter in `drivers/nvdriver/src/arch/pascal/pmu.rs`. This is a request and
register comparison, not proof that any one omitted request causes the clock
failure.

## Observed clock transition

Stock register `0x1373f4` stays `0x11` through PMU startup, changes to `0x111`
at about 23.4389 s, and later to `0x1111` for P0 (4004000 kHz target). The
first transition follows the low PERF request (unit `0x13`, function `0x0a`,
memory target 405000 kHz), PMGR load, thermal policy, voltage target, and a
unit `0x0d` function `0x0b` high clock request. It precedes the high PERF
request. Stock NVML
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

The original Selkirk adapter set `pmu_ls_start::Inputs.buffer = false` and
`second_surface = false`. A diagnostic adapter now maps both system-memory
regions in reserved DMA lease pages and registers the stock-form unit `0x04`,
function `0x00` descriptor (trace time 22.978567 s). Firmware accepts this
request, but the memory selector stays `0x11`. The mapping and descriptor are
verified missing setup, but are insufficient to reclock memory alone.

## Other setup omitted before the first transition

Stock sends, in order, five PMGR board groups (unit `0x18`, classes `0x2a`,
`0x26`–`0x29`), unit `0x0c` SET and function `0x01`, high-priority PG unit
`0x06` and unit `0x03` exchanges, the unit `0x04` request, PERFMON unit `0x11`
function `0x00`, PMGR GPIO pin setup (unit `0x18`, function `0x04`), and later
PMGR load (unit `0x18`, function `0x02`). The normal Selkirk board asset has
18 groups and omits the five PMGR groups and these initialization RPCs. Its
normal path also omits the PERF unit `0x13`, function `0x0a` request; a
diagnostic replay now sends it. Earlier isolated PMGR/PERFMON probes ended in
`INVALID_STATE (0x40)`; that result did not identify which prerequisite was
absent.

Stock also makes repeated unit `0x0c` function `0x02` calls, ACR calls, and a
low operating-point voltage/clock request before the first PERF request. A
status-zero PERF reply is insufficient evidence that memory reclocking
happened.

## Next discriminating experiment

Determine why unit `0x0c` function `0x01` returns `INVALID_ARGUMENT` despite
the captured surface bytes, and compare the exact voltage and unit `0x0d`
function `0x0b` clock request sequence immediately before the first stock
transition. Check PMU health and `0x1373f4` after each stage. Only benchmark
after the selector changes and SmolLM2 token IDs match stock.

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

Later diagnostics used the stock low clock point (278/1088/1088 MHz), stepped
voltage down to 625 mV, sent the stock low PERF request with its short-reply
control, then placed PMGR_LOAD before the high clock request. Low PERF,
PMGR_LOAD, thermal policy, and the later high PERF all returned status zero.
The Falcon remained running (`CPUCTL=0x40`), but `0x1373f4` remained `0x11`
through the high point. Calling ordinary `Transport::execute` for the PERF
request instead returned local `NOT_SUPPORTED (0x56)` because its control byte
is `3`; `execute_short_reply` is the correct transport entry point.

Stock unit `0x0c` SET has class `0`, a 0x410-byte group at surface offset
`0x43a60`, and a following function `0x01` request with offset `0x38000` and
length `0x3d0`. The stock host populated that 0x3d0-byte region before PMU
startup; the bytes match across three starts (SHA-256
`527a75b5514d0f38e9c2a4a8740a339998a116b3b43140990574b16cfb06d5e7`).
A disposable Selkirk VM uploaded those captured bytes, sent the group
(accepted), then sent function `0x01`, which returned firmware
`INVALID_ARGUMENT (0x1f)`. The same result occurred before uploading the
region. This leaves an unverified prerequisite or interpretation of that
request; captured bytes alone do not complete unit `0x0c` initialization.

Two further disposable 1070 runs ruled out simple command ordering around
this rejection. Moving SEC2 bootstrap until after the board groups, as in the
stock first-open trace, did not change the unit `0x0c` status. Moving unit
`0x04` buffer registration until after unit `0x0c`, as stock does, also left
the status at `0x1f`. This does not rule out the missing PG setup or a
surface/firmware interpretation mismatch. QEMU's virtual PIC and LAPIC showed
no in-service or pending LAPIC interrupt after the failure; the diagnostic
console did not show an interrupt storm.

A third run read back all 0x3d0 captured bytes from Selkirk's mapped PMU
super surface immediately before function `0x01`; every byte matched the
source, yet firmware again returned `0x1f`. This rules out a lost host upload
or a simple overwrite of that region before the command. It does not prove
the command interprets the offset as that surface member.

The stock high-priority sequence between unit `0x0c`
function `0x01` and unit `0x04` buffer registration. Its command functions are
unit `0x06`: `0x00`, `0x14`, `0x15`, `0x16`, `0x19`, `0x13`; unit `0x03`:
`0x06`, `0x09`; unit `0x06`: `0x13`; unit `0x03`: `0x06`, `0x09`; unit `0x06`:
`0x01`, `0x20`. A later diagnostic replayed all thirteen requests and did not
change the selector.

## Later request replay and PMU message service

A disposable Selkirk run replayed all thirteen high-priority PG requests in
the preceding sequence, then the stock PERFMON init/config, PMGR GPIO setup,
ten unit `0x0c` queries, two low PERFMON requests, six later high-priority PG
requests, PMGR load, thermal policy, and the post-PMGR clock setup. The PMU
accepted these requests and graphics bootstrap completed, but `0x1373f4`
remained `0x11`. Uploading 24 KiB of stock super-surface data around the
0x3d0-byte region also did not change the unit `0x0c` function `0x01`
`INVALID_ARGUMENT (0x1f)` result. That request remains unreproduced.

The first diagnostic left PMU IRQSTAT bit `0x40` pending and messages in the
queue while it passively waited after PMGR. Running `pmu_irq_service::service`
drained the messages (head equalled tail), cleared the pending interrupt, and
left CPUCTL `0x40`, yet the selector stayed `0x11`. QEMU's LAPIC showed no
pending or in-service host interrupt in the earlier failure. There is no
evidence of a host interrupt storm; a pending PMU message interrupt was a
real service omission in the diagnostic adapter.

The diagnostic also observed a PERFMON event `(0x11, 1)` and repeated PERF
events `(0x13, 0)`. The current adapter acknowledges these without executing
the stock callback. The stock `_nv050826rm` PERF callback calls
`_nv015017rm`, which processes sample data and can invoke a further Perf
routine. However, parsing the stock PMU message queue found the first
`(0x13, 0)` event at 23.508796 s, after the first selector transition at
about 23.4389 s. This callback cannot explain that first transition. The
stock messages between PMGR load and the transition are ordinary replies,
including those to the voltage and high clock requests.
