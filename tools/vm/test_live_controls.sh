#!/bin/sh
# SPDX-License-Identifier: MIT
# Run only in the isolated VFIO guest with the module at stock settings.
# No nonzero clock targets or opt-in flags are applied.
set -eu
sys=/sys
if ! test -d "$sys/module/nvidia_rs/parameters"; then
    # The VFIO CUDA compatibility mount shadows /sys/module.
    sys=$(mktemp -d /tmp/nv-controls.XXXXXX)
    mount -t sysfs sysfs "$sys"
    trap 'cd /; umount "$sys"; rmdir "$sys"' EXIT
fi
cd "$sys/module/nvidia_rs/parameters"
for p in gpc_clk_max_mhz gpc_clk_offset_mhz mem_clk_offset_mhz laptop_tgp_target_mw \
         enable_pcie_relaxed_ordering NVreg_EnablePCIERelaxedOrderingMode hwmon_12vhpwr_pins; do
    echo "$p=$(cat "$p")"
    test "$(cat "$p")" = 0
done
test "$(cat allow_laptop_tgp_override)" = N
test "$(cat dmabuf_p2p_dynamic)" = N
for p in gpc_clk_offset_map mem_clk_offset_map gpc_clk_max_map; do
    test -z "$(cat "$p")"
done
reject() {
    if echo "$2" >"$1"; then
        echo "Unexpected acceptance of $1=$2"
        exit 1
    fi
}
reject gpc_clk_max_mhz 209
reject gpc_clk_max_mhz 5001
reject mem_clk_offset_map 'invalid'
reject gpc_clk_offset_map '01:00.0=2147483648'
reject gpc_clk_max_map '01:00.0=0,02:00.0=100'
reject laptop_tgp_target_mw 1
reject laptop_tgp_target_mw 1000001
test "$(cat gpc_clk_max_mhz)" = 0
test "$(cat laptop_tgp_target_mw)" = 0
for p in gpc_clk_offset_map mem_clk_offset_map gpc_clk_max_map; do
    test -z "$(cat "$p")"
    echo '0000:01:00.0=0' >"$p"
    test "$(cat "$p")" = '0000:01:00.0=0'
    echo >"$p"
    test -z "$(cat "$p")"
done
echo 0 >gpc_clk_max_mhz
echo 0 >laptop_tgp_target_mw
for d in /sys/class/hwmon/hwmon*; do
    if test -f "$d/temp2_label" && test "$(cat "$d/temp2_label")" = hotspot; then
        test "$(cat "$d/temp3_label")" = mem
        echo "$d $(cat "$d/name") hotspot mem"
        cat "$d/temp1_input" || true
    fi
done
echo PORT_CONTROLS_OK
