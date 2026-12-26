#!/bin/bash
# SPDX-License-Identifier: MIT
# Run on an x86-64 Linux build host after building the Rust modules.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
src=$here/../../../kernel-open
kernel=${KERNEL_OUTPUT:?Set KERNEL_OUTPUT to the target kernel build directory}
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
mkdir -p "$out"/root/{dev,sys,proc,trace,bin}
cp "$here/probe.rs" "$src/common/trace.rs" "$out"
printf '%s\n' 'obj-m += probe.o' "RUSTFLAGS_probe.o += --check-cfg='cfg(nv_rs_unified)'" > "$out/Kbuild"
make -C "$kernel" M="$out" KBUILD_EXTRA_SYMBOLS="$(realpath "$src/Module.symvers")" modules
cp "$out/probe.ko" "$src/nvidia_rs.ko" "$src/nvidia_rs_modeset.ko" "$out/root"
rustc --edition 2024 -C target-feature=+crt-static "$here/client.rs" -o "$out/root/client"
rustc --edition 2024 -C target-feature=+crt-static "$here/permissions.rs" -o "$out/root/permissions"
cp "$here/init" "$out/root"
cd "$out/root"
chmod +x init
cp "$(command -v busybox)" bin/busybox
for cmd in sh mount insmod rmmod poweroff ls cat grep; do ln -s busybox "bin/$cmd"; done
while read -r lib; do cp -L --parents "$lib" .; done < <(ldd bin/busybox | awk '{for (i=1;i<=NF;i++) if ($i ~ /^\//) print $i}')
find . -print0 | cpio --null -o -H newc --quiet > ../root.cpio
timeout 150 qemu-system-x86_64 -accel tcg -cpu max -m 2048 -smp 2 -no-reboot -nodefaults \
    -display none -serial stdio -kernel "$kernel/arch/x86/boot/bzImage" -initrd ../root.cpio \
    -append 'console=ttyS0 panic=1 oops=panic quiet' | tee ../console
grep -q '^TRACE_GUEST_PASS' ../console
! grep -E 'BUG:|WARNING: CPU:|Oops:|Kernel panic' ../console
