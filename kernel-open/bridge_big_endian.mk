# SPDX-License-Identifier: MIT

# Rustup does not ship libraries for the big-endian bare-metal target.
# Build them from the pinned toolchain's rust-src, with no Cargo dependencies.
nv_rs_be_library := $(shell $(RUSTC) --print sysroot)/lib/rustlib/src/rust/library
nv_rs_be_core := $(obj)/libnv_rs_be_core.rlib
nv_rs_be_builtins := $(obj)/libnv_rs_be_compiler_builtins.rlib
nv_rs_be_rustc = RUSTC_BOOTSTRAP=1 $(RUSTC) --edition=2024 --target $(nv_rs_bridge_target) \
                  --crate-type rlib -Copt-level=2 -Cpanic=abort -Zforce-unstable-if-unmarked \
                  --emit=dep-info=$(depfile),link=$@
nv_rs_bridge_rust_deps := $(nv_rs_be_core) $(nv_rs_be_builtins)
nv_rs_bridge_rust_externs := --extern core=$(nv_rs_be_core) --extern compiler_builtins=$(nv_rs_be_builtins)
targets += libnv_rs_be_core.rlib libnv_rs_be_compiler_builtins.rlib

quiet_cmd_nv_rs_be_core = RUSTCORE $@
      cmd_nv_rs_be_core = $(nv_rs_be_rustc) --crate-name core $<; $(nv_rs_rust_depfile) :
quiet_cmd_nv_rs_be_builtins = RUSTBUILTINS $@
      cmd_nv_rs_be_builtins = $(nv_rs_be_rustc) --crate-name compiler_builtins \
            --cfg 'feature="compiler-builtins"' --extern core=$(nv_rs_be_core) $<; $(nv_rs_rust_depfile) :

$(nv_rs_be_core): $(nv_rs_be_library)/core/src/lib.rs FORCE
	$(call if_changed_dep,nv_rs_be_core)

$(nv_rs_be_builtins): $(nv_rs_be_library)/compiler-builtins/compiler-builtins/src/lib.rs $(nv_rs_be_core) FORCE
	$(call if_changed_dep,nv_rs_be_builtins)
