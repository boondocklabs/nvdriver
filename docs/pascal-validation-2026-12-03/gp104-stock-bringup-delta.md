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

Compare the remaining stock setup and asynchronous high-priority requests
before the first selector transition. The corrected unit `0x0c` image request
and voltage/clock order now succeed without changing the selector. Check PMU
health and `0x1373f4` after each stage. Only benchmark after the selector
changes and SmolLM2 token IDs match stock.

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
`0x43a60`, and a following function `0x01` request with fields `0x38000` and
`0x3d000`. The latter was initially misread as `0x3d0`. A diagnostic that
uploaded only 0x3d0 bytes and sent that incorrect field received firmware
`INVALID_ARGUMENT (0x1f)`. The same result occurred with no upload. The
0x3d0-byte prefix matches across three stock starts (SHA-256
`527a75b5514d0f38e9c2a4a8740a339998a116b3b43140990574b16cfb06d5e7`),
but it is only a prefix of a much larger image.

Two further disposable 1070 runs moved SEC2 bootstrap and unit `0x04` buffer
registration without changing the rejection of the incorrect request. Those
ordering tests do not establish a missing prerequisite. QEMU's virtual PIC
and LAPIC showed no in-service or pending LAPIC interrupt after the failure;
the diagnostic console did not show an interrupt storm.

A third run read back all 0x3d0 prefix bytes from Selkirk's mapped PMU super
surface immediately before function `0x01`; every byte matched, yet the
incorrect request still returned `0x1f`. It only rules out a lost prefix
upload or overwrite, not a missing image tail.

The stock high-priority sequence between unit `0x0c` function `0x01` and unit
`0x04` buffer registration has these command functions:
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
remained `0x11`. Uploading 24 KiB of stock super-surface data while still
sending the incorrect `0x3d0` field also left function `0x01` at `0x1f`.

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

## Corrected image request and stock-ordered voltage transition

Re-decoding the raw stock request at 22.963007 s gives little-endian words
`0x38000` at request offset `0x14` and `0x3d000` at `0x18`. The latter is not
`0x3d0`. A disposable Selkirk VM uploaded the captured stock surface region
`[0x38000, 0x75000)` and sent the exact 0x1c-byte request. The PMU accepted
it; PG and graphics bootstrap completed. This corrects the prior conclusion
that function `0x01` had an unresolved prerequisite. The capture is a
diagnostic image, not yet a source-independent firmware package.

The stock high-point sequence is voltage function `0x05` with target
843750 uV/minimum 812500 uV, clock function `0x0b` with GPC 3012000,
XBAR 2910000, SYS 2708000 kHz and the same voltage bounds, then voltage
function `0x02` with those bounds. The earlier Selkirk diagnostic completed
both voltage functions before the clock RPC and used minimum 843750 uV for
them. A second disposable VM used the stock order and bounds; all requests
returned success and GPU compute completed, but selector `0x1373f4` stayed
`0x11` after the clock RPC and after high PERF. Its effective memory clock
has therefore not been verified to scale, and no SmolLM2 benchmark is valid
yet.

## Request allocation sizes

The stock command heap header gives 84 bytes for the unit `0x04` buffer
registration at 22.978567 s and 232 bytes for both unit `0x13` function
`0x0a` PERF requests. With the transport's allocation formula
`(request_len + 0x17) & !3`, these correspond to aligned request lengths
0x40 and 0xd4. The Selkirk diagnostic previously sent both as 0x240-byte
requests. Its latest disposable run used the stock-sized requests, the
corrected unit `0x0c` image registration, and the stock voltage/clock order.
All were accepted and GPU compute still completed, but the selector stayed
`0x11` at the low point, after the high clock RPC, and after high PERF.

A post-task QMP snapshot showed PMU CPUCTL `0x40` (not halted), IRQSTAT
`0x61`, external-error register `0x8402e324`, message head 14 and tail 15.
These values were measured after Selkirk's failed cleanup, so they do not
establish whether the external error preceded the reclock attempt. Sample
them at the actual high clock RPC in a subsequent diagnostic.

The next disposable VM sampled immediately before the high voltage RPC,
after it, after the high clock RPC, and after the voltage readback. At all
four points CPUCTL was `0x40`, IRQSTAT and the external-error register were
zero, and message head equalled tail. Selector `0x1373f4` was `0x11` at
every point. Thus the PMU was running without a pending interrupt or external
error while it accepted the high clock request. The earlier post-task
external-error snapshot reflects a later state and cannot explain the
reclock failure.

The stock trace also sends unit `0x0d` function `0x0a` with feature 3 and
fields `(2, 4)` before the low PERF request, then `(2, 0)` immediately after
it. The Selkirk diagnostic initially omitted both while sending the later
post-PMGR `(0, 4)` request. A further disposable 1070 VM replayed both in
stock order, alongside the corrected image request and stock-sized PERF RPC.
The requests were accepted and compute completed, but `0x1373f4` still
remained `0x11` at the low and high points. These feature requests alone do
not explain the missing memory reclock.

## Callback-form unit 0x02 request

Stock posts a high-priority unit `0x02`, function `0x00` request at
23.411977 s, between its low-voltage function `0x05` and function `0x02`.
The 0x20-byte request has control byte 1 and words `0x2d8`, `0x38` at offsets
`0x18`, `0x1c`; the command heap header allocates 52 bytes at offset zero.
The message queue returns a normal reply for its sequence at 23.413065 s.
The original `_nv052461rm` posts control-1 requests only with a non-null
callback. The shared transport now has a bounded request-and-reply entry
point for diagnostics that posts the same wire form without running the host
callback body.

A disposable Selkirk VM sent the captured request between its final low
voltage function `0x05` and function `0x02`. The PMU halted while processing
it (CPUCTL `0x50`, halt IRQ `0x11`, no external error), so the request cannot
yet be replayed safely as a standalone command. The visible request words
and 52-byte command allocation match stock, but the command evidently also
depends on state or data not staged by this diagnostic. The VM was stopped;
the GTX 1070 remained bound to `vfio-pci`. This negative result does not
establish that omitting unit `0x02` is what prevents memory reclocking.

The stock binary's `_nv016035rm` is the only direct `_nv052461rm` callsite
found with the unit-2 `0x201` command prefix. On one path it
copies a variable-length sequence to a `0x724`-byte buffer, stores the sequence
offset and word count at buffer offsets `0x718` and `0x71c`, then posts a
control-1 unit-2 command containing that buffer with a `0x720`-byte request.
On its `0x20`-byte command path, it derives the first
request word from a difference between two caller-provided addresses and the
second from a caller-provided count multiplied by four. It copies the first
word's `0x2d8` source bytes into a staging area via `_nv052695rm`
(`os_mem_copy`), calls
`_nv052565rm` to validate a memory object, then writes the two words into the
short command and posts it. This makes `0x2d8` and `0x38` sequence
position/size parameters rather than a self-contained script. The diagnostic
only replayed the final command and did not recreate the caller's staging
state. Its PMU halt is a single fault indication, with no evidence of an
interrupt storm.

A fresh stock VM capture resolved the missing data. A tracefs probe on
`os_mem_copy` recorded exactly one `0x2d8`-byte copy during first GPU open;
its return address was `_nv016035rm+0x4e6`, the call immediately preceding
the short unit-2 command. The full source bytes are preserved in
`gp104-stock-sequence-728.bin` (SHA-256
`db2f69af420380ce98ea6a4d759c6ff79438ff1ac68b2a425b862cdf241b428e`).
The copy destination ended in `0x210f60`; subtracting the stock staging
offset `0x206f60` yields a page-aligned mapping base. The sequence references
register `0x1373f4` seven times with encoded values from `0x00010011` through
`0x00000111`. The stock VM then reached P0 and reported a 4006 MHz memory
clock. This proves that the short request is accompanied by a separate script
write at surface offset `0x206f60`; the next Selkirk diagnostic must stage the
captured script there before posting the request.

## Staged sequences and PLL halt

Staging the 728-byte sequence at PMU surface offset `0x206f60` before the
short unit-2 request advances the Selkirk GP104 memory selector from `0x11`
to `0x111`. The PMU remains running and the CUDA smoke completes. This
isolates the missing staging write as the cause of the earlier unit-2 halt.

The stock trace has four more staged unit-2 sequences in the initial P0
transition. Their captured bytes, in request order, are:

| Fixture | Request length word | SHA-256 |
| --- | ---: | --- |
| `gp104-stock-sequence-2cc-intermediate.bin` | `0x2cc` | `398c508f689db6cd8309c19b14c3e19298afdcc389a5dc2e4150fd0f152975e5` |
| `gp104-stock-sequence-4c4-pll.bin` | `0x4c4` | `98e7e3948098b72f44ba2527acbabd32c39850a40499a512487506b82b322455` |
| `gp104-stock-sequence-41c-p0.bin` | `0x41c` | `7ed4dd49795b06905a9f13410a832e1581b5bf5117252ae0cf656e2a0dd65b97` |
| `gp104-stock-sequence-2cc-p0.bin` | `0x2cc` | `045f0810aa65ef768a31c70f1b4fe6d8fecca909fc170d43e056b8fb5edb80cd` |

The first 716-byte intermediate sequence completes on Selkirk. The 1220-byte
PLL sequence changes selector `0x111` to `0x12`, then the PMU halts
asynchronously. A capture at the halt shows CPUCTL `0x50`, PC `0xa9f`, SP
`0x290c`, EXCI `0x0102e472`, and zero external and BAR0 error status.
The console shows four unit-`0x13` events across the run; it does not show an
interrupt storm. The `0x851` IRQ status sampled after the halt contains the
halt indication and does not identify its root cause. The final two P0
sequences have not been attempted because the PLL sequence halts first.
The VM was stopped and the host GPU remained on `vfio-pci`.

A second disposable run on the updated pure-rust branch captured the halted
Falcon's branch trace: `0xa85, 0xa72, 0x37b3, 0x1d4e, 0x27ff, 0x1d4a,
0x37af, 0xa61` (most recent first). The halt PC is again `0xa9f`; CSW is
`0x00300000`, CTX `0`, IMB `0x01f81571`, DMB `0x01f81883`, and EXCI
`0x0102e462`. The script had written selector `0x12` and the following
readbacks match its programmed values: `0x9a082c = 0x00050000`,
`0x9a0830 = 0x0067a090`, `0x9a0248 = 0x14144444`,
`0x9a0290 = 0x1e64dc50`, `0x9a0294 = 0x29878297`, and
`0x9a0610/0x9a0614 = 0x40044e77`. The failing stage is therefore after
these memory-controller writes, rather than an immediate script staging or
BAR0 access failure. The effective Selkirk memory clock and a stock snapshot
at this exact intermediate step still need direct measurement. The VM was
stopped; `vfio-pci` still owns the host GPU.

The disposable stock-driver guest, using NVIDIA 580.178.04 kernel and NVML,
reached P0 with a reported 4006 MHz memory clock, 1506 MHz graphics clock,
and 38 C GPU temperature. A read-only BAR0 snapshot at that point showed
selector `0x1373f4 = 0x1111`, `0x9a082c = 0x00150000`,
`0x9a0830 = 0x00271091`, `0x9a0290 = 0x0410190c`, and
`0x9a0610/0x9a0614 = 0x30033e77`. These differ from Selkirk's halted
intermediate state as expected for a completed P0 transition. The stock guest
was stopped and the GTX 1070 remains bound to host `vfio-pci`.

## Isolating the failed high-memory transition

The 1220-byte stock script is a PMU SEQ program. It writes the memory
controller, then waits for `(FBPA[0..3] + 0x974) & 0xf == 0` twice. A fast,
read-only stock-guest BAR0 sampler saw all four registers at zero at selector
`0x111`, at the intermediate-script marker `0x100778 = 0x82000433`, and at
selector `0x12`. In Selkirk, all four were zero after the 716-byte
intermediate script but became `0xa` in the 1220-byte script, with selector
`0x12`; the Falcon then halted. Thus the status divergence starts inside
the high-memory PLL script. The four registers are the Pascal per-FBPA
status window; a community decoder calls their low two-bit fields memory
training status, but that interpretation has not been independently verified
on this GP104. The script's own zero wait condition and the stock/Selkirk
comparison do not depend on that label.

The stock guest's intermediate marker and Selkirk's post-intermediate read
matched at `0x9a082c = 0x00150000`, `0x9a0830 = 0x00271091`,
`0x9a0290 = 0x0410190c`, `0x9a0610 = 0x40033e77`,
`0x9a0200 = 0x028f9800`, and `0x9a0978 = 0x887a3e0f`.
Two other inputs differed: stock live VID period/duty was `0xa0/0x58`
and register `0x137270` was `0x87100006`; Selkirk was `0xa0/0x57`
and `0x87100003`. The stock high clock and voltage RPC payloads exactly
match Selkirk's constructed bytes. Removing Selkirk's extra 625-to-812.5 mV
manual ramp did not change the pre-PLL VID or clock-control difference.
A bounded wait with PMU message service also left them unchanged.

An isolated diagnostic used the PMU voltage API to reach the stock live VID
`0xa0/0x58` before the PLL script. Clock control remained `0x87100003`;
the script again produced `0xa` in all four status registers and halted the
PMU. The one-step VID difference alone is therefore insufficient to explain
the failure. The remaining concrete lead is the different clock-control
state or an earlier setup dependency that produces it. The disposable VMs
were stopped and the host card remained on `vfio-pci`.

## Clock-control and interrupt check, 2026-12-08

The fresh stock MMIO trace has a host-side sequence immediately after the
low unit-3 function-9 request: `0xeac4=0x87100006`,
`0xeac0=0x20000003`, `0xe8c0=0`, `0x137270=0x87100006`,
`0xeb80=0x02020011`, `0x02020010`, `0x02020012`, and
`0xe9a0=0x10000000`. After the PLL sequence it writes
`0x137270=0x87100003`, `0xe9a0=0`, `0xeb80=0x02020010`, and
`0xeb90=0xf25f0000`.

Three disposable Selkirk runs tested the bounded `0x137270` transition,
then that transition plus an explicit 850000-uV PMU request, then the
complete observed host-side sequence with the same voltage request. The
first run stopped at its pre-PLL guard because VID stayed `0xa0/0x57`.
The latter two reached `0xa0/0x58` and `0x137270=0x87100006` before
the PLL script. Both still reached selector `0x12`, read `0xa` from all
four `FBPA+0x974` status registers, and halted the PMU at PC `0xa9f`.
The complete host-side sequence is therefore insufficient to explain the
stock/Selkirk training difference. The stock trace also has many host
memory-controller writes in the same interval, including `0x9a0468`,
`0x9a0420`, `0x9a0400`, and repeated `0x9a0918` training-pattern writes.
Their exact role and Selkirk pre-PLL state remain to be compared.

The host GTX 1070 `vfio-intx` line read eight accumulated interrupts during
the test runs, and the Selkirk PMU logs showed bounded asynchronous service
passes. This is evidence against a host interrupt storm. PMU `IRQSTAT`
`0x11` or `0x851` was sampled after the Falcon halt and includes the halt
bit; it does not indicate repeated hardware IRQ delivery. Every disposable
VM was stopped; the host GPU remained bound to `vfio-pci`.

At the pre-PLL boundary, Selkirk still held the initial values in six
memory-controller registers where stock had written `0x9a0468=0x39c01005`,
`0x9a0420=0x142`, `0x9a0400=0x1707`, `0x9a0410=0x30018707`,
`0x9a0440=0x22444f40`, and `0x9a0444=0x0466001f`. A guarded diagnostic
applied these exact six writes; all six pre-PLL readbacks then matched stock,
but the PLL script still produced `0xa` in all four FBPA status registers.
The stock host MMIO trace also has a contiguous 1,510-write block to
`0x9a` memory-controller registers before the first staged memory script.
Replaying that complete block in the same disposable Selkirk VM likewise
left the PLL script failing with four `0xa` statuses. The block capture was
12,080 bytes of little-endian address/value pairs, SHA-256
`ed935464d390e321665d47e2909bd21e40a0ad657040f3835e6ae07772c073fe`.
This test fixture remained outside the repository because replay did not
establish it as a working bringup requirement. The VM was stopped; host GPU
ownership returned to `vfio-pci`.

## Live stock clock snapshot and fabric-divider check, 2026-12-08

A fresh stock-driver VM reached P0 at NVML 4006 MHz memory and 1506 MHz
graphics. Its read-only BAR0 sampler captured selector `0x111` at the
intermediate-script marker `0x100778=0x82000433`. The captured clock
registers matched Selkirk's pre-PLL snapshot except for `0x1371d0` and
`0x1371d8`: stock read `0x87100202`, Selkirk `0x87100001`. The fresh
stock MMIO trace has the corresponding host writes at 23.417054 and
23.417058 seconds. Stock `0x1371d4` and Selkirk `0x1371d4` both read
`0x01100000`.

The stock sampler saw VID duty `0x57` at the intermediate marker and after
the successful selector-`0x12` transition. This differs from the earlier
stock sample that saw `0x58` before PLL, so `0x58` is not a proven fixed
precondition. Selkirk was tested at both duties. A guarded diagnostic wrote
the two stock fabric-divider values after the high clock SET request.
Both read back `0x87100202`; the 1220-byte PLL script still changed
selector to `0x12`, produced `0xa` on all four FBPA status registers, and
halted at PC `0xa9f`. A second run without the extra 850000-uV request
matched stock's live `0x57` and failed in the same way.

The expanded pre-PLL snapshot found `0xe8c0=0` in stock and `0xe8c0=1`
in Selkirk. The Selkirk value was already `1` after the low memory sequence
and stayed `1` through PLL. A guarded direct zero write immediately before
PLL did not hold zero. The stock trace writes zero to `0xe8c0` before the
first staged memory sequence and does not write it again until after PLL.
One combined Selkirk run replayed the full 1,510-write host pretraining
block, used the stock fabric dividers, and kept VID duty `0x57`; `0xe8c0`
remained `1`, and all four FBPA status registers still became `0xa`.
This isolates a clock/source state difference that copied host writes alone
have not resolved. All disposable VMs were stopped, with the host GPU back
under `vfio-pci`.

## Matched VBE-posted training and P0, 2026-12-08

The preceding `0xe8c0` theory did not survive a matched comparison: a fresh
stock primary-VGA VM also read `0xe8c0=1` during its successful transition.
Its host trace had eight early `0x9a` writes after VBIOS POST, a ninth
`0x9a0160=0x13` before the first low clock request, and the 1,510-write
controller sweep. The earlier sweep-only replay omitted the first nine.
The VBE-posted stock PMU scripts also have a 12-byte leading header absent
from the earlier cold-boot captures. A Selkirk VM with the nine writes,
ordered sweep, and matched scripts reached selector `0x1111`, with all four
FBPA status registers zero after the PLL and P0 sequences. The CUDA sm_61
scratch kernel completed. This is replacement-hardware execution evidence;
the individual causal contribution of each change remains unisolated.

The ordered sweep is recorded in `src/nvidia/src/gpu/gp104_stock_host_pretraining.bin`
as 1,510 little-endian register/value pairs (12,080 bytes, SHA-256
`ed935464d390e321665d47e2909bd21e40a0ad657040f3835e6ae07772c073fe`).
The eight early writes and separate ninth write are in
`gp104_memory_reclock.rs`. The Selkirk adapter calls these shared routines.
The matched stock PMU payloads are retained here as
`gp104-primary-aligned-low.bin` (740 bytes, SHA-256
`6ef60586c0d4bb27225a9c2c6a9da570748ae21238da50be4987af34a3afd0c0`),
`gp104-primary-aligned-intermediate.bin` (728 bytes, SHA-256
`9474b0b39e771c232e69a3870b545bed223c5d667cd671de817da7b25545e225`),
and `gp104-primary-aligned-pll.bin` (1,232 bytes, SHA-256
`52646aa64b94f17f579583d9eecb6878af048550555bf9bd1bd7157cd73307f1`).

In a second disposable VM, Selkirk ran SmolLM2 Q8_0 with two four-token
doorbells at 87.72 tokens/s and 45.60 ms median batch latency. Its first
seven token IDs matched the saved baseline, but the eighth was `2` rather
than `7042`; correctness is unresolved. The saved baseline was 76.54
tokens/s, while an earlier P0 graphics run reached 89.99 tokens/s, so this
run does not establish a repeatable inference speedup. Selkirk's P0
selector, `0x132000`, `0x132004`, `0x132010`, `0x132020`, `0x132024`,
`0x132030`, `0x137300`, and `0x9a0e00` matched a stock VM whose NVML
reported 4006 MHz memory and 1506 MHz graphics. Selkirk's `0x9a0050`
remained `0xff1010fd` versus stock's `0xff1004fd`. Selkirk telemetry does
not yet report an independently measured effective memory rate.

The integrated adapter was rebuilt against this pure-rust change and run in
a fresh VM. It again reached `0x1111` with zero FBPA status and decoded eight
tokens in two doorbells at 87.93 tokens/s; its eighth ID was again `2`.
After the replay, the host GTX 1070 MSI counter stayed at 8,864 across a
three-second idle window. There was no continuing interrupt storm. The VM
was stopped and the host card remained bound to `vfio-pci`.
