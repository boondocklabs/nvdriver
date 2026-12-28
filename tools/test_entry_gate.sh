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
    # A started Rust test harness prints its banner on stdout. Never retry
    # after any such output, or after anything except the sole startup fatal.
    address='0x[[:xdigit:]]{1,16}'
    mapping_error="FATAL: ThreadSanitizer: unexpected memory mapping $address-$address"
    for attempt in 1 2 3; do
        status=0
        "$out/gate-tsan" >"$out/out" 2>"$out/err" || status=$?
        cat "$out/out"
        cat "$out/err" >&2
        if [ "$status" -eq 0 ]; then
            break
        fi
        # The probe can start even when the next process collides with TSan's
        # address space. Compare the first matching line to the entire stderr
        # so a race report, main's marker or even a second fatal rules out retry.
        if [ "$status" -ne 66 ] || [ "$attempt" -eq 3 ] ||
            [ -s "$out/out" ] || [ ! -s "$out/err" ] ||
            ! LC_ALL=C grep -aExm 1 "$mapping_error" "$out/err" | cmp -s - "$out/err"; then
            exit "$status"
        fi
        echo "test_entry_gate: retrying TSan startup after attempt $attempt of 3" >&2
    done
else
    echo "test_entry_gate: Rust ThreadSanitizer unavailable, skipped"
fi
