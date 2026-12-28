#!/bin/sh
set -eu
TASK_ROOT=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
cd "$TASK_ROOT"
TASK_OUT="$TASK_ROOT/target/system-memory-bridge"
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
if [ -z "${BINDGEN:-}" ]; then
    BINDGEN=$(command -v bindgen || echo "$HOME/.local/bin/bindgen")
fi
export NV_RS_SYSMEM_HEADER_BINDINGS="$TASK_OUT/system_memory_bindings.rs"
"$BINDGEN" kernel-open/nvidia/system_memory_bridge.h \
    --allowlist-function '^nv_rs_sysmem_.*' --allowlist-type '^nv_rs_(pci|sysmem_.*)$' \
    --rust-target 1.85 --rust-edition 2024 --no-doc-comments \
    --output "$NV_RS_SYSMEM_HEADER_BINDINGS" -- -include stddef.h -Itests/dma-mock
"$RUSTC" --edition=2024 --cfg nv_rs_dma_host --crate-type=lib --emit=obj -C opt-level=2 \
    kernel-open/nvidia/dma_native.rs -o "$TASK_OUT/native-dma.o"
"$RUSTC" --edition=2024 --crate-name nv_rs_abi --crate-type=rlib src/common/abi/src/lib.rs -o "$TASK_OUT/libnv_rs_abi.rlib"
"$RUSTC" --edition=2024 --crate-name nv_rs_core --crate-type=rlib src/nvidia/src/lib.rs --extern nv_rs_abi="$TASK_OUT/libnv_rs_abi.rlib" -o "$TASK_OUT/libnv_rs_core.rlib"
"$RUSTC" --edition=2024 --test --crate-name nv_system_memory_bridge tests/dma-mock/system_memory_ffi.rs --extern nv_rs_abi="$TASK_OUT/libnv_rs_abi.rlib" --extern nv_rs_core="$TASK_OUT/libnv_rs_core.rlib" -L dependency="$TASK_OUT" -C link-arg="$TASK_OUT/native-dma.o" -o "$TASK_OUT/rust-fixture"
"$TASK_OUT/rust-fixture"
"$RUSTC" --edition=2024 --test --crate-name nv_sysmem_exports -C opt-level=2 tests/dma-mock/system_memory_exports.rs --extern nv_rs_abi="$TASK_OUT/libnv_rs_abi.rlib" --extern nv_rs_core="$TASK_OUT/libnv_rs_core.rlib" -L dependency="$TASK_OUT" -C link-arg="$TASK_OUT/native-dma.o" -o "$TASK_OUT/exports-fixture"
"$TASK_OUT/exports-fixture"
"$RUSTC" --edition=2024 --test --crate-name nv_sysmem_real_lease -C opt-level=2 tests/dma-mock/system_memory_real_lease.rs --extern nv_rs_abi="$TASK_OUT/libnv_rs_abi.rlib" --extern nv_rs_core="$TASK_OUT/libnv_rs_core.rlib" -L dependency="$TASK_OUT" -C link-arg="$TASK_OUT/native-dma.o" -o "$TASK_OUT/real-lease-fixture"
"$TASK_OUT/real-lease-fixture"
