#!/bin/sh
# SPDX-License-Identifier: MIT
# Compile the same Rust gate used by RM and UVM without a running kernel.
set -eu
cd "$(dirname "$0")/.."
mkdir -p target
out=$(mktemp -d target/entry-gate.XXXXXXXX)
trap 'rm -rf -- "$out"' EXIT
rustc=${RUSTC:-rustc}
source=src/nvidia/kernel/entry_gate.rs
"$rustc" --test --edition=2024 "$source" -o "$out/gate"
"$out/gate"
# Probe both compiler and runtime support before instrumenting the fixture.
printf 'fn main() {}\n' > "$out/probe.rs"
if "$rustc" -Zsanitizer=thread "$out/probe.rs" -o "$out/probe" 2>/dev/null &&
    "$out/probe" 2>/dev/null; then
    "$rustc" --test --edition=2024 -Zsanitizer=thread "$source" -o "$out/gate-tsan"
    "$out/gate-tsan"
else
    echo "test_entry_gate: Rust ThreadSanitizer unavailable, skipped"
fi
