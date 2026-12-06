# SPDX-License-Identifier: MIT

# Use the Rust bridge when Kbuild supports its export records but cannot
# provide the Rust kernel crate. Rust's core comes from the pinned rustup target.
RUSTC ?= rustc

# Older kernels export printk directly rather than the internal _printk.
ifeq ($(CONFIG_PRINTK),y)
ifneq ($(shell grep -ls '^int printk[^A-Za-z0-9_]' $(srctree)/include/linux/printk.h),)
NV_RS_BRIDGE_FLAGS += --cfg nv_rs_bridge_printk_plain
NV_RS_BRIDGE_IMPORTS := $(NV_RS_BRIDGE_IMPORTS)|printk
endif
endif

ifeq ($(CONFIG_ARM64),y)
ifeq ($(CONFIG_CPU_BIG_ENDIAN),y)
nv_rs_bridge_target := aarch64_be-unknown-none-softfloat
include $(src)/../bridge_big_endian.mk
else
nv_rs_bridge_target := aarch64-unknown-none-softfloat
endif
nv_rs_bridge_flags := $(if $(CONFIG_ARM64_BTI_KERNEL),-Zbranch-protection=bti$(comma)pac-ret,$(if $(CONFIG_ARM64_PTR_AUTH_KERNEL),-Zbranch-protection=pac-ret))
ifneq ($(nv_rs_bridge_flags),)
# The installed core is unprotected. Inlined code uses this object's flags
# and the undefined-symbol check below excludes calls into the Rust runtime.
NV_RS_BRIDGE_ABI_MISMATCHES += branch-protection
endif
ifneq ($(strip $(nv_rs_bridge_scs) $(if $(nv_rs_bridge_legacy_cfi),$(filter y,$(CONFIG_SHADOW_CALL_STACK)))),)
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
nv_rs_bridge_flags += $(if $(nv_rs_bridge_namespaces),--cfg nv_rs_bridge_classic_namespaces)
nv_rs_bridge_flags += $(if $(nv_rs_bridge_absolute_exports),--cfg nv_rs_bridge_absolute_exports)
ifeq ($(CONFIG_TRIM_UNUSED_KSYMS),y)
nv_rs_bridge_trim_exports := y
nv_rs_bridge_flags += --cfg nv_rs_bridge_trim_exports
targets += nv_bridge_selected_exports.rs
export NV_RS_BRIDGE_SELECTED_EXPORTS := $(abspath $(obj)/nv_bridge_selected_exports.rs)

# Follow the same autoksyms selection as Linux's classic EXPORT_SYMBOL.
quiet_cmd_nv_rs_select_exports = BRIDGETRIM $@
      cmd_nv_rs_select_exports = { printf '%s\n' 'macro_rules! nv_rs_bridge_export_selected {'; \
            sed -nE 's/^\#define __KSYM_(nvUvmInterface[[:alnum:]_]*|nvidia_get_rm_ops|nv_vma_start_write)[[:space:]]+1$$/    (\1, $$body:item) => { $$body };/p' $<; \
            printf '%s\n' '    ($$_name:ident, $$_body:item) => {};' '}'; } >$@

$(obj)/nv_bridge_selected_exports.rs: $(objtree)/include/generated/autoksyms.h FORCE
	$(call if_changed,nv_rs_select_exports)

$(obj)/$(NV_RS_BRIDGE_OBJECT).o: $(obj)/nv_bridge_selected_exports.rs
ifneq ($(value ksym_dep_filter),)
# Older fixdep reads export dependencies from stdin. The earliest
# version uses KSYM_ stamps under include/config rather than include/ksym.
nv_rs_bridge_fixdep_prefix := $(if $(findstring /KSYM_,$(value ksym_dep_filter)),KSYM_,_)
$(obj)/$(NV_RS_BRIDGE_OBJECT).o: private ksym_dep_filter = $(NM) $@ | sed -n 's/.* __ksym_marker_/$(nv_rs_bridge_fixdep_prefix)/p'
else
nv_rs_bridge_gen_ksymdeps = $(call cmd,gen_ksymdeps)
endif
endif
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

# Old fixdep does not handle rustc's comments or trailing blank lines.
# Kbuild already tracks each generated input named by these comments.
nv_rs_rust_depfile = sed -i '/^\# env-dep:/d; /^[[:space:]]*$$/d' $(depfile);

ifneq ($(nv_rs_bridge_elf_crcs),)
# Kbuild's C recipe uses a temporary object before adding CRCs.
$(obj)/$(NV_RS_BRIDGE_OBJECT).o: private objtool_o = $@
endif
# Older objtool looks for a separate .shstrtab when it emits ORC tables.
ifeq ($(nv_rs_bridge_namespaces)$(nv_rs_bridge_asm_entries),)
nv_rs_legacy_objtool = $(OBJCOPY) $@ &&
endif
# Old Kbuild appends its own shell separator to objtool.
nv_rs_classic_objtool = $(patsubst %;,%,$(strip $(cmd_objtool)))
# With ELF CRCs, run objtool after the relocatable link has resolved those
# CRCs and provided the section table and symbols expected by older objtool.
nv_rs_objtool = $(if $(nv_rs_bridge_elf_crcs),$(if $(and $(nv_rs_classic_objtool),$(if $(NV_RS_BRIDGE_ELF_CRC),,y)),; $(nv_rs_legacy_objtool) $(nv_rs_classic_objtool)),$(cmd_objtool))
nv_rs_elf_objtool = $(if $(nv_rs_classic_objtool),$(nv_rs_classic_objtool) &&)
ifneq ($(nv_rs_bridge_legacy_cfi),)
NV_RS_BRIDGE_FLAGS += $(if $(filter y,$(CONFIG_ARM64_16K_PAGES)),--cfg nv_rs_bridge_cfi_16k)
NV_RS_BRIDGE_FLAGS += $(if $(filter y,$(CONFIG_ARM64_64K_PAGES)),--cfg nv_rs_bridge_cfi_64k)
NV_RS_BRIDGE_FLAGS += $(if $(filter y,$(CONFIG_CFI_PERMISSIVE)),--cfg nv_rs_bridge_cfi_permissive)
NV_RS_BRIDGE_FLAGS += $(if $(filter y,$(CONFIG_ARM64_PTR_AUTH_KERNEL)),--cfg nv_rs_bridge_cfi_pac)
NV_RS_BRIDGE_FLAGS += $(if $(filter y,$(CONFIG_ARM64_BTI_KERNEL)),--cfg nv_rs_bridge_cfi_bti)
ifeq ($(CONFIG_DYNAMIC_SCS),y)
NV_RS_BRIDGE_FLAGS += --cfg nv_rs_bridge_cfi_dynamic_scs
else
NV_RS_BRIDGE_FLAGS += $(if $(filter y,$(CONFIG_SHADOW_CALL_STACK)),--cfg nv_rs_bridge_cfi_scs)
endif
NV_RS_BRIDGE_IMPORTS := $(NV_RS_BRIDGE_IMPORTS)|__ubsan_handle_cfi_check_fail$(if $(filter y,$(CONFIG_CFI_PERMISSIVE)),,_abort)
# The module has no compiler-instrumented outgoing calls. The UVM
# trampoline is the sole indirect branch, after the kernel type check.
define NV_RS_BRIDGE_POST_COMPILE
disassembly=$$($(OBJDUMP) -d --no-show-raw-insn $@) || exit 1; \
printf '%s\n' "$$disassembly" | awk -v expected='$(NV_RS_BRIDGE_CFI_TRAMPOLINE)' -v target='$@' \
    '/^[[:xdigit:]]+ <[^>]+>:$$/ { symbol=$$2; sub(/^</, "", symbol); sub(/>:$$/, "", symbol) } \
    $$1 ~ /^[[:xdigit:]]+:$$/ && $$2 ~ /^(br|blr|braa|braaz|brab|brabz|blraa|blraaz|blrab|blrabz)$$/ { \
        if (expected != "" && symbol == expected && $$2 == "blr" && $$3 == "x19") { ++calls; next } \
        printf "Indirect branch in cross-DSO CFI bridge %s: %s\n", target, $$0; failed=1 \
    } \
    END { if (expected != "" && calls != 1) { print "Missing or repeated CFI trampoline call in " target; failed=1 } exit failed }' >&2 || exit 1;
endef
endif

quiet_cmd_nv_rs_freestanding = RUSTC [M] $@
      cmd_nv_rs_freestanding = RUSTC_BOOTSTRAP=1 $(RUSTC) --edition=2024 \
            $(NV_RS_BRIDGE_FLAGS) \
            --target $(nv_rs_bridge_target) $(nv_rs_bridge_rust_externs) \
            --crate-type lib -Copt-level=2 -Cpanic=abort -Crelocation-model=static \
            -Cjump-tables=no -Cforce-frame-pointers=yes $(nv_rs_bridge_flags) \
            --emit=dep-info=$(depfile),obj=$@ $<; $(nv_rs_rust_depfile) \
            $(NV_RS_BRIDGE_POST_COMPILE) $(if $(NV_RS_BRIDGE_ELF_CRC),:,$(nv_rs_check_imports)) $(nv_rs_objtool)

ifeq ($(CONFIG_MODVERSIONS),y)
NV_RS_BRIDGE_COMPILE = $(cmd_nv_rs_freestanding)
NV_RS_BRIDGE_ELF_CRC := $(if $(nv_rs_bridge_modern_exports),,$(nv_rs_bridge_elf_crcs))
ifneq ($(NV_RS_BRIDGE_ELF_CRC),)
nv_rs_bridge_flags += --cfg nv_rs_bridge_elf_crc_table
nv_rs_bridge_flags += $(if $(nv_rs_bridge_word_crc),--cfg nv_rs_bridge_word_crcs)
nv_rs_bridge_flags += $(if $(filter y,$(CONFIG_MODULE_REL_CRCS)),--cfg nv_rs_bridge_relative_crcs)
endif
include $(src)/../bridge_crc.mk
else
define rule_nv_rs_freestanding
	$(call cmd_and_fixdep,nv_rs_freestanding)
	$(nv_rs_bridge_gen_ksymdeps)
	$(call cmd,gen_objtooldep)
endef

$(obj)/$(NV_RS_BRIDGE_OBJECT).o: $(src)/$(NV_RS_BRIDGE_OBJECT).rs $(src)/../bridge_freestanding.mk $(nv_rs_bridge_rust_deps) FORCE
	+$(call if_changed_rule,nv_rs_freestanding)
endif
