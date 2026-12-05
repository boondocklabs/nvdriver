# SPDX-License-Identifier: MIT
# Linux modpost reads #SYMVER records alongside the Rust object's command.
# The stock C declarations supply type information to the kernel CRC tool.
# Older genksyms produces a linker script containing the CRCs instead.
# The module links the Rust object.

targets += nv_bridge_abi_types.c nv_bridge_abi_types.o
clean-files += $(NV_RS_BRIDGE_OBJECT).o.symvers.tmp $(NV_RS_BRIDGE_OBJECT).o.symvers.o
CFLAGS_nv_bridge_abi_types.o += -I$(src)

quiet_cmd_nv_rs_abi_source = BRIDGEABI $@
      cmd_nv_rs_abi_source = python3 $(src)/../generate_bridge_abi_types.py $< $@

$(obj)/nv_bridge_abi_types.c: $(src)/$(NV_RS_BRIDGE_HEADER) $(src)/../generate_bridge_abi_types.py FORCE
	$(call if_changed,nv_rs_abi_source)

NV_RS_BRIDGE_COMPILE ?= $(cmd_rustc_o_rs)

ifeq ($(CONFIG_GENDWARFKSYMS),y)
nv_rs_crc_tool := $(objtree)/scripts/gendwarfksyms/gendwarfksyms
nv_rs_bridge_abi := $(obj)/nv_bridge_abi_types.o
nv_rs_bridge_versions = printf '%s\n' "$$exports" | $(nv_rs_crc_tool) \
	$(if $(KBUILD_SYMTYPES),--symtypes $(@:.o=.symtypes)) \
	$(if $(KBUILD_GENDWARFKSYMS_STABLE),--stable) $(nv_rs_bridge_abi)
else
nv_rs_crc_tool := $(objtree)/scripts/genksyms/genksyms
nv_rs_bridge_abi := $(obj)/nv_bridge_abi_types.c
CFLAGS_$(NV_RS_BRIDGE_OBJECT).o += -I$(src)
nv_rs_bridge_versions = { cat $(nv_rs_bridge_abi); \
	printf '%s\n' '\#include <linux/export.h>'; \
	for sym in $$exports; do printf 'EXPORT_SYMBOL(%s);\n' "$$sym"; done; \
	} | $(CPP) -D__GENKSYMS__ $(filter-out -Wp$(comma)-MMD$(comma)%,$(c_flags)) -xc - | $(nv_rs_crc_tool) \
	$(if $(KBUILD_SYMTYPES),-T $(@:.o=.symtypes)) $(if $(KBUILD_PRESERVE),-p) \
	$(if $(NV_RS_BRIDGE_ELF_CRC),$(patsubst y,-R,$(CONFIG_MODULE_REL_CRCS))) \
	$(addprefix -r ,$(wildcard $(@:.o=.symref)))
endif

ifneq ($(NV_RS_BRIDGE_ELF_CRC),)
nv_rs_crc_record := __crc_.* =
nv_rs_apply_bridge_crc = $(LD) $(KBUILD_LDFLAGS) -r -o $@.symvers.o $@ -T $@.symvers.tmp && \
    mv -f $@.symvers.o $@ && rm -f $@.symvers.tmp
else
nv_rs_crc_record := ^\#SYMVER
nv_rs_apply_bridge_crc = cat $@.symvers.tmp >> $(dot-target).cmd && rm -f $@.symvers.tmp
endif

nv_rs_write_bridge_crc = \
	exports=$$($(NM) $@ | sed -n 's/.* __export_symbol_//p; s/.* __ksymtab_//p'); \
	test -n "$$exports"; \
	versions=$$($(nv_rs_bridge_versions)); \
	test "$$(printf '%s\n' "$$exports" | wc -l)" = \
		"$$(printf '%s\n' "$$versions" | grep -c '$(nv_rs_crc_record)')"; \
	printf '%s\n' "$$versions" > $@.symvers.tmp

quiet_cmd_nv_rs_versioned = $(quiet_cmd_rustc_o_rs)
      cmd_nv_rs_versioned = $(NV_RS_BRIDGE_COMPILE); $(nv_rs_write_bridge_crc)

define rule_nv_rs_versioned
	$(call cmd_and_fixdep,nv_rs_versioned)
	$(call cmd,gen_objtooldep)
	$(Q)$(nv_rs_apply_bridge_crc)
endef

$(obj)/$(NV_RS_BRIDGE_OBJECT).o: $(src)/$(NV_RS_BRIDGE_OBJECT).rs $(nv_rs_bridge_abi) \
			       $(src)/../bridge_crc.mk $(nv_rs_crc_tool) FORCE
	+$(call if_changed_rule,nv_rs_versioned)
