#!/bin/sh
set -eu
TASK_ROOT=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
cd "$TASK_ROOT"
TASK_OUT="$TASK_ROOT/target/pci-bridge"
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
# Cover both primary-device probes and the old and new resize helper signatures.
REBAR_CFG='cfg(test, nv_rs_rebar_host, nv_rs_pci_edu, nv_rs_pci_has_video_is_primary, nv_rs_pci_resize_exclude, CONFIG_VGA_ARB)'
for resize_abi in legacy exclude; do
    set --
    if [ "$resize_abi" = exclude ]; then
        set -- --cfg nv_rs_pci_resize_exclude
    fi
    for video in vga video; do
        if [ "$video" = video ]; then
            set -- "$@" --cfg nv_rs_pci_has_video_is_primary
        fi
        "$RUSTC" --edition=2024 --test -D warnings --check-cfg="$REBAR_CFG" \
            --cfg nv_rs_rebar_host --cfg CONFIG_VGA_ARB "$@" \
            tests/pci-mock/rebar_fixture.rs -o "$TASK_OUT/rebar-fixture-$resize_abi-$video"
        "$TASK_OUT/rebar-fixture-$resize_abi-$video"
    done
done
"$RUSTC" --edition=2024 --test -D warnings --check-cfg='cfg(test, nv_rs_platform_host, nv_rs_unified, CONFIG_HWMON)' \
    --cfg nv_rs_platform_host tests/platform-mock/fixture.rs -o "$TASK_OUT/platform-fixture"
"$TASK_OUT/platform-fixture"
"$RUSTC" --edition=2024 --crate-name nv_rs_abi --crate-type=rlib src/common/abi/src/lib.rs -o "$TASK_OUT/libnv_rs_abi.rlib"
"$RUSTC" --edition=2024 --crate-name nv_rs_core --crate-type=rlib src/nvidia/src/lib.rs --extern nv_rs_abi="$TASK_OUT/libnv_rs_abi.rlib" -o "$TASK_OUT/libnv_rs_core.rlib"
PCI_HOST_CFG='cfg(test, nv_rs_unified, nv_rs_pci_host, nv_rs_rebar_host, nv_rs_pci_edu, nv_rs_pci_has_video_is_primary, nv_rs_pci_resize_exclude, CONFIG_DEBUG_SPINLOCK, CONFIG_PM, CONFIG_VGA_ARB, CONFIG_PCI_DOMAINS, CONFIG_PCI_DOMAINS_GENERIC)'
"$RUSTC" --edition=2024 --test -D warnings --check-cfg="$PCI_HOST_CFG" \
    --cfg nv_rs_pci_host --cfg nv_rs_rebar_host --crate-name nv_pci_bridge tests/pci-mock/ffi.rs --extern nv_rs_core="$TASK_OUT/libnv_rs_core.rlib" --extern nv_rs_abi="$TASK_OUT/libnv_rs_abi.rlib" -L dependency="$TASK_OUT" -o "$TASK_OUT/rust-fixture"
"$TASK_OUT/rust-fixture"
