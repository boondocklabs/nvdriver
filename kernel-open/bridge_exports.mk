# SPDX-License-Identifier: MIT

nv_rs_bridge_modern_exports := $(shell grep -ls '__EXPORT_SYMBOL_REF' $(srctree)/include/linux/export.h)
# Kbuild with classic PREL32 exports and either genksyms CRC format.
ifeq ($(CONFIG_HAVE_ARCH_PREL32_RELOCATIONS),y)
ifneq ($(CONFIG_TRIM_UNUSED_KSYMS),y)
nv_rs_bridge_classic_exports := $(shell grep -lsE '^(gen_symversions|cmd_modversions_c) *=' $(srctree)/scripts/Makefile.build)
nv_rs_bridge_elf_crcs := $(shell grep -ls '^cmd_modversions_c *=' $(srctree)/scripts/Makefile.build)
endif
endif
# The freestanding compiler flags cover little-endian x86-64 and arm64.
ifneq ($(filter y,$(CONFIG_X86_64) $(CONFIG_ARM64)),)
ifeq ($(filter y,$(CONFIG_CFI) $(CONFIG_CFI_CLANG) $(CONFIG_LTO) $(CONFIG_SHADOW_CALL_STACK) $(CONFIG_RANDSTRUCT) $(CONFIG_GCC_PLUGIN_RANDSTRUCT) $(CONFIG_CPU_BIG_ENDIAN)),)
nv_rs_bridge_freestanding := $(strip $(nv_rs_bridge_modern_exports) $(nv_rs_bridge_classic_exports))
endif
endif

# The modeset operation table matches the C ABI's KCFI type IDs.
# Older CFI modes and shadow-call-stack need different code generation.
ifneq ($(filter y,$(CONFIG_X86_64) $(CONFIG_ARM64)),)
ifeq ($(filter y,$(CONFIG_LTO) $(CONFIG_SHADOW_CALL_STACK) $(CONFIG_RANDSTRUCT) $(CONFIG_GCC_PLUGIN_RANDSTRUCT) $(CONFIG_CPU_BIG_ENDIAN)),)
ifneq ($(filter -fsanitize=kcfi,$(CC_FLAGS_CFI)),)
nv_rs_bridge_kcfi := $(strip $(nv_rs_bridge_modern_exports) $(nv_rs_bridge_classic_exports))
endif
endif
endif

# FineIBT-BHI reads argument arity from the KCFI function prefix.
nv_rs_bridge_kcfi_arity := $(if $(filter -fsanitize-kcfi-arity,$(CC_FLAGS_CFI)),-Zsanitizer-kcfi-arity)

# Static ARM64 shadow call stacks use x18 and explicit push/pop code.
ifeq ($(CONFIG_ARM64)$(CONFIG_SHADOW_CALL_STACK),yy)
ifeq ($(filter y,$(CONFIG_DYNAMIC_SCS) $(CONFIG_CFI) $(CONFIG_CFI_CLANG) $(CONFIG_LTO) $(CONFIG_RANDSTRUCT) $(CONFIG_GCC_PLUGIN_RANDSTRUCT) $(CONFIG_CPU_BIG_ENDIAN)),)
nv_rs_bridge_scs := $(strip $(nv_rs_bridge_modern_exports) $(nv_rs_bridge_classic_exports))
endif
endif
