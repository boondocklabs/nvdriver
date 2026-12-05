#!/bin/sh
set -eu
TASK_ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$TASK_ROOT"
TASK_OUT="$TASK_ROOT/target/dma-bridge"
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
cc -fPIC -std=c11 -Wall -Wextra -Werror -pthread -Itests/dma-mock -c tests/dma-mock/ffi.c -o "$TASK_OUT/c-adapter.o"
"$RUSTC" --edition=2024 --cfg nv_rs_dma_host --test kernel-open/nvidia/dma_native.rs \
    -C link-arg="$TASK_OUT/c-adapter.o" -o "$TASK_OUT/native-adapter-test"
"$TASK_OUT/native-adapter-test"

"$RUSTC" --edition=2024 --cfg nv_rs_dma_host --crate-type=lib --emit=obj -C opt-level=2 \
    kernel-open/nvidia/dma_native.rs -o "$TASK_OUT/native-dma.o"
"$RUSTC" --edition=2024 --crate-name nv_rs_abi --crate-type=rlib src/common/abi/src/lib.rs -o "$TASK_OUT/libnv_rs_abi.rlib"
"$RUSTC" --edition=2024 --crate-name nv_rs_core --crate-type=rlib src/nvidia/src/lib.rs --extern nv_rs_abi="$TASK_OUT/libnv_rs_abi.rlib" -o "$TASK_OUT/libnv_rs_core.rlib"
python3 tools/generate_page_table_oracle.py tests/dma-mock/page_table_oracle_native.rs "$TASK_OUT/page-table-fields.rs" \
    abi/mmu/volta_dev_mmu.h abi/mmu/gp100_dev_ram.h abi/mmu/gv100_dev_ram.h
NV_RS_PAGE_TABLE_ORACLE_FIELDS="$TASK_OUT/page-table-fields.rs" \
    "$RUSTC" --edition=2024 --crate-type=lib --emit=obj -O -C panic=abort -C relocation-model=pic \
    tests/dma-mock/page_table_oracle_native.rs -o "$TASK_OUT/table-oracle.o"
"$RUSTC" --edition=2024 --test --crate-name nv_dma_bridge tests/dma-mock/ffi.rs --extern nv_rs_abi="$TASK_OUT/libnv_rs_abi.rlib" --extern nv_rs_core="$TASK_OUT/libnv_rs_core.rlib" -L dependency="$TASK_OUT" -C link-arg="$TASK_OUT/native-dma.o" -C link-arg="$TASK_OUT/c-adapter.o" -C link-arg="$TASK_OUT/table-oracle.o" -C link-arg=-lpthread -o "$TASK_OUT/rust-fixture"
"$TASK_OUT/rust-fixture"
