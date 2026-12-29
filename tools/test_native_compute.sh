#!/bin/sh
set -eu
TASK_ROOT=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
cd "$TASK_ROOT"
TASK_OUT="$TASK_ROOT/target/native-compute"
ANALYSIS_ROOT=${NV_RS_ANALYSIS_ROOT:-/home/geodd/nvidia-driver/analysis-580.178.04}
OPEN_GPU_DOC_COMPUTE=${OPEN_GPU_DOC_COMPUTE:-$ANALYSIS_ROOT/reference/open-gpu-doc/classes/compute}
if [ ! -f "$OPEN_GPU_DOC_COMPUTE/clc3c0qmd.h" ]; then
    echo "SKIP: $OPEN_GPU_DOC_COMPUTE/clc3c0qmd.h not found (set OPEN_GPU_DOC_COMPUTE to run)" >&2
    exit 2
fi
mkdir -p "$TASK_OUT"
. ./tools/host_rlib_env.sh
BINDGEN=${BINDGEN:-bindgen}
export NV_RS_QMD_BINDINGS="$TASK_OUT/qmd-fields.rs"
"$BINDGEN" tests/native-compute/qmd-fields.h --output "$NV_RS_QMD_BINDINGS" \
    --allowlist-file '.*qmd-fields[.]h' --no-layout-tests --no-doc-comments \
    --no-prepend-enum-name --no-rustfmt-bindings \
    -- -I"$OPEN_GPU_DOC_COMPUTE"
"$RUSTC" --edition=2024 --test tests/native-compute/fixture.rs --extern nv_rs_core="$HOST_RLIB_DIR/libnv_rs_core.rlib" --extern nv_rs_abi="$HOST_RLIB_DIR/libnv_rs_abi.rlib" -L dependency="$HOST_RLIB_DIR" -o "$TASK_OUT/fixture"
"$TASK_OUT/fixture"
