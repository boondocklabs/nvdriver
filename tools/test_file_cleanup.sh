#!/bin/sh
set -eu
TASK_ROOT=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
cd "$TASK_ROOT"
TASK_OUT="$TASK_ROOT/target/file-cleanup"
mkdir -p "$TASK_OUT"
if [ -z "${RUSTC:-}" ]; then
    RUSTC=$(command -v rustc || echo "$HOME/.cargo/bin/rustc")
fi
RUSTC_BOOTSTRAP=1 "$RUSTC" --edition=2024 --test -D warnings -C debuginfo=1 \
    -C overflow-checks=yes -Zsanitizer=address tests/file-cleanup/fixture.rs -o "$TASK_OUT/fixture"
ASAN_OPTIONS=detect_leaks=1 "$TASK_OUT/fixture"
