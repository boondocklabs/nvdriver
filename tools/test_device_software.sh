#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
OUT=target/device-software
mkdir -p "$OUT"
cc -fPIC -D_GNU_SOURCE -std=c11 -Wall -Wextra -Werror -pthread -Itests/software-manager -Itests/dma-mock -c tests/device-software/fixture.c -o "$OUT/fixture.o"
if [ -z "${RUSTC:-}" ]; then
    if RUSTC=$(command -v rustc 2>/dev/null); then
        :
    elif [ -n "${CARGO_HOME:-}" ] && [ -x "$CARGO_HOME/bin/rustc" ]; then
        RUSTC="$CARGO_HOME/bin/rustc"
    else
        RUSTC="$HOME/.cargo/bin/rustc"
    fi
fi
"$RUSTC" --edition=2024 --cfg nv_rs_dma_host --crate-type=lib --emit=obj -C opt-level=2 \
    kernel-open/nvidia/dma_native.rs -o "$OUT/native-dma.o"
"$RUSTC" --edition=2024 --crate-name nv_rs_abi --crate-type=rlib src/common/abi/src/lib.rs -o "$OUT/libnv_rs_abi.rlib"
"$RUSTC" --edition=2024 --crate-name nv_rs_core --crate-type=rlib src/nvidia/src/lib.rs --extern nv_rs_abi="$OUT/libnv_rs_abi.rlib" -o "$OUT/libnv_rs_core.rlib"
"$RUSTC" --edition=2024 --cfg nv_rs_build_product_resolved --cfg nv_rs_registry_host --cfg nv_rs_thread_fixture_with_device --test tests/device-software/owned.rs --extern nv_rs_abi="$OUT/libnv_rs_abi.rlib" --extern nv_rs_core="$OUT/libnv_rs_core.rlib" -L dependency="$OUT" -C link-arg="$OUT/native-dma.o" -C link-arg="$OUT/fixture.o" -C link-arg=-lpthread -o "$OUT/test"
"$OUT/test" --test-threads=1
