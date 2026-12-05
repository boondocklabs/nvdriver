#!/bin/sh
set -eu
TASK_ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$TASK_ROOT"
TASK_OUT="$TASK_ROOT/target/native-compute"
mkdir -p "$TASK_OUT"
RUSTC=${RUSTC:-$(command -v rustc || echo "$HOME/.cargo/bin/rustc")}
ANALYSIS_ROOT=${NV_RS_ANALYSIS_ROOT:-/home/geodd/nvidia-driver/analysis-580.178.04}
OPEN_GPU_DOC_COMPUTE=${OPEN_GPU_DOC_COMPUTE:-$ANALYSIS_ROOT/reference/open-gpu-doc/classes/compute}
if [ ! -d "$OPEN_GPU_DOC_COMPUTE" ]; then
    echo "SKIP: open-gpu-doc compute headers not found at $OPEN_GPU_DOC_COMPUTE (set OPEN_GPU_DOC_COMPUTE to run)" >&2
    exit 2
fi
BINDGEN=${BINDGEN:-bindgen}
export NV_RS_QMD_BINDINGS="$TASK_OUT/qmd-fields.rs"
"$BINDGEN" tests/native-compute/qmd-fields.h --output "$NV_RS_QMD_BINDINGS" \
    --allowlist-file '.*qmd-fields[.]h' --no-layout-tests --no-doc-comments \
    --no-prepend-enum-name --no-rustfmt-bindings \
    -- -I"$OPEN_GPU_DOC_COMPUTE"
"$RUSTC" --edition=2024 --crate-name nv_rs_abi --crate-type=rlib src/common/abi/src/lib.rs -o "$TASK_OUT/libnv_rs_abi.rlib"
"$RUSTC" --edition=2024 --crate-name nv_rs_core --crate-type=rlib src/nvidia/src/lib.rs --extern nv_rs_abi="$TASK_OUT/libnv_rs_abi.rlib" -o "$TASK_OUT/libnv_rs_core.rlib"
"$RUSTC" --edition=2024 --test tests/native-compute/fixture.rs --extern nv_rs_core="$TASK_OUT/libnv_rs_core.rlib" --extern nv_rs_abi="$TASK_OUT/libnv_rs_abi.rlib" -L dependency="$TASK_OUT" -o "$TASK_OUT/fixture"
"$TASK_OUT/fixture"
