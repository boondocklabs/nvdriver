# SPDX-License-Identifier: MIT

nv_rs_bridge_modern_exports := $(shell grep -ls '__EXPORT_SYMBOL_REF' $(srctree)/include/linux/export.h)
# Kbuild with classic PREL32 exports and either genksyms CRC format.
ifeq ($(CONFIG_HAVE_ARCH_PREL32_RELOCATIONS),y)
ifneq ($(CONFIG_TRIM_UNUSED_KSYMS),y)
nv_rs_bridge_classic_exports := $(shell grep -lsE '^(gen_symversions|cmd_modversions_c) *=' $(srctree)/scripts/Makefile.build)
nv_rs_bridge_elf_crcs := $(shell grep -ls '^cmd_modversions_c *=' $(srctree)/scripts/Makefile.build)
endif
endif
# FineIBT-BHI reads argument arity from the KCFI function prefix.
nv_rs_bridge_kcfi_arity := $(if $(filter -fsanitize-kcfi-arity,$(CC_FLAGS_CFI)),-Zsanitizer-kcfi-arity)

# Bindgen must use the same Clang layout selection as the kernel.
nv_rs_bridge_randstruct_seed := $(patsubst -frandomize-layout-seed-file=%,%,$(filter -frandomize-layout-seed-file=%,$(RANDSTRUCT_CFLAGS)))
nv_rs_bridge_randstruct_cflags := $(if $(nv_rs_bridge_randstruct_seed),$(RANDSTRUCT_CFLAGS))

# The UVM bridge measures GCC plugin offsets using the active compiler.
nv_rs_bridge_randstruct := $(if $(nv_rs_bridge_randstruct_cflags)$(filter y,$(CONFIG_GCC_PLUGIN_RANDSTRUCT)),y)

# The freestanding targets cover little-endian x86-64 and ARM64.
ifneq ($(filter y,$(CONFIG_X86_64) $(CONFIG_ARM64)),)
ifeq ($(filter-out $(filter y,$(CONFIG_LTO_CLANG_THIN) $(CONFIG_LTO_CLANG_FULL) $(CONFIG_LTO_CLANG_THIN_DIST)),$(CONFIG_LTO)),)
ifeq ($(filter-out $(nv_rs_bridge_randstruct),$(CONFIG_RANDSTRUCT)),)
ifeq ($(filter y,$(CONFIG_CPU_BIG_ENDIAN)),)
nv_rs_bridge_exports := $(strip $(nv_rs_bridge_modern_exports) $(nv_rs_bridge_classic_exports))

ifeq ($(filter y,$(CONFIG_CFI) $(CONFIG_CFI_CLANG) $(CONFIG_SHADOW_CALL_STACK)),)
nv_rs_bridge_freestanding := $(nv_rs_bridge_exports)
endif

ifneq ($(filter -fsanitize=kcfi,$(CC_FLAGS_CFI)),)
nv_rs_bridge_kcfi := $(nv_rs_bridge_exports)
endif

# ARM64 reserves x18 in both shadow-stack modes. When CFI is enabled,
# require the same KCFI instrumentation used by the C compiler.
ifeq ($(CONFIG_ARM64)$(CONFIG_SHADOW_CALL_STACK),yy)
ifneq ($(if $(filter y,$(CONFIG_CFI) $(CONFIG_CFI_CLANG)),$(nv_rs_bridge_kcfi),y),)
nv_rs_bridge_scs := $(nv_rs_bridge_exports)
endif
endif
endif
endif
endif
endif
