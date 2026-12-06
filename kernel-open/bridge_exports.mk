# SPDX-License-Identifier: MIT

nv_rs_bridge_export_header := $(srctree)/include/linux/export.h
nv_rs_bridge_modern_exports := $(shell grep -ls '__EXPORT_SYMBOL_REF' $(nv_rs_bridge_export_header))
# Classic records contain a value and name. Kernels with symbol
# namespaces add a third field to the record.
nv_rs_bridge_namespaces := $(shell grep -lsE 'namespace_offset;|const char[[:space:]]*[*][[:space:]]*namespace;' $(nv_rs_bridge_export_header))
ifneq ($(CONFIG_HAVE_ARCH_PREL32_RELOCATIONS),y)
nv_rs_bridge_absolute_exports := $(shell grep -ls 'unsigned long value;' $(nv_rs_bridge_export_header))
endif
ifneq ($(filter y,$(CONFIG_HAVE_ARCH_PREL32_RELOCATIONS))$(nv_rs_bridge_absolute_exports),)
# Classic exports use 32-bit CRCs independently of the symbol record layout.
# Some kernels use absolute symbol pointers with no __KSYMTAB_ENTRY macro.
nv_rs_bridge_32bit_crc := $(shell grep -lsE '\.long.*__crc_' $(nv_rs_bridge_export_header))
nv_rs_bridge_asm_entries := $(shell grep -ls __KSYMTAB_ENTRY $(nv_rs_bridge_export_header))
# Before 32-bit CRC records, Kbuild stored the CRC in an unsigned long.
nv_rs_bridge_word_crc := $(shell grep -lsE 'static const unsigned long[[:space:]]+__kcrctab_' $(nv_rs_bridge_export_header))
ifneq ($(nv_rs_bridge_namespaces)$(nv_rs_bridge_32bit_crc)$(nv_rs_bridge_asm_entries)$(nv_rs_bridge_word_crc),)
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

# The freestanding targets cover x86-64 and both ARM64 byte orders.
ifneq ($(filter y,$(CONFIG_X86_64) $(CONFIG_ARM64)),)
ifeq ($(filter-out $(filter y,$(CONFIG_LTO_CLANG_THIN) $(CONFIG_LTO_CLANG_FULL) $(CONFIG_LTO_CLANG_THIN_DIST)),$(CONFIG_LTO)),)
ifeq ($(filter-out $(nv_rs_bridge_randstruct),$(CONFIG_RANDSTRUCT)),)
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

# The old Clang cross-DSO checker has a different ABI from KCFI.
ifeq ($(CONFIG_ARM64)$(CONFIG_CFI_CLANG)$(filter y,$(CONFIG_CPU_BIG_ENDIAN)),yy)
ifeq ($(filter y,$(CONFIG_ARM64_4K_PAGES) $(CONFIG_ARM64_16K_PAGES) $(CONFIG_ARM64_64K_PAGES)),y)
# Dynamic shadow stacks need the module loader's PAC-to-SCS patcher.
ifneq ($(if $(filter y,$(CONFIG_DYNAMIC_SCS)),$(filter yy,$(CONFIG_UNWIND_PATCH_PAC_INTO_SCS)$(CONFIG_ARM64_PTR_AUTH_KERNEL)),y),)
nv_rs_bridge_cfi_flags := -fsanitize=cfi -fsanitize-cfi-cross-dso \
    -fno-sanitize-cfi-canonical-jump-tables -fno-sanitize-trap=cfi -fno-sanitize-blacklist
nv_rs_bridge_cfi_flags += $(if $(filter y,$(CONFIG_CFI_PERMISSIVE)),-fsanitize-recover=cfi)
ifeq ($(sort $(CC_FLAGS_CFI)),$(sort $(nv_rs_bridge_cfi_flags)))
nv_rs_bridge_legacy_cfi := $(nv_rs_bridge_exports)
endif
endif
endif
endif
