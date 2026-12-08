# GP104 memory-clock transition in Selkirk

Observed on the GTX 1070 at `loom.local` with the stock NVIDIA 580.178.04 VM and the Selkirk VFIO VM, 2026-12-08. The fresh stock MMIO trace is kept locally as `/tmp/gp104-stock-mmiotrace-fresh.log.gz`; its decoded PMU requests are `/tmp/gp104-stock-full/pmu-commands.csv`. These are investigation artifacts, not distributable firmware or runtime inputs.

## Stock transition

- The stock driver reads memory selector `0x1373f4 = 0x11` after firmware initialization at trace time 21.700336 s.
- It uploads PERF P-state groups `0x1c` and `0x1b`, VFE groups `0x19` and `0x1a`, five PMGR groups, and the voltage, thermal, fan, and clock groups.
- At 23.425711 s it posts a full 0x240-byte PMU unit `0x13` function `0x0a` request with control byte `3`, low memory target 405000 kHz at request offset `0x2c`, and selector `1` at offset `0x74`. It reads `0x1373f4 = 0x111` at 23.438908 s after subsequent voltage and GPC clock requests.
- At 23.456072 s it posts another full 0x240-byte unit `0x13` function `0x0a` request with memory target 4004000 kHz and selector `3`. Later it reads `0x1373f4 = 0x1111` at P0; NVML reports 4006 MHz memory. Under P2 compute load the selector becomes `0x12` and NVML reports 3802 MHz.
- The stock path also sends PERFMON unit `0x11` function `0` and function `2` requests, VFE GET/evaluate/copy-out (`0x13` functions `0`, `0x0d`, `0x0e`), and PMGR unit `0x18` function `2` before the high-rate PERF request.

## Selkirk probes

- The serialized GP104 P-state and virtual P-state groups match the stock captured groups byte for byte (33808 and 69424 bytes). The five PMGR groups were temporarily uploaded using captured stock bytes and accepted by PMU; the generalized PMGR serializer still differs from that capture.
- A truncated 0x78-byte PERF request returned `INVALID_ARGUMENT` (`0x1f`). The full 0x240-byte request with control byte `3` returned success. The full-size VFE evaluation request likewise succeeded after the earlier short request returned `INVALID_ARGUMENT`.
- Full-size VFE GET/evaluate/copy-out and the low-voltage, low-GPC-clock, low-PERF, then high-voltage/high-GPC-clock/high-PERF sequence all returned success, but `0x1373f4` remained `0x11`. Read-only QMP sampling every 10 ms during startup saw no intermediate selector state.
- Adding PMGR function `2` followed by thermal function `2` made the subsequent high PERF request return `INVALID_STATE` (`0x40`) and PMU cleanup also reported `0x40`. This probe was removed. No direct memory PLL or selector writes were made.
- Replaying the four captured PERFMON unit `0x11` initialization/update requests returned success for those requests, but the later graphics bootstrap returned local transport `INVALID_STATE` (`0x40`), consistent with a PMU halt or lost transport state. The selector still read `0x11`. This probe was removed too; captured PERFMON requests cannot safely be retained without reproducing their dependencies and event handling.
- A diagnostic SmolLM2 run completed at 96.714 tokens/s for eight tokens in two four-token batches, with selector `0x11`. Its final token ID was `2` instead of baseline `7042`, so this is **not** a validated performance result or evidence of memory-clock scaling.

## Current status

Pure-rust commit `c77ff3fa` supports the stock GP104 control-byte-3 short-reply transport and has a passing transport test. Selkirk is pinned to that commit and builds. The memory clock is still at the initial selector state. The first missing transition is between the stock low PERF request and its `0x111` readback. Investigate the stock PERFMON initialization/update sequence and PMGR load prerequisites, including PMGR group parity and asynchronous PMU completion, before enabling another memory-clock policy in Selkirk. Verify both `0x1373f4` and the active PLL registers under idle and SmolLM2 load; compare token IDs and throughput only after the clock transition is observed.
