# SPDX-License-Identifier: MIT

# Use the Rust bridge when Kbuild supports its export records but cannot
# provide the Rust kernel crate. Rust's core comes from the pinned rustup target.
RUSTC ?= rustc

ifeq ($(CONFIG_ARM64),y)
nv_rs_bridge_target := aarch64-unknown-none-softfloat
nv_rs_bridge_flags := $(if $(CONFIG_ARM64_BTI_KERNEL),-Zbranch-protection=bti$(comma)pac-ret,$(if $(CONFIG_ARM64_PTR_AUTH_KERNEL),-Zbranch-protection=pac-ret))
ifneq ($(nv_rs_bridge_flags),)
# The installed core is unprotected. Inlined code uses this object's flags
# and the undefined-symbol check below excludes calls into the Rust runtime.
NV_RS_BRIDGE_ABI_MISMATCHES += branch-protection
endif
ifneq ($(nv_rs_bridge_scs),)
NV_RS_BRIDGE_FLAGS += -Zfixed-x18
NV_RS_BRIDGE_ABI_MISMATCHES += fixed-x18
ifeq ($(CONFIG_DYNAMIC_SCS),y)
# The ARM64 module loader finds PAC instructions through asynchronous
# unwind records and patches them when the CPU needs shadow call stacks.
NV_RS_BRIDGE_FLAGS += -Cforce-unwind-tables=yes -Zuse-sync-unwind=no
else
NV_RS_BRIDGE_SANITIZERS += shadow-call-stack
endif
endif
else
nv_rs_bridge_target := x86_64-unknown-none
nv_rs_bridge_flags := -Cno-redzone=yes -Ccode-model=kernel
nv_rs_bridge_flags += $(if $(CONFIG_X86_KERNEL_IBT),-Zcf-protection=branch)
nv_rs_bridge_flags += $(if $(filter y,$(CONFIG_RETHUNK) $(CONFIG_MITIGATION_RETHUNK)),-Zfunction-return=thunk-extern)
endif

ifneq ($(filter y,$(CONFIG_LTO_CLANG_THIN) $(CONFIG_LTO_CLANG_FULL) $(CONFIG_LTO_CLANG_THIN_DIST)),)
# Rust optimizes the bridge crate in the corresponding LTO mode before
# handing native code to Kbuild for the module link.
nv_rs_bridge_flags += -Clto=$(if $(filter y,$(CONFIG_LTO_CLANG_FULL)),fat,thin)
endif

ifeq ($(nv_rs_bridge_modern_exports),)
nv_rs_bridge_flags += --cfg nv_rs_bridge_classic_exports
endif

ifneq ($(strip $(NV_RS_BRIDGE_SANITIZERS)),)
NV_RS_BRIDGE_FLAGS += -Zsanitizer=$(subst $(space),$(comma),$(strip $(NV_RS_BRIDGE_SANITIZERS)))
NV_RS_BRIDGE_ABI_MISMATCHES += sanitizer
endif

ifneq ($(strip $(NV_RS_BRIDGE_ABI_MISMATCHES)),)
nv_rs_bridge_flags += -Cunsafe-allow-abi-mismatch=$(subst $(space),$(comma),$(strip $(NV_RS_BRIDGE_ABI_MISMATCHES)))
endif

nv_rs_check_imports = \
	undefined=$$($(NM) -u -P $@); \
	unexpected=$$(printf '%s\n' "$$undefined" | awk \
		'NF && $$1 !~ /^($(NV_RS_BRIDGE_IMPORTS))$$/ {print $$1}'); \
	if [ -n "$$unexpected" ]; then \
		printf 'Unexpected imports in %s:\n%s\n' '$@' "$$unexpected" >&2; \
		exit 1; \
	fi

# Classic fixdep parses the Rust dependency list as a sequence of file names.
nv_rs_rust_depfile = $(if $(nv_rs_bridge_modern_exports),,sed -i '/^\# env-dep:/d' $(depfile);)

nv_rs_objtool = $(if $(nv_rs_bridge_elf_crcs),$(if $(strip $(cmd_objtool)),; $(cmd_objtool)),$(cmd_objtool))
quiet_cmd_nv_rs_freestanding = RUSTC [M] $@
      cmd_nv_rs_freestanding = RUSTC_BOOTSTRAP=1 $(RUSTC) --edition=2024 \
            $(NV_RS_BRIDGE_FLAGS) \
            --target $(nv_rs_bridge_target) \
            --crate-type lib -Copt-level=2 -Cpanic=abort -Crelocation-model=static \
            -Cjump-tables=no -Cforce-frame-pointers=yes $(nv_rs_bridge_flags) \
            --emit=dep-info=$(depfile),obj=$@ $<; $(nv_rs_rust_depfile) $(nv_rs_check_imports) $(nv_rs_objtool)

ifeq ($(CONFIG_MODVERSIONS),y)
NV_RS_BRIDGE_COMPILE = $(cmd_nv_rs_freestanding)
NV_RS_BRIDGE_ELF_CRC := $(if $(nv_rs_bridge_modern_exports),,$(nv_rs_bridge_elf_crcs))
include $(src)/../bridge_crc.mk
else
define rule_nv_rs_freestanding
	$(call cmd_and_fixdep,nv_rs_freestanding)
	$(call cmd,gen_objtooldep)
endef

$(obj)/$(NV_RS_BRIDGE_OBJECT).o: $(src)/$(NV_RS_BRIDGE_OBJECT).rs $(src)/../bridge_freestanding.mk FORCE
	+$(call if_changed_rule,nv_rs_freestanding)
endif
