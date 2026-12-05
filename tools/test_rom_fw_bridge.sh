#!/bin/sh
set -eu
TASK_ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$TASK_ROOT"
TASK_OUT="$TASK_ROOT/target/rom-fw-bridge"
mkdir -p "$TASK_OUT"
if [ -z "${RUSTC:-}" ]; then
    if RUSTC=$(command -v rustc 2>/dev/null); then
        :
    elif [ -n "${CARGO_HOME:-}" ] && [ -x "$CARGO_HOME/bin/rustc" ]; then
        RUSTC="$CARGO_HOME/bin/rustc"
    else
        RUSTC="$HOME/.cargo/bin/rustc"
    fi
fi
cc -fPIC -std=c11 -Wall -Wextra -Werror -pthread -Itests/rom-fw-mock -Itests/dma-mock -c tests/rom-fw-mock/fixture.c -o "$TASK_OUT/c-adapter.o"
"$RUSTC" --edition=2024 --cfg nv_rs_dma_host --cfg nv_rs_mock_read_override --cfg nv_rs_mock_write_override --cfg nv_rs_mock_cpu_override --crate-type=lib --emit=obj -C opt-level=2 \
    kernel-open/nvidia/dma_native.rs -o "$TASK_OUT/native-dma.o"
"$RUSTC" --edition=2024 --cfg nv_rs_rom_host --cfg nv_rs_mock_rom_sources --crate-type=lib --emit=obj -C opt-level=2 \
    kernel-open/nvidia/rom_native.rs -o "$TASK_OUT/native-rom.o"
"$RUSTC" -D warnings --edition=2024 --crate-name nv_rs_abi --crate-type=rlib src/common/abi/src/lib.rs -o "$TASK_OUT/libnv_rs_abi.rlib"
"$RUSTC" -D warnings --edition=2024 --crate-name nv_rs_core --crate-type=rlib src/nvidia/src/lib.rs --extern nv_rs_abi="$TASK_OUT/libnv_rs_abi.rlib" -o "$TASK_OUT/libnv_rs_core.rlib"
"$RUSTC" -D warnings --edition=2024 --test --crate-name nv_rom_fw -C opt-level=2 tests/rom-fw-mock/fixture.rs --extern nv_rs_abi="$TASK_OUT/libnv_rs_abi.rlib" --extern nv_rs_core="$TASK_OUT/libnv_rs_core.rlib" -L dependency="$TASK_OUT" -C link-arg="$TASK_OUT/native-dma.o" -C link-arg="$TASK_OUT/native-rom.o" -C link-arg="$TASK_OUT/c-adapter.o" -C link-arg=-lpthread -o "$TASK_OUT/rust-fixture"
"$TASK_OUT/rust-fixture"
