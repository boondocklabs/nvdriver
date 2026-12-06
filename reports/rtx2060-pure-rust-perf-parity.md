# RTX 2060 pure Rust performance parity, Debian 13 guest

Acer RTX 2060 (TU106, VFIO guest) ran Debian kernel
`7.3.4+deb13-amd64-rust100`. The stock comparator was NVIDIA 580.178.04.
Benchmarks ran in disposable KVM guests on the same GPU. The host
kept the GPU bound to `vfio-pci`; no host kernel or boot setting was changed.
The `pure-rust` branch remained local.

## Change

UVM on Turing now allocates its root, upper directories, and 4 KiB PTE leaves
in VRAM, with coherent system-memory fallback. PDE0 directories stay in
coherent system memory. CUDA 2 MiB VRAM allocations repeatedly update PDE0;
this avoids a BAR1 write/readback/FB flush on every allocation and free.
VRAM leaves retain the fast GPU page walk for host copies. Parent PDE aperture
bits and the root bind reflect each table's actual location. BAR1 WC writes
still receive a readback and `FB_FLUSH` before TLB invalidation. No PTE cache
policy or invalidation barrier bits were changed.

Implementation: `src/nvidia/kernel/uvm_node.rs`,
`src/nvidia/kernel/ga10x_mem.rs`, and
`src/nvidia/kernel/gsp_route.rs`. The stock reference for the video-first,
system-fallback allocation and GPU update ordering is NVIDIA 580.178.04
`kernel-open/nvidia-uvm/uvm_mmu.c`.

## Validation

`RUSTUP_TOOLCHAIN=1.100.0 KERNEL_OUTPUT=/home/fuzz/linux-build-7.3-rust100 tools/validate_all.sh --offline` passed: 1,654 tests, zero failures,
including module codegen, guest, and guest IOMMU gates. Final module SHA-256:
`0ff5137f8311f23149774e9824abbf3cad19259c3f41df2f032dcff6ae4c57e4`.

Four alternating stock/Rust full CUDA suites completed with three workload
verifications and clean unload in each guest. Each number is the median of
warm rounds in one guest except cold startup and fresh allocation, which have
one sample per guest.

| Metric | Stock guests 1 / 4 | Rust guests 2 / 3 |
| --- | ---: | ---: |
| Cold init + context, ms | 1311.2 / 1314.4 | 1117.9 / 1134.6 |
| Fresh allocation, µs | 65.7 / 80.2 | 38.5 / 46.7 |
| Cached allocation cycle, µs | 67.6 / 68.0 | 67.1 / 67.4 |
| Batched launch, µs/op | 1.235 / 1.260 | 1.287 / 1.268 |
| Pageable H2D, 8 MiB, µs | 736.6 / 735.3 | 732.9 / 731.3 |
| Pageable D2H, 8 MiB, µs | 924.4 / 929.8 | 934.3 / 916.2 |

Three same CPU/GPU VA and host-PFN stock→Rust→stock crossovers passed all
nine host-map verifications and clean unload. For direct CE 8 MiB copies,
the median Rust minus stock midpoint was +0.49 µs H2D and +0.97 µs D2H.
Individual crossover differences ranged from -0.57 to +2.47 µs H2D and
-1.08 to +1.60 µs D2H, including stock timing drift.

Eight alternating prequeued-dispatch guests (256 operations each) all passed
`NV_DISPATCH_QUEUE_VERIFIED` and clean unload. Warm median GPU time ranged
333.8–342.0 µs for both drivers (1.30–1.34 µs per operation). CPU submission
times overlapped: stock 260.6–280.1 µs, Rust 264.8–276.7 µs.

Guest logs and runners are retained under
`/home/fuzz/nvdriver-scrub-pipeline.DmF6Ic` on Acer:
`runs/uvmf*.log`,
`cold-timing/uvm-hybrid-final-fixed-va-crossover*.serial`, and
`uvm-hybrid-final-prequeued-*.log`.
