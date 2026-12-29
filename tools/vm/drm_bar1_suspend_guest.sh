#!/bin/sh
# SPDX-License-Identifier: MIT
# For a disposable run_vfio_guest.py guest with the Rust driver. Run with
# --cmd 'cp /repo/tools/vm/drm_bar1_suspend_guest.sh /tmp/pm && sh /tmp/pm'
# By default require a new scanout allocation after resume. Set
# BAR1_RELOAD=1 for a second cycle after unloading DRM and NVKMS.
# BAR1_HDMI=1 also verifies scanout with target/physical-display/font.psf
# and target/character-screen (build as described in tools/character_screen.rs).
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
if [ "${BAR1_HDMI:-0}" = 1 ]; then
    cp /repo/target/character-screen /repo/target/physical-display/font.psf /tmp/
    # The glyph renderer loads CUDA dynamically, after 9p has detached.
    for lib in libcuda.so.1 libm.so.6 libdl.so.2 libpthread.so.0 librt.so.1; do
        cp -L "/usr/lib/x86_64-linux-gnu/$lib" /tmp/
    done
fi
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
export BAR1_NEW_SCANOUT="${BAR1_NEW_SCANOUT:-1}"
for cycle in 1 2; do
    echo "BAR1 loading DRM and NVKMS cycle=$cycle"
    timeout -k 3 15 insmod /tmp/nvidia_rs_modeset.ko virtual_display=0
    timeout -k 3 20 insmod /tmp/nvidia_rs_drm.ko modeset=1 fbdev=0
    rc=0
    timeout -k 3 45 /tmp/drm-bar1-suspend --vfio-guest-pm-test /dev/dri/card0 || rc=$?
    echo "BAR1 probe exit=$rc"
    if [ "$rc" = 0 ] && [ "${BAR1_HDMI:-0}" = 1 ]; then
        timeout -k 3 20 ./character-screen font.psf "nvdriver BAR1 resume cycle $cycle" 4 /dev/dri/card0 --verify || rc=$?
        echo "BAR1 HDMI exit=$rc"
    fi
    if [ "$rc" = 124 ] || [ "$rc" = 137 ]; then exit "$rc"; fi
    timeout -k 3 15 rmmod nvidia_rs_drm
    timeout -k 3 15 rmmod nvidia_rs_modeset
    if [ "$rc" != 0 ]; then exit "$rc"; fi
    if dmesg | grep -Eq 'NVRM: Xid|WARNING: |BUG: |Oops: |display session restore failed'; then
        echo "BAR1 guest driver error"
        exit 1
    fi
    if [ "${BAR1_RELOAD:-0}" != 1 ]; then break; fi
done
exit 0
END
umount -l /repo
umount -l /usr
exec /bin/sh /tmp/test-ram
