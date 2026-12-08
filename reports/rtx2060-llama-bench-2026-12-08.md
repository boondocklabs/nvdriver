# RTX 2060 llama.cpp comparison, 2026-12-08

Acer's RTX 2060 (TU106) ran `llama-bench` build `56354d9` in four disposable
KVM guests, alternating stock NVIDIA 580.178.04 and `pure-rust` commit
`1337349b`: stock1, rust1, rust2, stock2. All four runs exited successfully
and unloaded their modules cleanly. The host kept the GPU bound to `vfio-pci`.

The workload used Qwen2.5 7B Instruct Q3_K_M, 99 requested GPU layers,
4 CPU threads, a 512-token prompt, 128 generated tokens, and two repetitions
per case (`llama-bench -p 512 -n 128 -r 2 -t 4 -ngl 99 -o jsonl`). Rates are
the benchmark's `avg_ts` in tokens per second. Higher is better.

| Guest | Prompt, 512 tokens | Generation, 128 tokens |
| --- | ---: | ---: |
| Stock 1 | 1283.54 | 52.484 |
| Rust 1 | 1296.36 | 52.589 |
| Rust 2 | 1295.29 | 52.469 |
| Stock 2 | 1293.60 | 52.600 |
| Stock mean | 1288.57 | 52.542 |
| Rust mean | 1295.83 | 52.529 |
| Rust vs stock | +0.56% | -0.02% |

These differences are small relative to the variation in the two prompt
measurements from the stock guests. A post-workload telemetry snapshot reported
1365 MHz SM for stock and 1845 MHz for Rust; it did not sample clocks during
the measured sections. The guest's total elapsed time includes model loading
and is not a token-throughput metric.

The guest kernel was `7.3.4+deb13-amd64-rust100`. The Rust module SHA-256 was
`97aa71942301ca0f62b816e031a104d39348096ea03c5dc728675b2d2096408b`.
The model SHA-256 was
`a96b16179dc6cc9afdf0cf7a96a80c199cbd00b9be207c3465be21cb721cca5e`.
The `llama-bench` executable SHA-256 was
`e7b56b767429d79d4387a0c10d13547068dcd419871cdc77063374e2bb4c7bfd`.
The host's taint value remained 4096, with no oops taint or D-state NVIDIA
task, and no QEMU process remained after the comparison.

Raw guest logs and JSON reports are on Acer at
`/var/tmp/nvdriver-2060-test/target/llama-bench/runs-2026-12-08/`.
