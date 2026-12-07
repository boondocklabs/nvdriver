#!/bin/sh
set -eu
ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
OUT="$ROOT/target/firmware-store-rust"
mkdir -p "$OUT"
rustc --edition=2024 --test "$ROOT/kernel-open/nvidia/firmware_store_native.rs" -o "$OUT/test"
"$OUT/test"
