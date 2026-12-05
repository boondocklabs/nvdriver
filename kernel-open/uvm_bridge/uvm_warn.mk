# SPDX-License-Identifier: MIT

ifeq ($(nv_rs_uvm_warn),y)
NV_RS_BRIDGE_FLAGS += --cfg nv_rs_uvm_warn
NV_RS_BRIDGE_FLAGS += $(if $(filter y,$(CONFIG_DEBUG_BUGVERBOSE)),--cfg CONFIG_DEBUG_BUGVERBOSE)
targets += uvm_warn_asm.rs
export NV_RS_UVM_WARN_ASM := $(abspath $(obj)/uvm_warn_asm.rs)
quiet_cmd_uvm_warn_asm = RSCPP $@
      cmd_uvm_warn_asm = $(CPP) $(c_flags) -xc -C -P $< -o $@.tmp && \
            sed -e '1,/^\/\/ Cut here.$$/d' $@.tmp >$@ && rm -f $@.tmp
$(obj)/uvm_warn_asm.rs: $(src)/uvm_warn_asm.rs.S FORCE
	$(call if_changed_dep,uvm_warn_asm)
$(obj)/uvm_bridge_leaf.o: $(obj)/uvm_warn_asm.rs
endif
