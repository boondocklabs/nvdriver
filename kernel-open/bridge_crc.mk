# SPDX-License-Identifier: MIT
# Linux modpost reads #SYMVER records alongside the Rust object's command.
# The stock C declarations supply type information to the kernel CRC tool.
# Older genksyms produces a linker script containing the CRCs instead.
# The module links the Rust object.

clean-files += $(NV_RS_BRIDGE_OBJECT).o.symvers.tmp $(NV_RS_BRIDGE_OBJECT).o.symvers.o
NV_RS_BRIDGE_COMPILE ?= $(cmd_rustc_o_rs)

ifeq ($(CONFIG_GENDWARFKSYMS),y)
# Keep definition-form DWARF for name-bearing parameter types.
# GCC can emit that metadata from an extern inline definition without code.
targets += nv_bridge_abi_types.c nv_bridge_abi_types.o
CFLAGS_nv_bridge_abi_types.o += -I$(src)

quiet_cmd_nv_rs_abi_source = BRIDGEABI $@
      cmd_nv_rs_abi_source = python3 $(src)/../generate_bridge_abi_types.py $< $@

$(obj)/nv_bridge_abi_types.c: $(src)/$(NV_RS_BRIDGE_HEADER) $(src)/../generate_bridge_abi_types.py FORCE
	$(call if_changed,nv_rs_abi_source)

nv_rs_crc_tool := $(objtree)/scripts/gendwarfksyms/gendwarfksyms
nv_rs_bridge_abi := $(obj)/nv_bridge_abi_types.o
nv_rs_bridge_versions = printf '%s\n' "$$exports" | $(nv_rs_crc_tool) \
	$(if $(KBUILD_SYMTYPES),--symtypes $(@:.o=.symtypes)) \
	$(if $(KBUILD_GENDWARFKSYMS_STABLE),--stable) $(nv_rs_bridge_abi)
else
nv_rs_crc_tool := $(objtree)/scripts/genksyms/genksyms
# fixdep skips the first input of the appended stdin dependency record.
nv_rs_bridge_abi := $(src)/$(NV_RS_BRIDGE_HEADER) $(srctree)/include/linux/mm.h
CFLAGS_$(NV_RS_BRIDGE_OBJECT).o += -I$(src)
clean-files += .$(NV_RS_BRIDGE_OBJECT).o.d.abi
nv_rs_bridge_abi_deps = cat $(depfile).abi >> $(depfile) && rm -f $(depfile).abi || exit 1;
# genksyms only needs the declarations and the actual exports from Rust.
nv_rs_bridge_versions = { \
	printf '%s\n' '\#include <linux/mm.h>' '\#include <linux/pci.h>' \
	    '\#include "$(NV_RS_BRIDGE_HEADER)"' '\#include <linux/export.h>'; \
	for sym in $$exports; do printf 'EXPORT_SYMBOL(%s);\n' "$$sym"; done; \
	} | $(CPP) -D__GENKSYMS__ $(filter-out -Wp$(comma)-MD$(comma)% -Wp$(comma)-MMD$(comma)%,$(c_flags)) \
	    -MMD -MF $(depfile).abi -MT $@ -xc - | $(nv_rs_crc_tool) \
	$(if $(KBUILD_SYMTYPES),-T $(@:.o=.symtypes)) $(if $(KBUILD_PRESERVE),-p) \
	$(if $(NV_RS_BRIDGE_ELF_CRC),$(patsubst y,-R,$(CONFIG_MODULE_REL_CRCS))) \
	$(addprefix -r ,$(wildcard $(@:.o=.symref)))
endif

ifneq ($(NV_RS_BRIDGE_ELF_CRC),)
nv_rs_crc_record := __crc_.* =
nv_rs_link_bridge_crc = $(LD) $(KBUILD_LDFLAGS) -r -o $@.symvers.o $@ -T $@.symvers.tmp && \
    mv -f $@.symvers.o $@ && rm -f $@.symvers.tmp && $(nv_rs_elf_objtool) { $(nv_rs_check_imports); }
else
nv_rs_crc_record := ^\#SYMVER
nv_rs_append_bridge_crc = cat $@.symvers.tmp >> $(dot-target).cmd && rm -f $@.symvers.tmp
endif

nv_rs_write_bridge_crc = \
	exports=$$($(NM) $@ | sed -n 's/.* __export_symbol_//p; s/.* __ksymtab_//p'); \
	if [ -n "$$exports" ]; then \
		versions=$$($(nv_rs_bridge_versions)); \
		$(nv_rs_bridge_abi_deps) \
		test "$$(printf '%s\n' "$$exports" | wc -l)" = \
			"$$(printf '%s\n' "$$versions" | grep -c '$(nv_rs_crc_record)')"; \
		printf '%s\n' "$$versions" > $@.symvers.tmp; \
	else \
		test -n "$(nv_rs_bridge_trim_exports)"; \
		: > $@.symvers.tmp; \
	fi

# Kbuild compiles module-common.c after modpost. Its KCFI addressability
# records must also be visible before modpost so it versions their imports.
ifneq ($(and $(filter y,$(CONFIG_CFI)),$(wildcard $(srctree)/scripts/module-common.c)),)
nv_rs_bridge_common_refs := $(obj)/nv_bridge_common_refs.o
targets += nv_bridge_common_refs.o
clean-files += nv_bridge_common_refs.o.tmp $(NV_RS_BRIDGE_OBJECT).o.refs.tmp
quiet_cmd_nv_rs_common_refs = BRIDGEREF $@
      cmd_nv_rs_common_refs = $(CC) $(c_flags) -fno-lto -c $< -o $@.tmp && \
        printf '%s\n' 'SECTIONS { .discard.addressable : { *(.discard.addressable) }' \
          '.symtab : { *(.symtab) } .strtab : { *(.strtab) } .shstrtab : { *(.shstrtab) }' \
          '/DISCARD/ : { *(*) } }' | $(LD) $(KBUILD_LDFLAGS) -r -T /dev/stdin -o $@ $@.tmp && rm -f $@.tmp

$(obj)/nv_bridge_common_refs.o: $(srctree)/scripts/module-common.c FORCE
	$(call if_changed_dep,nv_rs_common_refs)

nv_rs_add_bridge_common_refs = $(LD) $(KBUILD_LDFLAGS) -r -o $@.refs.tmp $@ $(nv_rs_bridge_common_refs) && \
    mv -f $@.refs.tmp $@;
endif

quiet_cmd_nv_rs_versioned = $(quiet_cmd_rustc_o_rs)
      cmd_nv_rs_versioned = $(NV_RS_BRIDGE_COMPILE); $(nv_rs_add_bridge_common_refs) \
            $(nv_rs_write_bridge_crc) $(if $(nv_rs_link_bridge_crc),; $(nv_rs_link_bridge_crc))

define rule_nv_rs_versioned
	$(call cmd_and_fixdep,nv_rs_versioned)
	$(nv_rs_bridge_gen_ksymdeps)
	$(call cmd,gen_objtooldep)
	$(Q)$(nv_rs_append_bridge_crc)
endef

$(obj)/$(NV_RS_BRIDGE_OBJECT).o: $(src)/$(NV_RS_BRIDGE_OBJECT).rs $(nv_rs_bridge_abi) \
			       $(src)/../bridge_crc.mk $(nv_rs_crc_tool) $(nv_rs_bridge_common_refs) \
			       $(nv_rs_bridge_rust_deps) $(objtool_dep) FORCE
	+$(call if_changed_rule,nv_rs_versioned)
