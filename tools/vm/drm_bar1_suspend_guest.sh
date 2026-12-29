#!/bin/sh
# SPDX-License-Identifier: MIT
# For a disposable run_vfio_guest.py guest with the Rust driver. Run with
# --cmd 'cp /repo/tools/vm/drm_bar1_suspend_guest.sh /tmp/pm && sh /tmp/pm'
# Set BAR1_NEW_SCANOUT=1 in the guest command to also require new scanout
# allocations. On TU106 a full GSP restart can lose the display parent
# object independently of the mappings under test.
# Stage the DRM dependency modules in target/physical-display alongside a
# dependencies file listing the module basenames in load order, one per line.
# A modular x86_64 Debian guest uses drm, drm_kms_helper, drm_client_lib,
# ttm and drm_ttm_helper. Build target/drm-bar1-suspend as in the Rust tool.
set -eu
test "$(cat /sys/class/dmi/id/sys_vendor)" = QEMU
grep -wq rdinit=/init /proc/cmdline
test -d /sys/bus/pci/drivers/nvidia_rs
grep -q ' /repo 9p ' /proc/mounts
grep -q ' /usr 9p ' /proc/mounts
cd /

# Both 9p transports may hang after the device PM cycle. Stage firmware
# for GPU restart too. The runner keeps a second BusyBox runtime under /usr.
cp /repo/target/drm-bar1-suspend /tmp/
cp -L /usr/lib/x86_64-linux-gnu/libgcc_s.so.1 /tmp/
for fw in nvidia nvidia-rs; do
    if [ -d "/usr/lib/firmware/$fw" ]; then
        cp -a "/usr/lib/firmware/$fw" /run/
    fi
done
cp /repo/target/physical-display/*.ko /repo/target/physical-display/dependencies /tmp/
cp /repo/kernel-open/nvidia_rs_modeset.ko /repo/kernel-open/nvidia_rs_drm.ko /tmp/
cat >/tmp/test-ram <<'END'
set -eu
export LD_LIBRARY_PATH=/tmp
export PATH=/bin
cd /tmp
mkdir -p /usr/lib/firmware
for fw in nvidia nvidia-rs; do
    if [ -d "/run/$fw" ]; then
        mv "/run/$fw" /usr/lib/firmware/
    fi
done
echo "BAR1 running from initramfs"
while read -r dep; do
    timeout -k 3 8 insmod "$dep.ko"
done <dependencies
timeout -k 3 15 insmod /tmp/nvidia_rs_modeset.ko virtual_display=0
timeout -k 3 20 insmod /tmp/nvidia_rs_drm.ko modeset=1 fbdev=0
rc=0
timeout -k 3 45 /tmp/drm-bar1-suspend --vfio-guest-pm-test /dev/dri/card0 || rc=$?
echo "BAR1 probe exit=$rc"
if [ "$rc" = 124 ] || [ "$rc" = 137 ]; then exit "$rc"; fi
timeout -k 3 15 rmmod nvidia_rs_drm
timeout -k 3 15 rmmod nvidia_rs_modeset
exit "$rc"
END
umount -l /repo
umount -l /usr
exec /bin/sh /tmp/test-ram
