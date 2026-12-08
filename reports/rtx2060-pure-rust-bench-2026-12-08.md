# RTX 2060 VFIO guest benchmark, 2026-12-08

Acer's RTX 2060 (TU106, `10de:1f08`) ran the same three verified benchmark
programs in four disposable KVM guests: stock NVIDIA 580.178.04, `pure-rust`
commit `3cc45dae`, Rust again, then stock again. All four workloads completed,
reported three `NV_BENCH_VERIFIED` markers, and unloaded their driver cleanly.
The host kept the GPU bound to `vfio-pci` throughout. The guest kernel was
`7.3.4+deb13-amd64-rust100`; the Rust module SHA-256 was
`97aa71942301ca0f62b816e031a104d39348096ea03c5dc728675b2d2096408b`.

Values below average the two guest results for each driver. For repeated
measurements within a guest, its value is the median after warmup round 0.
Cold startup and fresh allocation have one sample per guest. Lower is better.

| Metric | Stock | Pure Rust | Rust vs stock |
| --- | ---: | ---: | ---: |
| Cold initialization and context, ms | 1319.37 | 1127.42 | -14.5% |
| Fresh allocation, µs | 65.14 | 47.75 | -26.7% |
| Cached allocation cycle, µs | 67.85 | 67.60 | -0.4% |
| Batched launch, µs/op | 1.25 | 1.26 | +0.8% |
| Pageable H2D, 8 MiB, µs | 740.32 | 732.41 | -1.1% |
| Pageable D2H, 8 MiB, µs | 936.97 | 932.83 | -0.4% |
| Compute kernel, µs | 603.87 | 437.43 | -27.6% |

The post-workload SM clock was 1365 MHz in both stock guests and 1860 MHz in
both Rust guests. Compute timings therefore reflect different clock states;
they do not establish a driver-overhead advantage. The other results are a
small, two-guest comparison, not a sustained or controlled-clock study.

Raw guest logs and runner reports are on Acer under
`/var/tmp/nvdriver-2060-test/target/bench-current/runs-new/` (`stock1`,
`rust1`, `rust2`, `stock2`). The test copy includes a bounded workload script
at `target/bench-current/workload-bounded.sh`. The stock guest initially could
not load because `drm.ko` was compressed on the host; the guest runner was
updated to stage it before `nvidia.ko`.

The repository's full 36-step validation gate was not green after the upstream
merge; the user explicitly approved this isolated RTX 2060 VFIO test with the
gate waived after build fixes. No QEMU process, oops taint, or D-state NVIDIA
task remained after the benchmark. The host taint value was 4096, its existing
out-of-tree-module bit.
