# SPDX-License-Identifier: MIT

# Use the Rust bridge when the kernel supports this export record but cannot
# provide the Rust kernel crate. Rust's core comes from the pinned rustup target.
nv_rs_modeset_flags := -Cno-redzone=yes -Ccode-model=kernel
nv_rs_modeset_flags += $(if $(CONFIG_X86_KERNEL_IBT),-Zcf-protection=branch)
nv_rs_modeset_flags += $(if $(filter y,$(CONFIG_RETHUNK) $(CONFIG_MITIGATION_RETHUNK)),-Zfunction-return=thunk-extern)

quiet_cmd_nv_rs_freestanding = RUSTC [M] $@
      cmd_nv_rs_freestanding = RUSTC_BOOTSTRAP=1 $(RUSTC) --edition=2024 \
            --cfg nv_rs_modeset_freestanding --target x86_64-unknown-none \
            --crate-type lib -Copt-level=2 -Cpanic=abort -Crelocation-model=static \
            -Cjump-tables=no -Cforce-frame-pointers=yes $(nv_rs_modeset_flags) \
            --emit=dep-info=$(depfile),obj=$@ $< $(cmd_objtool)

ifeq ($(CONFIG_MODVERSIONS),y)
NV_RS_BRIDGE_HEADER := nv_modeset_abi.h
NV_RS_BRIDGE_OBJECT := modeset_bridge_native
NV_RS_BRIDGE_COMPILE = $(cmd_nv_rs_freestanding)
include $(src)/../bridge_crc.mk
else
define rule_nv_rs_freestanding
	$(call cmd_and_fixdep,nv_rs_freestanding)
	$(call cmd,gen_objtooldep)
endef

$(obj)/modeset_bridge_native.o: $(src)/modeset_bridge_native.rs $(src)/freestanding.mk FORCE
	+$(call if_changed_rule,nv_rs_freestanding)
endif
