#!/bin/sh
# SPDX-License-Identifier: MIT
# Build the kernel and its Rust libraries together. Distro headers ship
# compiler-specific Rust metadata, and modules_prepare alone lacks Module.symvers.
set -eu
src=${1:?Linux 7.3.4 source directory}
out=${2:?kernel build directory}
mkdir -p "$out"
make -s -C "$src" O="$out" rustavailable
make -s -C "$src" O="$out" x86_64_defconfig
"$src/scripts/config" --file "$out/.config" \
    -e RUST -e USER_NS -e DEBUG_KERNEL -e MAXSMP -e DRM_I915 \
    -e INFINIBAND -e INFINIBAND_USER_ACCESS -e SLAB_BUCKETS -e HARDENED_USERCOPY -e AMD_MEM_ENCRYPT \
    -e MEMORY_HOTPLUG -e MEMORY_HOTREMOVE -e DRM_BOCHS -e DRM_QXL -e DRM_AST \
    -e DRM_VKMS -e DRM_SIMPLEDRM -e DRM_CIRRUS_QEMU -e DMA_RESTRICTED_POOL -e KEXEC \
    -e TRANSPARENT_HUGEPAGE -e KSM -e IOMMUFD -e VFIO_PCI -e VFIO \
    -e KVM -e KVM_AMD -e PCI -e PCI_MSI -e PCI_IOV \
    -e DRM -e DRM_KMS_HELPER -e DRM_TTM -e DRM_TTM_HELPER -e DRM_DISPLAY_HELPER \
    -e DRM_FBDEV_EMULATION -e DMA_SHARED_BUFFER -e HWMON -e COMMON_CLK -e RESET_CONTROLLER \
    -e X86_KERNEL_IBT -e IOMMU_SUPPORT -e MMU_NOTIFIER -e DEVICE_PRIVATE -e ZONE_DEVICE \
    -e HMM_MIRROR -e PCI_P2PDMA -e KALLSYMS -e MODULES -e MODULE_UNLOAD \
    -e EXPERT -d MODVERSIONS -d DEBUG_INFO -d WERROR -d GCC_PLUGINS \
    -d RANDSTRUCT_FULL -d RANDSTRUCT_PERFORMANCE -d TRIM_UNUSED_KSYMS -d DRM_XE -d DRM_AMDGPU \
    -d DRM_NOUVEAU -d DRM_RADEON -d SOUND -d WIRELESS -d WLAN \
    -d MEDIA_SUPPORT -d USB_SUPPORT -d SCSI -d ATA -d NETDEVICES
make -s -C "$src" O="$out" olddefconfig
for option in RUST DRM AMD_MEM_ENCRYPT SLAB_BUCKETS USER_NS CPUMASK_OFFSTACK X86_KERNEL_IBT; do
    grep -qx "CONFIG_$option=y" "$out/.config" || { echo "missing CONFIG_$option" >&2; exit 1; }
done
make -s -C "$src" O="$out" -j"$(nproc)" all
test -s "$out/Module.symvers"
