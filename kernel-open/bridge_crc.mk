# SPDX-License-Identifier: MIT
# Linux modpost reads #SYMVER records alongside the Rust object's command.
# The stock C declarations supply type information to gendwarfksyms.
# The module links the Rust object.

targets += nv_bridge_abi_types.c nv_bridge_abi_types.o
clean-files += $(NV_RS_BRIDGE_OBJECT).o.symvers.tmp
CFLAGS_nv_bridge_abi_types.o += -I$(src)

quiet_cmd_nv_rs_abi_source = BRIDGEABI $@
      cmd_nv_rs_abi_source = python3 $(src)/../generate_bridge_abi_types.py $< $@

$(obj)/nv_bridge_abi_types.c: $(src)/$(NV_RS_BRIDGE_HEADER) $(src)/../generate_bridge_abi_types.py FORCE
	$(call if_changed,nv_rs_abi_source)

nv_rs_crc_tool := $(objtree)/scripts/gendwarfksyms/gendwarfksyms

nv_rs_write_bridge_crc = \
	exports=$$($(NM) $@ | sed -n 's/.* __export_symbol_//p'); \
	test -n "$$exports"; \
	versions=$$(printf '%s\n' "$$exports" | $(nv_rs_crc_tool) \
		$(if $(KBUILD_SYMTYPES),--symtypes $(@:.o=.symtypes)) \
		$(if $(KBUILD_GENDWARFKSYMS_STABLE),--stable) $(obj)/nv_bridge_abi_types.o); \
	test "$$(printf '%s\n' "$$exports" | wc -l)" = \
		"$$(printf '%s\n' "$$versions" | grep -c '^\#SYMVER ')"; \
	printf '%s\n' "$$versions" > $@.symvers.tmp

quiet_cmd_nv_rs_versioned = $(quiet_cmd_rustc_o_rs)
      cmd_nv_rs_versioned = $(cmd_rustc_o_rs); $(nv_rs_write_bridge_crc)

define rule_nv_rs_versioned
	$(call cmd_and_fixdep,nv_rs_versioned)
	$(call cmd,gen_objtooldep)
	$(Q)cat $@.symvers.tmp >> $(dot-target).cmd && rm -f $@.symvers.tmp
endef

$(obj)/$(NV_RS_BRIDGE_OBJECT).o: $(src)/$(NV_RS_BRIDGE_OBJECT).rs $(obj)/nv_bridge_abi_types.o \
			       $(src)/../bridge_crc.mk $(nv_rs_crc_tool) FORCE
	+$(call if_changed_rule,nv_rs_versioned)
