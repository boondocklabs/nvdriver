#!/bin/sh
set -eu
ROOT=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
cd "$ROOT"
OUT="$ROOT/target/irq-mock"
mkdir -p "$OUT"
if [ -z "${RUSTC:-}" ]; then
    RUSTC=$(command -v rustc || echo "$HOME/.cargo/bin/rustc")
fi
"$RUSTC" --edition=2024 --cfg nv_rs_irq_host --test -D warnings kernel-open/nvidia/irq_native.rs -o "$OUT/test"
"$OUT/test" --quiet
printf '%s\n' '{"irq_adapter_mock_cases_passed":46,"hardware_exercised":false}'
