# SPDX-License-Identifier: MIT

ifneq ($(filter y,$(nv_rs_uvm_warn) $(nv_rs_uvm_bug)),)
NV_RS_BRIDGE_FLAGS += $(if $(nv_rs_uvm_warn),--cfg nv_rs_uvm_warn)
NV_RS_BRIDGE_FLAGS += $(if $(filter y,$(CONFIG_DEBUG_BUGVERBOSE)),--cfg CONFIG_DEBUG_BUGVERBOSE)
quiet_cmd_uvm_warn_asm = RSCPP $@
      cmd_uvm_warn_asm = $(CPP) $(c_flags) $(nv_rs_uvm_trap_cppflags) -xc -C -P $< -o $@.tmp && \
            sed -e '1,/^\/\/ Cut here.$$/d' $@.tmp >$@ && rm -f $@.tmp

ifeq ($(nv_rs_uvm_warn),y)
targets += uvm_warn_asm.rs
export NV_RS_UVM_WARN_ASM := $(abspath $(obj)/uvm_warn_asm.rs)

$(obj)/uvm_warn_asm.rs: $(src)/uvm_warn_asm.rs.S FORCE
	$(call if_changed_dep,uvm_warn_asm)
$(obj)/uvm_bridge_leaf.o: $(obj)/uvm_warn_asm.rs
endif

ifeq ($(nv_rs_uvm_bug),y)
targets += uvm_bug_asm.rs
export NV_RS_UVM_BUG_ASM := $(abspath $(obj)/uvm_bug_asm.rs)

$(obj)/uvm_bug_asm.rs: private nv_rs_uvm_trap_cppflags := -DNV_RS_UVM_BUG_ASM
$(obj)/uvm_bug_asm.rs: $(src)/uvm_warn_asm.rs.S FORCE
	$(call if_changed_dep,uvm_warn_asm)
$(obj)/uvm_bridge_leaf.o: $(obj)/uvm_bug_asm.rs
endif
endif
