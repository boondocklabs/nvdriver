# SPDX-License-Identifier: MIT

# Use the Rust bridge when Kbuild supports its export records but cannot
# provide the Rust kernel crate. Rust's core comes from the pinned rustup target.
ifeq ($(CONFIG_ARM64),y)
nv_rs_modeset_target := aarch64-unknown-none-softfloat
nv_rs_modeset_flags := $(if $(CONFIG_ARM64_BTI_KERNEL),-Zbranch-protection=bti$(comma)pac-ret,$(if $(CONFIG_ARM64_PTR_AUTH_KERNEL),-Zbranch-protection=pac-ret))
ifneq ($(nv_rs_modeset_flags),)
# The installed core is unprotected. Inlined code uses this object's flags
# and the undefined-symbol check below excludes calls into the Rust runtime.
nv_rs_modeset_flags += -Cunsafe-allow-abi-mismatch=branch-protection
endif
else
nv_rs_modeset_target := x86_64-unknown-none
nv_rs_modeset_flags := -Cno-redzone=yes -Ccode-model=kernel
nv_rs_modeset_flags += $(if $(CONFIG_X86_KERNEL_IBT),-Zcf-protection=branch)
nv_rs_modeset_flags += $(if $(filter y,$(CONFIG_RETHUNK) $(CONFIG_MITIGATION_RETHUNK)),-Zfunction-return=thunk-extern)
endif

ifeq ($(nv_rs_modeset_modern_exports),)
nv_rs_modeset_flags += --cfg nv_rs_modeset_classic_exports
endif

nv_rs_check_imports = \
	undefined=$$($(NM) -u -P $@); \
	unexpected=$$(printf '%s\n' "$$undefined" | awk \
		'NF && $$1 !~ /^(__this_module|_printk|param_ops_bool|__x86_return_thunk|nv_rs_modeset_(get_rm_ops|alloc_stack|free_stack|enumerate_gpus|open_gpu|close_gpu|op|set_callbacks))$$/ {print $$1}'); \
	if [ -n "$$unexpected" ]; then \
		printf 'Unexpected imports in %s:\n%s\n' '$@' "$$unexpected" >&2; \
		exit 1; \
	fi

nv_rs_objtool = $(if $(nv_rs_modeset_elf_crcs),$(if $(strip $(cmd_objtool)),; $(cmd_objtool)),$(cmd_objtool))
quiet_cmd_nv_rs_freestanding = RUSTC [M] $@
      cmd_nv_rs_freestanding = RUSTC_BOOTSTRAP=1 $(RUSTC) --edition=2024 \
            --cfg nv_rs_modeset_freestanding $(if $(CONFIG_PRINTK),,--cfg nv_rs_modeset_no_printk) \
            --target $(nv_rs_modeset_target) \
            --crate-type lib -Copt-level=2 -Cpanic=abort -Crelocation-model=static \
            -Cjump-tables=no -Cforce-frame-pointers=yes $(nv_rs_modeset_flags) \
            --emit=dep-info=$(depfile),obj=$@ $<; $(nv_rs_check_imports) $(nv_rs_objtool)

ifeq ($(CONFIG_MODVERSIONS),y)
NV_RS_BRIDGE_HEADER := nv_modeset_abi.h
NV_RS_BRIDGE_OBJECT := modeset_bridge_native
NV_RS_BRIDGE_COMPILE = $(cmd_nv_rs_freestanding)
NV_RS_BRIDGE_ELF_CRC := $(if $(nv_rs_modeset_modern_exports),,$(nv_rs_modeset_elf_crcs))
include $(src)/../bridge_crc.mk
else
define rule_nv_rs_freestanding
	$(call cmd_and_fixdep,nv_rs_freestanding)
	$(call cmd,gen_objtooldep)
endef

$(obj)/modeset_bridge_native.o: $(src)/modeset_bridge_native.rs $(src)/freestanding.mk FORCE
	+$(call if_changed_rule,nv_rs_freestanding)
endif
